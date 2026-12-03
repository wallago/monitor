//! Personal network: peers of a `WireGuard` interface, read from `wg show <iface> dump`.

use serde::Serialize;

use crate::config::wireguard::WireguardConfig;

/// State of the `WireGuard` interface.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct WireguardState {
    /// Interface name, e.g. `wg0`.
    pub(crate) interface: String,
    /// Whether the interface could be read.
    pub(crate) up: bool,
    /// Why the interface could not be read.
    pub(crate) error: Option<String>,
    /// Peers of the interface.
    pub(crate) peers: Vec<Peer>,
}

/// One `WireGuard` peer.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Peer {
    /// Name from the config, else the public key.
    pub(crate) name: String,
    /// Peer public key.
    pub(crate) public_key: String,
    /// Last known endpoint, `ip:port`.
    pub(crate) endpoint: Option<String>,
    /// Addresses routed to the peer.
    pub(crate) allowed_ips: Vec<String>,
    /// Last handshake, in seconds since the Unix epoch.
    pub(crate) last_handshake: Option<u64>,
    /// Whether the last handshake is recent enough to count as connected.
    pub(crate) connected: bool,
}

/// Reads the interface named in `config`.
pub(crate) async fn state(config: &WireguardConfig, now: u64) -> WireguardState {
    let interface = config.interface.clone();
    match super::run(&config.command, &["show", &interface, "dump"]).await {
        Ok(dump) => WireguardState {
            interface,
            up: true,
            error: None,
            peers: parse_dump(&dump, config, now),
        },
        Err(error) => WireguardState {
            interface,
            up: false,
            error: Some(error),
            peers: Vec::new(),
        },
    }
}

/// Parses `wg show <iface> dump`.
///
/// The first line describes the interface and holds its private key: it is
/// skipped and never kept. Each following line is one peer, tab-separated:
/// public key, preshared key, endpoint, allowed IPs, latest handshake,
/// bytes received, bytes sent, persistent keepalive.
fn parse_dump(dump: &str, config: &WireguardConfig, now: u64) -> Vec<Peer> {
    dump.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let (Some(public_key), Some(endpoint), Some(allowed_ips), Some(handshake)) =
                (fields.first(), fields.get(2), fields.get(3), fields.get(4))
            else {
                return None;
            };
            let last_handshake = handshake.parse::<u64>().ok().filter(|&secs| secs > 0);
            let connected = last_handshake
                .is_some_and(|secs| now.saturating_sub(secs) <= config.handshake_timeout_secs);
            let name = config
                .peers
                .iter()
                .find(|(_, key)| key == public_key)
                .map_or_else(|| (*public_key).to_string(), |(name, _)| name.clone());
            Some(Peer {
                name,
                public_key: (*public_key).to_string(),
                endpoint: none_if_unset(endpoint).map(str::to_string),
                allowed_ips: none_if_unset(allowed_ips)
                    .map_or_else(Vec::new, |ips| ips.split(',').map(str::to_string).collect()),
                last_handshake,
                connected,
            })
        })
        .collect()
}

/// `wg` writes `(none)` for an unset field.
fn none_if_unset(field: &str) -> Option<&str> {
    (field != "(none)" && !field.is_empty()).then_some(field)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    /// A dump with one recent peer, one stale peer and one that never connected.
    const DUMP: &str = "\
PRIVATE\tPUBLIC\t51820\toff
key-squid\t(none)\t1.2.3.4:51820\t10.100.0.2/32\t1000\t10\t20\toff
key-sponge\t(none)\t5.6.7.8:40000\t10.100.0.3/32,10.0.0.0/24\t500\t10\t20\t25
key-worm\t(none)\t(none)\t10.100.0.6/32\t0\t0\t0\toff
";

    /// Config naming squid only.
    fn config() -> WireguardConfig {
        let mut config = WireguardConfig::default();
        config
            .peers
            .insert("squid".to_string(), "key-squid".to_string());
        config
    }

    #[test]
    fn parses_peers_and_never_keeps_the_interface_line() {
        let peers = parse_dump(DUMP, &config(), 1100);
        assert_eq!(
            peers,
            vec![
                Peer {
                    name: "squid".to_string(),
                    public_key: "key-squid".to_string(),
                    endpoint: Some("1.2.3.4:51820".to_string()),
                    allowed_ips: vec!["10.100.0.2/32".to_string()],
                    last_handshake: Some(1000),
                    connected: true,
                },
                Peer {
                    name: "key-sponge".to_string(),
                    public_key: "key-sponge".to_string(),
                    endpoint: Some("5.6.7.8:40000".to_string()),
                    allowed_ips: vec!["10.100.0.3/32".to_string(), "10.0.0.0/24".to_string()],
                    last_handshake: Some(500),
                    connected: false,
                },
                Peer {
                    name: "key-worm".to_string(),
                    public_key: "key-worm".to_string(),
                    endpoint: None,
                    allowed_ips: vec!["10.100.0.6/32".to_string()],
                    last_handshake: None,
                    connected: false,
                },
            ]
        );
    }

    #[test]
    fn handshake_at_the_timeout_still_counts() {
        let peers = parse_dump(DUMP, &config(), 1180);
        assert_eq!(peers.first().map(|peer| peer.connected), Some(true));
        let peers = parse_dump(DUMP, &config(), 1181);
        assert_eq!(peers.first().map(|peer| peer.connected), Some(false));
    }

    #[test]
    fn skips_malformed_lines() {
        assert_eq!(parse_dump("iface\nnot a peer\n", &config(), 0), vec![]);
    }

    #[tokio::test]
    async fn reads_through_the_command() {
        let mut config = config();
        config.command = "sh".to_string();
        // `sh show wg0 dump` fails: no such script.
        let state = state(&config, 0).await;
        assert_eq!(state.interface, "wg0");
        assert!(!state.up);
        assert!(state.error.is_some());
    }
}
