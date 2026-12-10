//! Checks every device on a timer and keeps its past states, so the app shows
//! uptime for the time it was closed too.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{
    config::{Config, history::HistoryConfig},
    network::{self, NetworkState},
    prelude::*,
};

/// Saves the history to a Supabase table.
mod supabase;

pub(crate) use supabase::Store;
#[cfg(test)]
pub(crate) use supabase::local_secret_key;

/// One check of one device.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Sample {
    /// When it was taken, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// Whether the device was online.
    pub(crate) up: bool,
    /// Seconds since the device was last seen, or none if never.
    pub(crate) age: Option<u64>,
}

/// Samples by device id (`personal:<name>` or `external:<name>`), oldest first.
pub(crate) type History = BTreeMap<String, Vec<Sample>>;

/// The history, shared by the checks that write it and the server that reads it.
pub(crate) type SharedHistory = Arc<RwLock<History>>;

/// The id a device's history is kept under; the app uses the same one.
fn device_id(network: &str, name: &str) -> String {
    format!("{network}:{name}")
}

/// A sample of every device in `state`, taken at `now`.
fn observe(state: &NetworkState, now: u64) -> Vec<(String, Sample)> {
    let age = |seen: Option<u64>| seen.map(|seen| now.saturating_sub(seen));
    let personal = state.personal.peers.iter().map(|peer| {
        let sample = Sample {
            t: now,
            up: peer.connected,
            age: age(peer.last_handshake),
        };
        (device_id("personal", &peer.name), sample)
    });
    let external = state.external.nodes.iter().map(|node| {
        let seen = node.last_seen.and_then(|secs| u64::try_from(secs).ok());
        let sample = Sample {
            t: now,
            up: node.online,
            age: age(seen),
        };
        (device_id("external", &node.name), sample)
    });
    personal.chain(external).collect()
}

/// Adds `samples` and drops every sample older than `keep_secs` before `now`,
/// along with devices left with none.
fn record(history: &mut History, samples: Vec<(String, Sample)>, now: u64, keep_secs: u64) {
    for (id, sample) in samples {
        history.entry(id).or_default().push(sample);
    }
    let since = now.saturating_sub(keep_secs);
    history.retain(|_, samples| {
        samples.retain(|sample| sample.t > since);
        !samples.is_empty()
    });
}

/// Checks every device each `interval_secs` and records it in `history`.
/// With a Supabase `store`, loads the history from it first and saves each
/// check to it, keeping checks it couldn't save for the next try. Runs until
/// the process stops.
pub(crate) async fn start(
    config: &Config,
    store: Option<Store>,
    history: SharedHistory,
) -> Result<()> {
    let HistoryConfig {
        interval_secs,
        keep_secs,
        ..
    } = &config.history;
    if let Some(store) = &store {
        let since = network::unix_now().saturating_sub(*keep_secs);
        match store.load(since).await {
            Ok(saved) => *history.write().await = saved,
            Err(error) => tracing::warn!("Could not load the history: {error}"),
        }
    }
    let mut unsaved: Vec<(String, Sample)> = Vec::new();
    let mut ticks = tokio::time::interval(Duration::from_secs((*interval_secs).max(1)));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let state = network::state(config).await;
        let now = network::unix_now();
        let samples = observe(&state, now);
        let Some(store) = &store else {
            record(&mut *history.write().await, samples, now, *keep_secs);
            continue;
        };
        unsaved.extend(samples.iter().cloned());
        record(&mut *history.write().await, samples, now, *keep_secs);
        let since = now.saturating_sub(*keep_secs);
        unsaved.retain(|(_, sample)| sample.t > since);
        match store.insert(&unsaved).await {
            Ok(()) => unsaved.clear(),
            Err(error) => tracing::warn!("Could not save {} checks: {error}", unsaved.len()),
        }
        if let Err(error) = store.prune(since).await {
            tracing::warn!("Could not drop old checks: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::network::{
        headscale::{HeadscaleState, Node},
        wireguard::{Peer, WireguardState},
    };

    /// A state with one connected peer and one node never seen.
    fn state() -> NetworkState {
        NetworkState {
            personal: WireguardState {
                interface: "wg0".to_string(),
                up: true,
                error: None,
                peers: vec![Peer {
                    name: "squid".to_string(),
                    public_key: "key".to_string(),
                    endpoint: None,
                    allowed_ips: vec![],
                    last_handshake: Some(990),
                    connected: true,
                }],
            },
            external: HeadscaleState {
                up: true,
                error: None,
                nodes: vec![Node {
                    name: "lab-1".to_string(),
                    ip_addresses: vec![],
                    tags: vec![],
                    online: false,
                    last_seen: None,
                }],
            },
        }
    }

    #[test]
    fn observes_every_device_under_the_apps_ids() {
        assert_eq!(
            observe(&state(), 1000),
            vec![
                (
                    "personal:squid".to_string(),
                    Sample {
                        t: 1000,
                        up: true,
                        age: Some(10)
                    }
                ),
                (
                    "external:lab-1".to_string(),
                    Sample {
                        t: 1000,
                        up: false,
                        age: None
                    }
                ),
            ]
        );
    }

    #[test]
    fn drops_old_samples_and_gone_devices() {
        let mut history = History::new();
        record(&mut history, observe(&state(), 100), 100, 50);
        record(&mut history, observe(&state(), 140), 140, 50);
        assert_eq!(history.get("personal:squid").map(Vec::len), Some(2));
        record(&mut history, vec![], 160, 50);
        assert_eq!(history.get("personal:squid").map(Vec::len), Some(1));
        record(&mut history, vec![], 200, 50);
        assert!(history.is_empty(), "{history:?}");
    }

    #[tokio::test]
    async fn the_first_check_runs_right_away() {
        let mut config = Config::default();
        config.wireguard.command = "/nonexistent/wg".to_string();
        config.headscale.command = "/nonexistent/headscale".to_string();
        let history = SharedHistory::default();
        // Both networks are down, so there is nothing to record, but the
        // loop must keep running. No Supabase: it keeps the history in memory.
        let ran = tokio::time::timeout(
            Duration::from_millis(500),
            start(&config, None, history.clone()),
        )
        .await;
        assert!(ran.is_err(), "the loop stopped: {ran:?}");
        assert!(history.read().await.is_empty());
    }
}
