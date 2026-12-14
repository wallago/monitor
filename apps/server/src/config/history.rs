use serde::Deserialize;

/// Background checks and the uptime history they build.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HistoryConfig {
    /// Seconds between two checks of every device.
    pub(crate) interval_secs: u64,
    /// How far back samples are kept, in seconds.
    pub(crate) keep_secs: u64,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            interval_secs: 60,
            keep_secs: 24 * 3600,
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn defaults_to_a_day_of_minute_checks() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<HistoryConfig>("")?;
        assert_eq!(config.interval_secs, 60);
        assert_eq!(config.keep_secs, 86_400);
        Ok(())
    }
}
