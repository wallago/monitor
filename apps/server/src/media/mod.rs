//! The media stack of an agent's machine: what plays, downloads, comes up
//! and was requested. Only the newest summary is kept, in memory.
//!
//! What someone watches is nobody else's business: unlike the other routes,
//! reading it takes a key, of which `[media] access` holds the SHA-256.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{
    config::Config,
    resources::{
        push::{authorized, bears},
        unix_now,
    },
};

/// Asks the apps and sums up their answers.
mod read;

pub(crate) use read::Reader;

/// What the page shows of a media stack. A section is `None` when its app
/// isn't configured, or didn't answer: `errors` then says why.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Media {
    /// What is being watched.
    playing: Option<Vec<Playing>>,
    /// What is being downloaded or moved to the library.
    downloads: Option<Vec<Download>>,
    /// Download speed, in bytes per second.
    speed: Option<u64>,
    /// Episodes and films out soon, soonest first.
    upcoming: Option<Vec<Upcoming>>,
    /// Requests not fulfilled yet, the ones waiting for an answer first.
    requests: Option<Vec<Request>>,
    /// The media drive.
    drive: Option<Drive>,
    /// Address each app opens at, by the name of its check.
    links: BTreeMap<String, String>,
    /// Name of the VPN's check.
    vpn: Option<String>,
    /// Names of the stack's other checks.
    checks: Vec<String>,
    /// Why each app that didn't answer didn't, by app.
    errors: BTreeMap<String, String>,
}

/// Something being watched.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Playing {
    /// The film, or the series and episode.
    title: String,
    /// The device it plays on.
    device: Option<String>,
    /// How far in, in seconds.
    position_secs: Option<u64>,
    /// How long it is, in seconds.
    length_secs: Option<u64>,
    /// Whether it is paused.
    paused: bool,
    /// Whether the video is converted on the fly.
    transcoding: bool,
    /// Height the video is converted to, such as 1080.
    height: Option<u32>,
}

/// Where a download is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    /// Under way.
    Downloading,
    /// Waiting for its turn, or for its first bytes.
    Queued,
    /// Nobody sends it.
    Stalled,
    /// Paused by hand.
    Paused,
    /// Done, being moved to the library.
    Importing,
    /// Done, but it can't be moved without help.
    Blocked,
    /// It failed.
    Failed,
}

/// A download.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Download {
    /// The film or the episode if known, else the torrent's name.
    title: String,
    /// Where it is at.
    stage: Stage,
    /// Bytes to download.
    size: u64,
    /// Bytes downloaded.
    done: u64,
    /// Seconds left, if it can be told.
    eta_secs: Option<u64>,
}

/// An episode or a film out soon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Upcoming {
    /// The film, or the series and episode.
    title: String,
    /// When it is out, in ISO 8601, UTC.
    at: String,
    /// Whether it is a film.
    film: bool,
}

/// A request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Request {
    /// The film, or the series and season.
    title: String,
    /// Whether it waits to be approved.
    waiting: bool,
}

/// The media drive, in bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Drive {
    /// Where it is mounted.
    path: String,
    /// Its size.
    total: u64,
    /// Space in use.
    used: u64,
    /// Space films take.
    films: Option<u64>,
    /// Space series take.
    series: Option<u64>,
}

/// What an agent sends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Push {
    /// The agent's machine.
    pub(crate) host: String,
    /// Seconds between its readings.
    pub(crate) interval_secs: u64,
    /// Its media stack now.
    pub(crate) media: Media,
}

/// One machine's media stack, as `/api/media` serves it.
#[derive(Clone, Debug, Serialize)]
struct Host {
    /// The machine.
    #[serde(rename = "host")]
    name: String,
    /// When it was read, in seconds since the Unix epoch.
    last_seen: u64,
    /// Whether that is recent enough to still hold.
    fresh: bool,
    /// Seconds between its readings.
    #[serde(skip)]
    interval_secs: u64,
    /// What was read.
    #[serde(flatten)]
    media: Media,
}

/// Every machine's media stack, and who may write and read them.
#[derive(Debug, Default)]
pub(crate) struct Store {
    /// SHA-256 of each agent's token, by host.
    tokens: BTreeMap<String, String>,
    /// SHA-256 of the key that reads them; none lets nobody.
    access: Option<String>,
    /// Each machine's newest summary, by name.
    hosts: RwLock<BTreeMap<String, Host>>,
}

/// The store, shared between the routes.
pub(crate) type SharedMedia = Arc<Store>;

impl Store {
    /// An empty store with the tokens and the key `config` lists.
    pub(crate) fn new(config: &Config) -> SharedMedia {
        Arc::new(Self {
            tokens: config.resources.agents.clone(),
            access: config
                .media
                .access
                .as_ref()
                .map(|hash| hash.to_ascii_lowercase()),
            hosts: RwLock::default(),
        })
    }
}

/// Takes in an agent's summary: `401` unless its host is listed and the
/// token matches.
async fn receive(
    State(store): State<SharedMedia>,
    headers: HeaderMap,
    Json(push): Json<Push>,
) -> StatusCode {
    if !authorized(&store.tokens, &push.host, &headers) {
        tracing::warn!("Refused media for `{}`: unknown host or token", push.host);
        return StatusCode::UNAUTHORIZED;
    }
    let host = Host {
        name: push.host.clone(),
        last_seen: unix_now(),
        fresh: true,
        interval_secs: push.interval_secs.max(1),
        media: push.media,
    };
    store.hosts.write().await.insert(push.host, host);
    StatusCode::NO_CONTENT
}

/// Every machine's media stack: `404` while no agent sent any, `403` if no
/// key is configured, `401` without the right key.
async fn media(State(store): State<SharedMedia>, headers: HeaderMap) -> Response {
    let hosts = store.hosts.read().await;
    if hosts.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(access) = &store.access else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if !bears(&headers, access) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let now = unix_now();
    let served: Vec<Host> = hosts
        .values()
        .cloned()
        .map(|host| Host {
            // Three readings missed, and half a minute to spare.
            fresh: now.saturating_sub(host.last_seen)
                <= host.interval_secs.saturating_mul(3).saturating_add(30),
            ..host
        })
        .collect();
    ([(CACHE_CONTROL, "no-store")], Json(served)).into_response()
}

/// The media routes.
pub(crate) fn routes<S>(store: SharedMedia) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/api/media", get(media))
        .route("/api/media/push", post(receive))
        .with_state(store)
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::Request as HttpRequest};
    use pretty_assertions::assert_eq;
    use tower::ServiceExt;

    use super::*;
    use crate::resources::push::token_hash;

    /// A store knowing krill as an agent, read with `access`.
    fn store(access: Option<&str>) -> SharedMedia {
        let mut config = Config::default();
        config
            .resources
            .agents
            .insert("krill".to_string(), token_hash("agent"));
        config.media.access = access.map(token_hash);
        Store::new(&config)
    }

    /// The status and body of `GET /api/media` with `key`.
    async fn get_media(store: &SharedMedia, key: Option<&str>) -> Option<(StatusCode, String)> {
        let mut request = HttpRequest::get("/api/media");
        if let Some(key) = key {
            request = request.header("authorization", format!("Bearer {key}"));
        }
        let response = routes::<()>(store.clone())
            .oneshot(request.body(Body::empty()).ok()?)
            .await
            .ok()?;
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .ok()?;
        Some((status, String::from_utf8(body.to_vec()).ok()?))
    }

    /// The status a push from `host` with `token` gets.
    async fn push(store: &SharedMedia, host: &str, token: &str) -> Option<StatusCode> {
        let body = serde_json::to_vec(&Push {
            host: host.to_string(),
            interval_secs: 10,
            media: Media {
                playing: Some(vec![Playing {
                    title: "Dune".to_string(),
                    ..Playing::default()
                }]),
                ..Media::default()
            },
        })
        .ok()?;
        let request = HttpRequest::post("/api/media/push")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body))
            .ok()?;
        let response = routes::<()>(store.clone()).oneshot(request).await.ok()?;
        Some(response.status())
    }

    #[tokio::test]
    async fn serves_what_an_agent_sent_to_whoever_has_the_key() {
        let store = store(Some("key"));
        assert_eq!(
            get_media(&store, Some("key"))
                .await
                .map(|(status, _)| status),
            Some(StatusCode::NOT_FOUND),
            "no agent sent any yet"
        );
        assert_eq!(
            push(&store, "krill", "agent").await,
            Some(StatusCode::NO_CONTENT)
        );
        let (status, body) = get_media(&store, Some("key")).await.unwrap_or_default();
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(r#""host":"krill""#), "{body}");
        assert!(body.contains(r#""fresh":true"#), "{body}");
        assert!(body.contains("Dune"), "{body}");
    }

    #[rstest::rstest]
    #[case::no_key(Some("key"), None, StatusCode::UNAUTHORIZED)]
    #[case::wrong_key(Some("key"), Some("guess"), StatusCode::UNAUTHORIZED)]
    #[case::the_agents_token(Some("key"), Some("agent"), StatusCode::UNAUTHORIZED)]
    #[case::no_key_configured(None, Some("key"), StatusCode::FORBIDDEN)]
    #[tokio::test]
    async fn shows_nothing_to_anyone_else(
        #[case] access: Option<&str>,
        #[case] key: Option<&str>,
        #[case] expected: StatusCode,
    ) {
        let store = store(access);
        push(&store, "krill", "agent").await;
        assert_eq!(
            get_media(&store, key).await,
            Some((expected, String::new()))
        );
    }

    #[rstest::rstest]
    #[case::wrong_token("krill", "guess")]
    #[case::unlisted_host("worm", "agent")]
    #[tokio::test]
    async fn refuses_a_push_from_anyone_else(#[case] host: &str, #[case] token: &str) {
        let store = store(Some("key"));
        assert_eq!(
            push(&store, host, token).await,
            Some(StatusCode::UNAUTHORIZED)
        );
        assert!(store.hosts.read().await.is_empty());
    }

    #[tokio::test]
    async fn an_old_summary_is_not_fresh() {
        let store = store(Some("key"));
        push(&store, "krill", "agent").await;
        if let Some(host) = store.hosts.write().await.get_mut("krill") {
            host.last_seen -= 120;
        }
        let (_, body) = get_media(&store, Some("key")).await.unwrap_or_default();
        assert!(body.contains(r#""fresh":false"#), "{body}");
    }
}
