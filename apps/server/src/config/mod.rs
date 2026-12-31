//! Config file setup.

use std::path::Path;

use serde::Deserialize;

use crate::prelude::*;

/// Agent mode settings.
pub(crate) mod agent;
/// External network (Headscale) settings.
pub(crate) mod headscale;
/// Background checks and uptime history settings.
pub(crate) mod history;
/// Media stack settings.
pub(crate) mod media;
/// ntfy alerts settings.
pub(crate) mod ntfy;
/// System resources settings.
pub(crate) mod resources;
/// Server settings.
pub(crate) mod server;
/// Services settings.
pub(crate) mod services;
/// Supabase project settings.
pub(crate) mod supabase;
/// Personal network (`WireGuard`) settings.
pub(crate) mod wireguard;

/// Configuration loaded from `config.toml`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    // One table per component, from the options picked at scaffold time.
    /// Server config.
    pub(crate) server: server::ServerConfig,
    /// Personal network config.
    pub(crate) wireguard: wireguard::WireguardConfig,
    /// External network config.
    pub(crate) headscale: headscale::HeadscaleConfig,
    /// Background checks config.
    pub(crate) history: history::HistoryConfig,
    /// Supabase project the history is saved to, so it survives a restart;
    /// none keeps it in memory only.
    pub(crate) supabase: Option<supabase::SupabaseConfig>,
    /// System resources config.
    pub(crate) resources: resources::ResourcesConfig,
    /// Services on this machine to check, such as `atticd`.
    pub(crate) services: services::ServicesConfig,
    /// The media stack, such as Jellyfin and Radarr: read by an agent, served
    /// to whoever has the key.
    pub(crate) media: media::MediaConfig,
    /// Agent mode: send this machine's resources to a server elsewhere, and
    /// run nothing else.
    pub(crate) agent: Option<agent::AgentConfig>,
    /// ntfy topic alerts go to when a service goes down or an agent stops
    /// reporting; none sends no alerts.
    pub(crate) ntfy: Option<ntfy::NtfyConfig>,
}

impl Config {
    /// Loads the config: explicit `--config` path, else
    /// `$XDG_CONFIG_HOME/env!("CARGO_PKG_NAME")/config.toml` if present, else defaults.
    ///
    /// # Errors
    ///
    /// Returns an error if a config file is found but cannot be read or parsed.
    pub(crate) fn load(cli_path: Option<&Path>) -> Result<Self> {
        if let Some(path) = cli_path {
            return Self::from_file(path);
        }
        match dirs::config_dir()
            .map(|dir| dir.join(format!("{}/config.toml", env!("CARGO_PKG_NAME"))))
        {
            Some(path) if path.exists() => Self::from_file(&path),
            _ => Ok(Self::default()),
        }
    }

    /// Reads and parses a config file; any failure is a hard error.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read, or if its contents are not
    /// valid TOML for this config.
    pub(crate) fn from_file(path: &Path) -> Result<Self> {
        // Get raw content
        let raw = std::fs::read_to_string(path)
            .map_err(|error| Error::Config(format!("{}: {error}", path.display())))?;
        // Deserialize content in TOML format
        let config: Self = toml::from_str(&raw)
            .map_err(|error| Error::Config(format!("{}: {error}", path.display())))?;
        config
            .services
            .validate()
            .and_then(|()| config.media.validate())
            .map_err(|error| Error::Config(format!("{}: {error}", path.display())))?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::*;

    /// Writes `contents` to a file unique to `test`, and returns its path.
    fn write_config(test: &str, contents: &str) -> std::io::Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-{test}",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        fs::create_dir_all(&dir)?;
        let path = dir.join("config.toml");
        fs::write(&path, contents)?;
        Ok(path)
    }

    #[test]
    fn empty_file_gives_defaults() -> Result<()> {
        let path = write_config("empty", "")?;
        Config::from_file(&path)?;
        Ok(())
    }

    #[test]
    fn explicit_path_is_used() -> Result<()> {
        let path = write_config("explicit", "")?;
        Config::load(Some(&path))?;
        Ok(())
    }

    #[test]
    fn missing_explicit_path_is_an_error() {
        let path = Path::new("/nonexistent/config.toml");
        let result = Config::load(Some(path));
        assert!(
            matches!(&result, Err(Error::Config(msg)) if msg.contains("/nonexistent/config.toml")),
            "{result:?}"
        );
    }

    #[test]
    fn invalid_toml_is_an_error() -> std::io::Result<()> {
        let path = write_config("invalid", "this is = = not toml")?;
        let result = Config::from_file(&path);
        assert!(matches!(&result, Err(Error::Config(_))), "{result:?}");
        Ok(())
    }

    #[test]
    fn unknown_key_is_rejected() {
        let result = toml::from_str::<Config>("not_a_real_setting = 1");
        assert!(result.is_err(), "{result:?}");
    }
}
