use std::path::PathBuf;

use serde::Deserialize;

use crate::prelude::*;

/// Environment variable read for the token when no `token_file` is set.
const TOKEN_ENV: &str = "MONITOR_AGENT_TOKEN";

/// Agent mode: this machine sends its resources to a monitor server
/// elsewhere, rather than serving anything itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentConfig {
    /// The server's address, such as `http://10.100.0.1:5506` over the
    /// personal network or `https://monitor.example.com`.
    pub(crate) url: String,
    /// File holding this machine's token; without it, the token comes from
    /// `$MONITOR_AGENT_TOKEN`. Read at start, never logged.
    pub(crate) token_file: Option<PathBuf>,
    /// Name to report under; none means this machine's hostname. The
    /// server's `[resources.agents]` lists it with the token's SHA-256.
    pub(crate) host: Option<String>,
    /// Seconds between two pushes.
    #[serde(default = "default_push_secs")]
    pub(crate) push_secs: u64,
}

/// Every 15 seconds: the page's live view stays close behind.
const fn default_push_secs() -> u64 {
    15
}

impl AgentConfig {
    /// The token: the content of `token_file`, else `$MONITOR_AGENT_TOKEN`.
    ///
    /// # Errors
    ///
    /// Returns an error if `token_file` can't be read, or if neither gives a token.
    pub(crate) fn token(&self) -> Result<String> {
        let token = match &self.token_file {
            Some(path) => std::fs::read_to_string(path)
                .map_err(|error| Error::Config(format!("{}: {error}", path.display())))?,
            None => std::env::var(TOKEN_ENV).unwrap_or_default(),
        };
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::Config(format!(
                "no agent token: set `[agent] token_file` or ${TOKEN_ENV}"
            )));
        }
        Ok(token.to_string())
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn reads_url_and_defaults_to_every_fifteen_seconds() -> std::result::Result<(), toml::de::Error>
    {
        let config = toml::from_str::<AgentConfig>(r#"url = "http://10.100.0.1:5506""#)?;
        assert_eq!(config.url, "http://10.100.0.1:5506");
        assert_eq!(config.push_secs, 15);
        assert_eq!(config.host, None);
        Ok(())
    }

    #[test]
    fn needs_a_url() {
        assert!(toml::from_str::<AgentConfig>("push_secs = 5").is_err());
    }

    #[test]
    fn never_takes_the_token_itself() {
        let result = toml::from_str::<AgentConfig>(
            r#"
            url = "http://10.100.0.1:5506"
            token = "secret"
            "#,
        );
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn the_token_file_is_read_and_trimmed() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "{}-{}-agent-token",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::write(&path, "abc\n")?;
        let config = AgentConfig {
            url: String::new(),
            token_file: Some(path),
            host: None,
            push_secs: 15,
        };
        assert_eq!(config.token()?, "abc");
        Ok(())
    }

    #[test]
    fn a_missing_token_file_is_an_error() {
        let config = AgentConfig {
            url: String::new(),
            token_file: Some(PathBuf::from("/nonexistent/token")),
            host: None,
            push_secs: 15,
        };
        assert!(matches!(config.token(), Err(Error::Config(_))));
    }
}
