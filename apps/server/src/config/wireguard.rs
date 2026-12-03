use std::collections::BTreeMap;

use serde::Deserialize;

/// Personal network (`WireGuard`) config.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct WireguardConfig {
    /// Interface to report on.
    pub(crate) interface: String,
    /// `wg` binary used to read the interface state.
    pub(crate) command: String,
    /// A peer whose last handshake is older than this many seconds counts as offline.
    pub(crate) handshake_timeout_secs: u64,
    /// Display name per peer, keyed by name, valued by public key.
    pub(crate) peers: BTreeMap<String, String>,
}

impl Default for WireguardConfig {
    fn default() -> Self {
        Self {
            interface: "wg0".to_string(),
            command: "wg".to_string(),
            // WireGuard rekeys every 2 minutes while traffic flows.
            handshake_timeout_secs: 180,
            peers: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn defaults_to_wg0() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<WireguardConfig>("")?;
        assert_eq!(config.interface, "wg0");
        assert_eq!(config.command, "wg");
        assert_eq!(config.handshake_timeout_secs, 180);
        assert_eq!(config.peers, BTreeMap::new());
        Ok(())
    }

    #[test]
    fn reads_peer_names() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<WireguardConfig>(
            r#"
            interface = "wg1"
            [peers]
            squid = "key-a"
            "#,
        )?;
        assert_eq!(config.interface, "wg1");
        assert_eq!(config.peers.get("squid").map(String::as_str), Some("key-a"));
        Ok(())
    }
}
