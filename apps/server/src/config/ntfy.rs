use std::path::PathBuf;

use serde::Deserialize;

use crate::prelude::*;

/// Environment variable read for the token when no `token_file` is set.
const TOKEN_ENV: &str = "MONITOR_NTFY_TOKEN";

/// Alerts sent to an ntfy topic when a service goes down or an agent stops
/// reporting, and again when it recovers.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NtfyConfig {
    /// The ntfy server, such as `https://ntfy.sh` or `http://10.100.0.5:5507`.
    pub(crate) url: String,
    /// Topic the alerts are published to.
    pub(crate) topic: String,
    /// File holding an access token (`tk_…`) allowed to write to the topic;
    /// without it, the token comes from `$MONITOR_NTFY_TOKEN`, and with
    /// neither, alerts go out without one. Read at start, never logged.
    pub(crate) token_file: Option<PathBuf>,
    /// Page opened when an alert is tapped, such as the app's own URL.
    pub(crate) click: Option<String>,
    /// Seconds between two looks at the services and agents.
    #[serde(default = "default_interval_secs")]
    pub(crate) interval_secs: u64,
    /// Looks in a row a change must hold before it is sent, so a blip or a
    /// restart doesn't alert.
    #[serde(default = "default_confirm")]
    pub(crate) confirm: u32,
}

/// As often as services are checked by default.
const fn default_interval_secs() -> u64 {
    30
}

/// Two looks: a change has to last about a minute.
const fn default_confirm() -> u32 {
    2
}

impl NtfyConfig {
    /// The token: the content of `token_file`, else `$MONITOR_NTFY_TOKEN`;
    /// none if neither gives one.
    ///
    /// # Errors
    ///
    /// Returns an error if `token_file` is set but can't be read or is empty.
    pub(crate) fn token(&self) -> Result<Option<String>> {
        let token = match &self.token_file {
            Some(path) => {
                let token = std::fs::read_to_string(path)
                    .map_err(|error| Error::Config(format!("{}: {error}", path.display())))?;
                if token.trim().is_empty() {
                    return Err(Error::Config(format!(
                        "{}: empty ntfy token",
                        path.display()
                    )));
                }
                token
            }
            None => std::env::var(TOKEN_ENV).unwrap_or_default(),
        };
        let token = token.trim();
        Ok((!token.is_empty()).then(|| token.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn needs_only_a_url_and_a_topic() -> Result<()> {
        let config = toml::from_str::<NtfyConfig>(
            r#"
            url   = "http://10.100.0.5:5507"
            topic = "monitor"
            "#,
        )
        .map_err(|error| Error::Config(error.to_string()))?;
        assert_eq!(config.interval_secs, 30);
        assert_eq!(config.confirm, 2);
        assert_eq!(config.click, None);
        Ok(())
    }

    #[test]
    fn reads_the_token_file() -> Result<()> {
        let path = std::env::temp_dir().join(format!("monitor-ntfy-{}", std::process::id()));
        std::fs::write(&path, "tk_secret\n")?;
        let config = NtfyConfig {
            url: "http://ntfy".to_string(),
            topic: "monitor".to_string(),
            token_file: Some(path),
            click: None,
            interval_secs: 30,
            confirm: 2,
        };
        assert_eq!(config.token()?, Some("tk_secret".to_string()));
        Ok(())
    }

    #[test]
    fn a_missing_token_file_is_an_error() {
        let config = NtfyConfig {
            url: "http://ntfy".to_string(),
            topic: "monitor".to_string(),
            token_file: Some(PathBuf::from("/nonexistent/ntfy-token")),
            click: None,
            interval_secs: 30,
            confirm: 2,
        };
        assert!(matches!(config.token(), Err(Error::Config(_))));
    }
}
