use serde::Deserialize;

/// External network (Headscale) config.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HeadscaleConfig {
    /// `headscale` binary used to list the nodes.
    pub(crate) command: String,
}

impl Default for HeadscaleConfig {
    fn default() -> Self {
        Self {
            command: "headscale".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn defaults_to_headscale_on_path() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<HeadscaleConfig>("")?;
        assert_eq!(config.command, "headscale");
        Ok(())
    }

    #[test]
    fn reads_command() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<HeadscaleConfig>(
            "command = \"/run/current-system/sw/bin/headscale\"",
        )?;
        assert_eq!(config.command, "/run/current-system/sw/bin/headscale");
        Ok(())
    }
}
