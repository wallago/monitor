//! Connection state of the personal (`WireGuard`) and external (Headscale) networks.

use std::{
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tokio::process::Command;

use crate::config::Config;

/// External network: nodes known to Headscale.
pub(crate) mod headscale;
/// Personal network: peers of a `WireGuard` interface.
pub(crate) mod wireguard;

/// How long a state command may run before it counts as failed.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

/// Both networks, as served by `/api/network`.
#[derive(Debug, Serialize)]
pub(crate) struct NetworkState {
    /// Personal network.
    pub(crate) personal: wireguard::WireguardState,
    /// External network.
    pub(crate) external: headscale::HeadscaleState,
}

/// Reads both networks at once.
pub(crate) async fn state(config: &Config) -> NetworkState {
    let now = unix_now();
    let (personal, external) = tokio::join!(
        wireguard::state(&config.wireguard, now),
        headscale::state(&config.headscale),
    );
    NetworkState { personal, external }
}

/// Seconds since the Unix epoch.
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Runs `program` with `args` and returns its standard output.
///
/// Any failure (missing binary, non-zero exit, timeout) comes back as a
/// message fit to show the user.
pub(crate) async fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(COMMAND_TIMEOUT, child)
        .await
        .map_err(|_| format!("`{program}` timed out"))?
        .map_err(|error| format!("`{program}`: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("`{program}` failed: {}", stderr.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_returns_stdout() {
        assert_eq!(run("echo", &["hi"]).await, Ok("hi\n".to_string()));
    }

    #[tokio::test]
    async fn run_reports_missing_binary() {
        let result = run("/nonexistent/wg", &[]).await;
        assert!(
            matches!(&result, Err(msg) if msg.contains("/nonexistent/wg")),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn run_reports_failure_with_stderr() {
        let result = run("sh", &["-c", "echo nope >&2; exit 1"]).await;
        assert_eq!(result, Err("`sh` failed: nope".to_string()));
    }

    #[tokio::test]
    async fn state_reports_both_networks_down_without_tools() {
        let mut config = Config::default();
        config.wireguard.command = "/nonexistent/wg".to_string();
        config.headscale.command = "/nonexistent/headscale".to_string();
        let state = state(&config).await;
        assert!(!state.personal.up);
        assert!(state.personal.error.is_some());
        assert!(!state.external.up);
        assert!(state.external.error.is_some());
    }
}
