//! Checks one service: its systemd unit's state, and an HTTP probe.

use std::time::{Duration, Instant};

use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::{
    config::services::{ServiceCheck, ServicesConfig},
    network,
    prelude::*,
};

/// One check of one service, as the page shows it and an agent sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Reading {
    /// The service's name, from the config.
    pub(crate) name: String,
    /// When it was checked, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// Whether every check of it passed.
    pub(crate) up: bool,
    /// Its systemd unit, if it is checked.
    pub(crate) unit: Option<String>,
    /// The unit's state, such as `active (running)` or `failed (failed)`.
    pub(crate) unit_state: Option<String>,
    /// The URL probed, if any.
    pub(crate) url: Option<String>,
    /// The probe's HTTP status.
    pub(crate) http_status: Option<u16>,
    /// How long the probe took to answer, in milliseconds.
    pub(crate) latency_ms: Option<u32>,
    /// Why it is down, fit to show the user.
    pub(crate) error: Option<String>,
}

/// What `systemctl show` says of a unit.
#[derive(Debug, PartialEq, Eq)]
struct UnitState {
    /// Whether it is running, or reloading.
    up: bool,
    /// `<active state> (<sub state>)`, or `not found`.
    state: String,
}

/// Reads `systemctl show --property=LoadState,ActiveState,SubState` output.
fn parse_unit(show: &str) -> UnitState {
    let field = |name: &str| {
        show.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_default()
            .trim()
    };
    if field("LoadState") == "not-found" {
        return UnitState {
            up: false,
            state: "not found".to_string(),
        };
    }
    let active = field("ActiveState");
    let sub = field("SubState");
    UnitState {
        up: matches!(active, "active" | "reloading"),
        state: if sub.is_empty() {
            active.to_string()
        } else {
            format!("{active} ({sub})")
        },
    }
}

/// Checks every service a config lists, all at once.
#[derive(Clone, Debug)]
pub(crate) struct Checker {
    /// HTTP client for the probes; it doesn't follow redirects.
    client: Client,
    /// The `systemctl` reading units.
    systemctl: String,
    /// Each service, by name.
    checks: Vec<(String, ServiceCheck)>,
}

impl Checker {
    /// A checker of the services `config` lists.
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client can't be built.
    pub(crate) fn new(config: &ServicesConfig) -> Result<Self> {
        // reqwest is built without a crypto provider; this picks ring. It is
        // an error only if one is already installed, which is just as good.
        #[expect(
            deprecated,
            reason = "aws-lc, the provider with post-quantum key exchange, fails deny.toml's licence list"
        )]
        let _already = rustls::crypto::ring::default_provider().install_default();
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(config.timeout_secs.max(1)))
                .redirect(Policy::none())
                .build()?,
            systemctl: config.systemctl.clone(),
            checks: config
                .checks
                .iter()
                .map(|(name, check)| (name.clone(), check.clone()))
                .collect(),
        })
    }

    /// Whether there is any service to check.
    pub(crate) fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }

    /// Checks every service, and returns their readings by name.
    pub(crate) async fn check_all(&self, now: u64) -> Vec<Reading> {
        let mut tasks = JoinSet::new();
        for (name, check) in &self.checks {
            let (this, name, check) = (self.clone(), name.clone(), check.clone());
            tasks.spawn(async move { this.check(name, &check, now).await });
        }
        let mut readings = tasks.join_all().await;
        readings.sort_by(|a, b| a.name.cmp(&b.name));
        readings
    }

    /// Checks one service.
    async fn check(&self, name: String, check: &ServiceCheck, now: u64) -> Reading {
        let mut reading = Reading {
            name,
            t: now,
            up: true,
            unit: check.unit.clone(),
            url: check.url.clone(),
            ..Reading::default()
        };
        if let Some(unit) = &check.unit {
            let args = [
                "show",
                "--property=LoadState,ActiveState,SubState",
                "--",
                unit.as_str(),
            ];
            match network::run(&self.systemctl, &args).await {
                Ok(show) => {
                    let state = parse_unit(&show);
                    if !state.up {
                        reading.up = false;
                        reading.error = Some(format!("`{unit}` is {}", state.state));
                    }
                    reading.unit_state = Some(state.state);
                }
                Err(error) => {
                    reading.up = false;
                    reading.error = Some(error);
                }
            }
        }
        if let Some(url) = &check.url {
            let started = Instant::now();
            match self.client.get(url).send().await {
                Ok(response) => {
                    let status = response.status();
                    reading.http_status = Some(status.as_u16());
                    reading.latency_ms =
                        Some(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX));
                    if !(status.is_success() || status.is_redirection()) {
                        reading.up = false;
                        reading
                            .error
                            .get_or_insert_with(|| format!("{url} answered {status}"));
                    }
                }
                Err(error) => {
                    reading.up = false;
                    let why = if error.is_timeout() {
                        "timed out".to_string()
                    } else if error.is_connect() {
                        "refused the connection".to_string()
                    } else {
                        error.to_string()
                    };
                    reading.error.get_or_insert_with(|| format!("{url} {why}"));
                }
            }
        }
        reading
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use pretty_assertions::assert_eq;

    use super::*;

    #[rstest::rstest]
    #[case(
        "LoadState=loaded\nActiveState=active\nSubState=running\n",
        true,
        "active (running)"
    )]
    #[case(
        "LoadState=loaded\nActiveState=reloading\nSubState=reload\n",
        true,
        "reloading (reload)"
    )]
    #[case(
        "LoadState=loaded\nActiveState=failed\nSubState=failed\n",
        false,
        "failed (failed)"
    )]
    #[case(
        "LoadState=loaded\nActiveState=activating\nSubState=auto-restart\n",
        false,
        "activating (auto-restart)"
    )]
    #[case(
        "LoadState=not-found\nActiveState=inactive\nSubState=dead\n",
        false,
        "not found"
    )]
    fn reads_the_units_state(#[case] show: &str, #[case] up: bool, #[case] state: &str) {
        assert_eq!(
            parse_unit(show),
            UnitState {
                up,
                state: state.to_string()
            }
        );
    }

    /// A config checking `checks`, with `systemctl` as the unit reader.
    fn config(systemctl: &str, checks: &[(&str, ServiceCheck)]) -> ServicesConfig {
        ServicesConfig {
            systemctl: systemctl.to_string(),
            timeout_secs: 2,
            checks: checks
                .iter()
                .map(|(name, check)| ((*name).to_string(), check.clone()))
                .collect::<BTreeMap<_, _>>(),
            ..ServicesConfig::default()
        }
    }

    #[tokio::test]
    async fn a_missing_systemctl_means_down_with_the_reason() -> Result<()> {
        let checker = Checker::new(&config(
            "/nonexistent/systemctl",
            &[(
                "attic",
                ServiceCheck {
                    unit: Some("atticd.service".to_string()),
                    url: None,
                },
            )],
        ))?;
        let readings = checker.check_all(100).await;
        assert_eq!(readings.len(), 1);
        let attic = readings.first();
        assert_eq!(attic.map(|r| r.up), Some(false));
        assert!(
            attic
                .and_then(|r| r.error.as_deref())
                .is_some_and(|e| e.contains("/nonexistent/systemctl")),
            "{readings:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn an_active_unit_is_up() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        // A stand-in for systemctl that says every unit is running.
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-systemctl",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("systemctl");
        std::fs::write(
            &path,
            "#!/bin/sh\nprintf 'LoadState=loaded\\nActiveState=active\\nSubState=running\\n'\n",
        )?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        let checker = Checker::new(&config(
            &path.to_string_lossy(),
            &[(
                "attic",
                ServiceCheck {
                    unit: Some("atticd.service".to_string()),
                    url: None,
                },
            )],
        ))?;
        let readings = checker.check_all(100).await;
        assert_eq!(readings.first().map(|r| r.up), Some(true));
        assert_eq!(
            readings.first().and_then(|r| r.unit_state.as_deref()),
            Some("active (running)")
        );
        Ok(())
    }

    #[tokio::test]
    async fn probes_a_url_and_times_it() -> Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let app = axum::Router::new()
            .route("/", axum::routing::get(|| async { "ok" }))
            .route(
                "/broken",
                axum::routing::get(|| async { axum::http::StatusCode::BAD_GATEWAY }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await });
        let checker = Checker::new(&config(
            "systemctl",
            &[
                (
                    "good",
                    ServiceCheck {
                        unit: None,
                        url: Some(format!("http://{address}/")),
                    },
                ),
                (
                    "broken",
                    ServiceCheck {
                        unit: None,
                        url: Some(format!("http://{address}/broken")),
                    },
                ),
            ],
        ))?;
        let readings = checker.check_all(100).await;
        let by_name = |name: &str| readings.iter().find(|r| r.name == name);
        assert_eq!(by_name("good").map(|r| r.up), Some(true));
        assert_eq!(by_name("good").and_then(|r| r.http_status), Some(200));
        assert!(by_name("good").is_some_and(|r| r.latency_ms.is_some()));
        assert_eq!(by_name("broken").map(|r| r.up), Some(false));
        assert_eq!(by_name("broken").and_then(|r| r.http_status), Some(502));
        Ok(())
    }

    #[tokio::test]
    async fn a_closed_port_is_down() -> Result<()> {
        // Nothing listens on port 9 of the loopback.
        let checker = Checker::new(&config(
            "systemctl",
            &[(
                "gone",
                ServiceCheck {
                    unit: None,
                    url: Some("http://127.0.0.1:9/".to_string()),
                },
            )],
        ))?;
        let readings = checker.check_all(100).await;
        assert_eq!(readings.first().map(|r| r.up), Some(false));
        assert_eq!(readings.first().and_then(|r| r.http_status), None);
        Ok(())
    }
}
