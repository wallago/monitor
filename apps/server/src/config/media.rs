use std::{collections::BTreeMap, path::PathBuf};

use serde::Deserialize;

use crate::prelude::*;

/// The media stack (Jellyfin, Radarr, Sonarr, Seerr, qBittorrent).
///
/// An agent reads the apps on its own machine and sends a summary; the
/// server only needs `access`.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct MediaConfig {
    /// On the server: SHA-256, in hex, of the key a device must give to read
    /// the media page. Without it, no media is served.
    pub(crate) access: Option<String>,
    /// Seconds between two readings of the apps.
    pub(crate) interval_secs: u64,
    /// Seconds an app may take to answer.
    pub(crate) timeout_secs: u64,
    /// Mount point of the media drive, whose space the page shows.
    pub(crate) drive: Option<String>,
    /// Name in `[services.checks]` of the VPN downloads go through.
    pub(crate) vpn: Option<String>,
    /// Other names in `[services.checks]` that belong to the stack, besides
    /// `vpn` and the ones in `links`.
    pub(crate) checks: Vec<String>,
    /// Address each app opens at from a browser, by its name in
    /// `[services.checks]`.
    pub(crate) links: BTreeMap<String, String>,
    /// What is playing.
    pub(crate) jellyfin: Option<AppConfig>,
    /// Films: downloads, releases and their size on the drive.
    pub(crate) radarr: Option<AppConfig>,
    /// Series: downloads, episodes and their size on the drive.
    pub(crate) sonarr: Option<AppConfig>,
    /// Requests.
    pub(crate) seerr: Option<AppConfig>,
    /// Download speed and progress.
    pub(crate) qbittorrent: Option<QbittorrentConfig>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            access: None,
            interval_secs: 10,
            timeout_secs: 5,
            drive: None,
            vpn: None,
            checks: Vec::new(),
            links: BTreeMap::new(),
            jellyfin: None,
            radarr: None,
            sonarr: None,
            seerr: None,
            qbittorrent: None,
        }
    }
}

/// An app read with an API key.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppConfig {
    /// Its address, such as `http://127.0.0.1:7878`.
    pub(crate) url: String,
    /// File holding its API key. Read at start, never logged.
    pub(crate) key_file: PathBuf,
}

/// qBittorrent, which must let this machine in without a password.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QbittorrentConfig {
    /// Its web UI's address, such as `http://127.0.0.1:8080`.
    pub(crate) url: String,
}

impl AppConfig {
    /// The API key: the content of `key_file`.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be read or is empty.
    pub(crate) fn key(&self) -> Result<String> {
        let path = self.key_file.display();
        let key = std::fs::read_to_string(&self.key_file)
            .map_err(|error| Error::Config(format!("{path}: {error}")))?;
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::Config(format!("{path}: no API key in it")));
        }
        Ok(key.to_string())
    }
}

impl MediaConfig {
    /// Whether there is anything to read on this machine.
    pub(crate) const fn reads(&self) -> bool {
        self.jellyfin.is_some()
            || self.radarr.is_some()
            || self.sonarr.is_some()
            || self.seerr.is_some()
            || self.qbittorrent.is_some()
    }

    /// Checks that `access` is a SHA-256, so that a key pasted there by
    /// mistake is caught rather than never matched.
    ///
    /// # Errors
    ///
    /// Returns an error if `access` isn't 64 hex digits; it doesn't show it.
    pub(crate) fn validate(&self) -> Result<()> {
        match &self.access {
            Some(hash) if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Err(Error::Config(
                    "`[media] access` must be the key's SHA-256: 64 hex digits".to_string(),
                ))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn reads_nothing_and_serves_nothing_by_default() -> Result<()> {
        let config =
            toml::from_str::<MediaConfig>("").map_err(|error| Error::Config(error.to_string()))?;
        assert!(!config.reads());
        assert_eq!(config.access, None);
        assert_eq!(config.interval_secs, 10);
        config.validate()
    }

    #[test]
    fn a_key_in_place_of_its_hash_is_an_error_that_does_not_show_it() {
        let config = MediaConfig {
            access: Some("my-key".to_string()),
            ..MediaConfig::default()
        };
        let shown = config.validate().err().map(|error| error.to_string());
        assert!(shown.is_some_and(|text| text.contains("SHA-256") && !text.contains("my-key")));
    }

    #[test]
    fn an_app_never_takes_the_key_itself() {
        let result = toml::from_str::<MediaConfig>(
            r#"
            [radarr]
            url = "http://127.0.0.1:7878"
            key = "secret"
            "#,
        );
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn a_missing_key_file_is_an_error() {
        let app = AppConfig {
            url: String::new(),
            key_file: PathBuf::from("/nonexistent/key"),
        };
        assert!(matches!(app.key(), Err(Error::Config(_))));
    }
}
