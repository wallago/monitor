use serde::Deserialize;

/// System resources (CPU, GPU, memory, power, temperatures, disks, network) config.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ResourcesConfig {
    /// Whether to sample this machine's resources at all.
    pub(crate) enable: bool,
    /// Seconds between two samples.
    pub(crate) interval_secs: u64,
    /// Mount points whose space the page shows.
    pub(crate) mounts: Vec<String>,
    /// Network interfaces counted in the traffic; empty means every one but `lo`.
    pub(crate) interfaces: Vec<String>,
}

impl Default for ResourcesConfig {
    fn default() -> Self {
        Self {
            enable: true,
            interval_secs: 5,
            mounts: vec!["/".to_string()],
            interfaces: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn defaults_to_every_five_seconds() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<ResourcesConfig>("")?;
        assert!(config.enable);
        assert_eq!(config.interval_secs, 5);
        assert_eq!(config.mounts, vec!["/".to_string()]);
        assert_eq!(config.interfaces, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn reads_mounts_and_interfaces() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<ResourcesConfig>(
            r#"
            interval_secs = 10
            mounts = ["/", "/nix"]
            interfaces = ["eno1", "wg0"]
            "#,
        )?;
        assert_eq!(config.interval_secs, 10);
        assert_eq!(config.mounts.len(), 2);
        assert_eq!(
            config.interfaces,
            vec!["eno1".to_string(), "wg0".to_string()]
        );
        Ok(())
    }
}
