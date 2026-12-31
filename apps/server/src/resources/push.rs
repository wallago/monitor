//! What an agent on another host sends the server, and the route taking it in.
//!
//! An agent proves who it is with a token of its own, sent as `Bearer`. The
//! server only knows each token's SHA-256 (`[resources.agents]`), so its
//! config holds nothing secret.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
};
use serde::{Deserialize, Serialize};

use super::{Mount, Sample, SharedStore, Store, save, unix_now};

/// Most samples one push may carry; an agent sends a longer backlog in parts.
pub(crate) const MAX_SAMPLES: usize = 720;

/// One push: the agent's newest samples and its state now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Push {
    /// The agent's machine.
    pub(crate) host: String,
    /// Seconds between its samples.
    pub(crate) interval_secs: u64,
    /// Seconds between its pushes.
    #[expect(
        clippy::struct_field_names,
        reason = "the agent's own setting, `[agent] push_secs`"
    )]
    pub(crate) push_secs: u64,
    /// Seconds since it booted.
    pub(crate) uptime_secs: Option<f64>,
    /// Space on each of its configured mounts.
    pub(crate) mounts: Vec<Mount>,
    /// Samples not sent yet, oldest first.
    pub(crate) samples: Vec<Sample>,
}

/// SHA-256 of `token`, without surrounding whitespace, in lowercase hex:
/// what `[resources.agents]` lists, and `printf %s "$token" | sha256sum` prints.
pub(crate) fn token_hash(token: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, token.trim().as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest.as_ref() {
        hex.extend(
            [byte >> 4, byte & 0xf]
                .into_iter()
                .filter_map(|nibble| char::from_digit(u32::from(nibble), 16)),
        );
    }
    hex
}

/// Whether `headers` carry the token `host` was given.
pub(crate) fn authorized(
    tokens: &BTreeMap<String, String>,
    host: &str,
    headers: &HeaderMap,
) -> bool {
    tokens
        .get(host)
        .is_some_and(|expected| bears(headers, expected))
}

/// Whether `headers` carry the token or key whose SHA-256 is `expected`.
pub(crate) fn bears(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| !token.trim().is_empty() && token_hash(token) == expected)
}

/// Takes in an agent's push: `401` unless its host is listed and the token
/// matches, `204` once its samples are counted in.
pub(crate) async fn receive(
    State(shared): State<SharedStore>,
    headers: HeaderMap,
    Json(push): Json<Push>,
) -> StatusCode {
    if push.samples.len() > MAX_SAMPLES {
        return StatusCode::PAYLOAD_TOO_LARGE;
    }
    {
        let mut hosts = shared.write().await;
        if push.host == hosts.own || !authorized(&hosts.tokens, &push.host, &headers) {
            tracing::warn!("Refused a push for `{}`: unknown host or token", push.host);
            return StatusCode::UNAUTHORIZED;
        }
        let store = hosts
            .stores
            .entry(push.host.clone())
            .or_insert_with(|| Store::named(&push.host));
        store.interval_secs = push.interval_secs.max(1);
        store.push_secs = Some(push.push_secs.max(1));
        store.uptime_secs = push.uptime_secs;
        store.mounts = push.mounts;
        store.last_seen = Some(unix_now());
        let mut samples = push.samples;
        samples.sort_by_key(|sample| sample.t);
        for sample in &samples {
            store.push(sample);
        }
    }
    save(&push.host, &shared).await;
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use tower::ServiceExt;

    use super::*;
    use crate::resources::{Metrics, routes};

    /// The token the tests give `squid`.
    const TOKEN: &str = "squid-token";

    #[test]
    fn hashes_like_sha256sum() {
        assert_eq!(
            token_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(token_hash("abc\n"), token_hash("abc"));
    }

    /// Stores knowing coral as their own machine and squid as an agent.
    async fn shared() -> SharedStore {
        let shared = SharedStore::default();
        {
            let mut hosts = shared.write().await;
            hosts.own = "coral".to_string();
            hosts
                .stores
                .insert("coral".to_string(), Store::named("coral"));
            hosts.tokens.insert("squid".to_string(), token_hash(TOKEN));
        }
        shared
    }

    /// A push from `host` of samples at `times`, each with `cpu` busy.
    fn push_of(host: &str, times: &[u64], cpu: f64) -> Push {
        Push {
            host: host.to_string(),
            interval_secs: 5,
            push_secs: 15,
            uptime_secs: Some(100.0),
            mounts: Vec::new(),
            samples: times
                .iter()
                .map(|&t| Sample {
                    t,
                    metrics: Metrics {
                        cpu_pct: Some(cpu),
                        ..Metrics::default()
                    },
                })
                .collect(),
        }
    }

    /// The status the routes answer `push`, sent with `token`.
    async fn send(shared: &SharedStore, push: &Push, token: Option<&str>) -> Option<StatusCode> {
        let mut request = axum::http::Request::post("/api/resources/push")
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = serde_json::to_vec(push).ok()?;
        let request = request.body(axum::body::Body::from(body)).ok()?;
        let response = routes::<()>(shared.clone()).oneshot(request).await.ok()?;
        Some(response.status())
    }

    #[tokio::test]
    async fn takes_in_a_listed_agent_with_its_token() {
        let shared = shared().await;
        let push = push_of("squid", &[125, 120, 185], 40.0);
        assert_eq!(
            send(&shared, &push, Some(TOKEN)).await,
            Some(StatusCode::NO_CONTENT)
        );
        let hosts = shared.read().await;
        let squid = hosts.stores.get("squid");
        assert_eq!(squid.map(|store| store.live.len()), Some(3));
        assert_eq!(
            squid.map(|store| store.minutes_since(0).len()),
            Some(2),
            "samples out of order still fill their minutes"
        );
        assert!(squid.is_some_and(|store| store.online(unix_now())));
    }

    #[tokio::test]
    async fn a_sample_sent_twice_counts_once() {
        let shared = shared().await;
        let push = push_of("squid", &[120, 125], 40.0);
        send(&shared, &push, Some(TOKEN)).await;
        send(&shared, &push_of("squid", &[125, 130], 40.0), Some(TOKEN)).await;
        let hosts = shared.read().await;
        assert_eq!(
            hosts.stores.get("squid").map(|store| store.live.len()),
            Some(3)
        );
    }

    #[rstest::rstest]
    #[case::no_token("squid", None)]
    #[case::wrong_token("squid", Some("guess"))]
    #[case::unlisted_host("worm", Some(TOKEN))]
    #[case::the_server_itself("coral", Some(TOKEN))]
    #[tokio::test]
    async fn refuses_anyone_else(#[case] host: &str, #[case] token: Option<&str>) {
        let shared = shared().await;
        assert_eq!(
            send(&shared, &push_of(host, &[120], 40.0), token).await,
            Some(StatusCode::UNAUTHORIZED)
        );
        let hosts = shared.read().await;
        assert!(
            hosts
                .stores
                .get(host)
                .is_none_or(|store| store.live.is_empty()),
            "a refused push was counted"
        );
    }

    #[tokio::test]
    async fn refuses_an_oversized_push() {
        let shared = shared().await;
        let times: Vec<u64> = (0..=MAX_SAMPLES as u64).map(|i| 1000 + i * 5).collect();
        assert_eq!(
            send(&shared, &push_of("squid", &times, 1.0), Some(TOKEN)).await,
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
    }
}
