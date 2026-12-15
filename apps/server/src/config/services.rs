use std::collections::BTreeMap;

use serde::Deserialize;

use crate::prelude::*;

/// Services on this machine to check, such as `atticd` or `headscale`.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ServicesConfig {
    /// Seconds between two checks of every service.
    pub(crate) interval_secs: u64,
    /// How far back checks are kept, in seconds.
    pub(crate) keep_secs: u64,
    /// Seconds an HTTP probe may take before it counts as down.
    pub(crate) timeout_secs: u64,
    /// The `systemctl` that reads units' state.
    pub(crate) systemctl: String,
    /// Each service, by the name the page shows.
    pub(crate) checks: BTreeMap<String, ServiceCheck>,
}

impl Default for ServicesConfig {
    fn default() -> Self {
        Self {
            interval_secs: 30,
            keep_secs: 24 * 3600,
            timeout_secs: 5,
            systemctl: "systemctl".to_string(),
            checks: BTreeMap::new(),
        }
    }
}

/// How one service is checked: its systemd unit, an HTTP probe, or both.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ServiceCheck {
    /// systemd unit that runs it, such as `atticd.service`: up while it is
    /// `active`.
    pub(crate) unit: Option<String>,
    /// URL answered while it works, such as `http://127.0.0.1:8080/`: up on
    /// a 2xx or 3xx answer.
    pub(crate) url: Option<String>,
}

impl ServicesConfig {
    /// Checks that every service has something to check.
    ///
    /// # Errors
    ///
    /// Returns an error naming a service with neither `unit` nor `url`.
    pub(crate) fn validate(&self) -> Result<()> {
        match self
            .checks
            .iter()
            .find(|(_, check)| check.unit.is_none() && check.url.is_none())
        {
            Some((name, _)) => Err(Error::Config(format!(
                "service `{name}` needs a `unit`, a `url`, or both"
            ))),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn defaults_to_no_services_checked_every_thirty_seconds() -> Result<()> {
        let config = toml::from_str::<ServicesConfig>("")
            .map_err(|error| Error::Config(error.to_string()))?;
        assert_eq!(config.interval_secs, 30);
        assert_eq!(config.keep_secs, 86_400);
        assert_eq!(config.timeout_secs, 5);
        assert_eq!(config.systemctl, "systemctl");
        assert!(config.checks.is_empty());
        config.validate()
    }

    #[test]
    fn reads_units_and_urls() -> Result<()> {
        let config = toml::from_str::<ServicesConfig>(
            r#"
            [checks.attic]
            unit = "atticd.service"
            url  = "http://127.0.0.1:8080/"

            [checks.headscale]
            unit = "headscale.service"
            "#,
        )
        .map_err(|error| Error::Config(error.to_string()))?;
        assert_eq!(
            config.checks.get("attic"),
            Some(&ServiceCheck {
                unit: Some("atticd.service".to_string()),
                url: Some("http://127.0.0.1:8080/".to_string()),
            })
        );
        assert_eq!(
            config.checks.get("headscale").and_then(|c| c.url.clone()),
            None
        );
        config.validate()
    }

    #[test]
    fn a_service_with_nothing_to_check_is_an_error() -> Result<()> {
        let config = toml::from_str::<ServicesConfig>("[checks.attic]")
            .map_err(|error| Error::Config(error.to_string()))?;
        assert!(
            matches!(config.validate(), Err(Error::Config(msg)) if msg.contains("attic")),
            "a service with neither unit nor url passed"
        );
        Ok(())
    }
}
