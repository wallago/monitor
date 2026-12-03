//! External network: nodes known to Headscale, read from `headscale nodes list -o json`.

use serde::{Deserialize, Serialize};

use crate::config::headscale::HeadscaleConfig;

/// State of the Headscale network.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct HeadscaleState {
    /// Whether Headscale answered.
    pub(crate) up: bool,
    /// Why Headscale could not be read.
    pub(crate) error: Option<String>,
    /// Nodes registered on the network.
    pub(crate) nodes: Vec<Node>,
}

/// One node of the network.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Node {
    /// Name on the network (`given_name`, else the host name).
    pub(crate) name: String,
    /// Addresses on the network.
    pub(crate) ip_addresses: Vec<String>,
    /// Tags, e.g. `tag:external`.
    pub(crate) tags: Vec<String>,
    /// Whether the node is connected to Headscale right now.
    pub(crate) online: bool,
    /// Last time Headscale saw the node, in seconds since the Unix epoch.
    pub(crate) last_seen: Option<i64>,
}

/// A node as `headscale nodes list -o json` prints it: Go's JSON encoding of
/// the protobuf message, so snake case, with empty fields left out.
#[derive(Debug, Deserialize)]
struct RawNode {
    /// Host name the node registered with.
    #[serde(default)]
    name: String,
    /// Name on the network.
    #[serde(default)]
    given_name: String,
    /// Addresses on the network.
    #[serde(default)]
    ip_addresses: Vec<String>,
    /// Tags.
    #[serde(default)]
    tags: Vec<String>,
    /// Left out when false.
    #[serde(default)]
    online: bool,
    /// Last time seen.
    last_seen: Option<Timestamp>,
}

/// A protobuf timestamp in Go's JSON encoding.
#[derive(Debug, Deserialize)]
struct Timestamp {
    /// Seconds since the Unix epoch.
    #[serde(default)]
    seconds: i64,
}

/// Lists the nodes.
pub(crate) async fn state(config: &HeadscaleConfig) -> HeadscaleState {
    let listed = super::run(&config.command, &["nodes", "list", "--output", "json"])
        .await
        .and_then(|json| parse_nodes(&json));
    match listed {
        Ok(nodes) => HeadscaleState {
            up: true,
            error: None,
            nodes,
        },
        Err(error) => HeadscaleState {
            up: false,
            error: Some(error),
            nodes: Vec::new(),
        },
    }
}

/// Parses the node list; Go prints an empty list as `null`.
fn parse_nodes(json: &str) -> Result<Vec<Node>, String> {
    let raw: Option<Vec<RawNode>> = serde_json::from_str(json)
        .map_err(|error| format!("unexpected `headscale` output: {error}"))?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .map(|node| Node {
            name: if node.given_name.is_empty() {
                node.name
            } else {
                node.given_name
            },
            ip_addresses: node.ip_addresses,
            tags: node.tags,
            online: node.online,
            last_seen: node
                .last_seen
                .map(|timestamp| timestamp.seconds)
                .filter(|&secs| secs > 0),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn parses_headscale_output() {
        let json = r#"[
            {
                "id": 1,
                "ip_addresses": ["100.64.0.1", "fd7a:115c:a1e0::1"],
                "name": "sponge",
                "given_name": "sponge",
                "last_seen": {"seconds": 1700000000, "nanos": 5},
                "online": true
            },
            {
                "id": 2,
                "ip_addresses": ["100.64.0.2"],
                "name": "lab-1-abcd",
                "given_name": "lab-1",
                "tags": ["tag:external"]
            },
            {
                "id": 3,
                "name": "fresh"
            }
        ]"#;
        assert_eq!(
            parse_nodes(json),
            Ok(vec![
                Node {
                    name: "sponge".to_string(),
                    ip_addresses: vec!["100.64.0.1".to_string(), "fd7a:115c:a1e0::1".to_string()],
                    tags: vec![],
                    online: true,
                    last_seen: Some(1_700_000_000),
                },
                Node {
                    name: "lab-1".to_string(),
                    ip_addresses: vec!["100.64.0.2".to_string()],
                    tags: vec!["tag:external".to_string()],
                    online: false,
                    last_seen: None,
                },
                Node {
                    name: "fresh".to_string(),
                    ip_addresses: vec![],
                    tags: vec![],
                    online: false,
                    last_seen: None,
                },
            ])
        );
    }

    #[test]
    fn empty_list_is_null() {
        assert_eq!(parse_nodes("null"), Ok(vec![]));
    }

    #[test]
    fn rejects_garbage() {
        let result = parse_nodes("Error: no socket");
        assert!(
            matches!(&result, Err(msg) if msg.contains("headscale")),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn reports_a_missing_binary() {
        let config = HeadscaleConfig {
            command: "/nonexistent/headscale".to_string(),
        };
        let state = state(&config).await;
        assert!(!state.up);
        assert_eq!(state.nodes, vec![]);
    }
}
