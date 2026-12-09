use serde::Deserialize;

/// Server Config.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ServerConfig {
    /// Address to listen.
    pub(crate) address: String,
    /// Port to listen.
    pub(crate) port: u16,
}

impl Default for ServerConfig {
    /// Every interface on port 3000: a config that leaves either key out
    /// still binds.
    fn default() -> Self {
        Self {
            address: "0.0.0.0".to_string(),
            port: 3000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_every_interface_on_port_3000() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<ServerConfig>("port = 5508")?;
        assert_eq!(config.address, "0.0.0.0");
        assert_eq!(config.port, 5508);
        let config = toml::from_str::<ServerConfig>("")?;
        assert_eq!(config.port, 3000);
        Ok(())
    }

    #[test]
    fn test_deserializes_toml() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<ServerConfig>(
            r#"
            address = "0.0.0.0"
            port = 3000
            "#,
        )?;
        assert_eq!(config.address, "0.0.0.0");
        assert_eq!(config.port, 3000);
        assert!(
            toml::from_str::<ServerConfig>("address = [\"0.0.0.0\"]\nport = [\"3000\"]").is_err()
        );
        Ok(())
    }
}
