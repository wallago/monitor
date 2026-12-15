//! What an agent sends the server of its services, and the route taking it in.
//!
//! An agent proves who it is with the same token as for its resources.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};

use super::{Reading, SharedServices, save};
use crate::resources::{push::authorized, unix_now};

/// Most checks one push may carry; an agent sends a longer backlog in parts.
pub(crate) const MAX_READINGS: usize = 1000;

/// One push: the agent's checks not sent yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Push {
    /// The agent's machine.
    pub(crate) host: String,
    /// Seconds between its checks.
    pub(crate) interval_secs: u64,
    /// Checks not sent yet, oldest first.
    pub(crate) readings: Vec<Reading>,
}

/// Takes in an agent's checks: `401` unless its host is listed and the token
/// matches, `204` once they are counted in.
pub(crate) async fn receive(
    State(shared): State<SharedServices>,
    headers: HeaderMap,
    Json(push): Json<Push>,
) -> StatusCode {
    if push.readings.len() > MAX_READINGS {
        return StatusCode::PAYLOAD_TOO_LARGE;
    }
    {
        let mut services = shared.write().await;
        if push.host == services.own || !authorized(&services.tokens, &push.host, &headers) {
            tracing::warn!(
                "Refused service checks for `{}`: unknown host or token",
                push.host
            );
            return StatusCode::UNAUTHORIZED;
        }
        let mut readings = push.readings;
        readings.sort_by_key(|reading| reading.t);
        services.record(&push.host, push.interval_secs, readings, unix_now());
    }
    save(&shared).await;
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pretty_assertions::assert_eq;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    use super::*;
    use crate::{
        resources::push::token_hash,
        services::{Services, routes, tests::reading},
    };

    /// The token the tests give `krill`.
    const TOKEN: &str = "krill-token";

    /// Services knowing coral as their own machine and krill as an agent.
    fn shared() -> SharedServices {
        let mut services = Services {
            own: "coral".to_string(),
            keep_secs: 86_400,
            ..Services::default()
        };
        services
            .tokens
            .insert("krill".to_string(), token_hash(TOKEN));
        Arc::new(RwLock::new(services))
    }

    /// The status the routes answer `push`, sent with `token`.
    async fn send(shared: &SharedServices, push: &Push, token: Option<&str>) -> Option<StatusCode> {
        let mut request = axum::http::Request::post("/api/services/push")
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = serde_json::to_vec(push).ok()?;
        let request = request.body(axum::body::Body::from(body)).ok()?;
        let response = routes::<()>(shared.clone()).oneshot(request).await.ok()?;
        Some(response.status())
    }

    /// A push from `host` of `todo` checked at `times`.
    fn push_of(host: &str, times: &[u64]) -> Push {
        Push {
            host: host.to_string(),
            interval_secs: 30,
            readings: times.iter().map(|&t| reading("todo", t, true)).collect(),
        }
    }

    #[tokio::test]
    async fn takes_in_a_listed_agent_with_its_token() {
        let shared = shared();
        let now = unix_now();
        let push = push_of("krill", &[now, now - 30]);
        assert_eq!(
            send(&shared, &push, Some(TOKEN)).await,
            Some(StatusCode::NO_CONTENT)
        );
        let services = shared.read().await;
        let todo = services
            .hosts
            .get("krill")
            .and_then(|h| h.services.get("todo"));
        assert_eq!(
            todo.map(|s| s.samples.len()),
            Some(2),
            "checks out of order are all counted"
        );
        assert_eq!(
            todo.and_then(|s| s.current.as_ref()).map(|r| r.t),
            Some(now)
        );
    }

    #[rstest::rstest]
    #[case::no_token("krill", None)]
    #[case::wrong_token("krill", Some("guess"))]
    #[case::unlisted_host("worm", Some(TOKEN))]
    #[case::the_server_itself("coral", Some(TOKEN))]
    #[tokio::test]
    async fn refuses_anyone_else(#[case] host: &str, #[case] token: Option<&str>) {
        let shared = shared();
        assert_eq!(
            send(&shared, &push_of(host, &[unix_now()]), token).await,
            Some(StatusCode::UNAUTHORIZED)
        );
        assert!(!shared.read().await.hosts.contains_key(host));
    }

    #[tokio::test]
    async fn refuses_an_oversized_push() {
        let times: Vec<u64> = (0..=MAX_READINGS as u64).collect();
        assert_eq!(
            send(&shared(), &push_of("krill", &times), Some(TOKEN)).await,
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
    }
}
