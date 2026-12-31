//! Server core.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, Method, StatusCode, header::AUTHORIZATION},
    routing::get,
    serve,
};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::{
    config::Config,
    history::{History, SharedHistory},
    media, network,
    prelude::*,
    resources, services,
};

/// What every handler can read.
#[derive(Clone, Debug)]
struct AppState {
    /// The loaded config.
    config: Arc<Config>,
    /// What the background checks recorded.
    history: SharedHistory,
    /// What the resource sampler gathered.
    resources: resources::SharedStore,
    /// What the service checks gathered.
    services: services::SharedServices,
    /// What the agents sent of their media stacks.
    media: media::SharedMedia,
}

/// Liveness probe: answers as long as the server is up.
async fn health() -> StatusCode {
    StatusCode::OK
}

/// Connection state of the personal and external networks.
async fn network_state(State(state): State<AppState>) -> Json<network::NetworkState> {
    Json(network::state(&state.config).await)
}

/// Every device's past checks, by device id, oldest first.
async fn history(State(state): State<AppState>) -> Json<History> {
    Json(state.history.read().await.clone())
}

/// Origins of the Tauri app's page: `tauri://localhost` on Linux and macOS,
/// `http(s)://tauri.localhost` on Windows and Android.
const NATIVE_APP_ORIGINS: [&str; 3] = [
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

/// Lets the native app, which serves its own page, read the API. A browser
/// on any other site still can't.
fn cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            NATIVE_APP_ORIGINS.map(HeaderValue::from_static),
        ))
        .allow_methods([Method::GET])
        // The media page's key.
        .allow_headers([AUTHORIZATION])
}

/// Global server routes.
fn routes(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/network", get(network_state))
        .route("/api/history", get(history))
        .merge(resources::routes(state.resources.clone()))
        .merge(services::routes(state.services.clone()))
        .merge(media::routes(state.media.clone()))
        .layer(cors())
        .with_state(state)
}

/// Start web services.
pub(super) async fn start(
    config: &Config,
    history: SharedHistory,
    resources: resources::SharedStore,
    services: services::SharedServices,
    media: media::SharedMedia,
) -> Result<()> {
    let (address, port) = (&config.server.address, config.server.port);
    let listener = tokio::net::TcpListener::bind(format!("{address}:{port}")).await?;
    tracing::info!("Server running");
    let routes = routes(AppState {
        config: Arc::new(config.clone()),
        history,
        resources,
        services,
        media,
    });
    Ok(serve(listener, routes).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handlers' state for `config`, with no history yet.
    fn app_state(config: Config) -> AppState {
        AppState {
            media: media::Store::new(&config),
            config: Arc::new(config),
            history: SharedHistory::default(),
            resources: resources::SharedStore::default(),
            services: services::SharedServices::default(),
        }
    }

    /// The `Access-Control-Allow-Origin` the server answers a request from `origin` with.
    async fn allowed_origin(origin: &str) -> Option<HeaderValue> {
        use tower::ServiceExt;

        let request = axum::http::Request::get("/health")
            .header("origin", origin)
            .body(axum::body::Body::empty())
            .ok()?;
        let response = routes(app_state(Config::default()))
            .oneshot(request)
            .await
            .ok()?;
        response
            .headers()
            .get("access-control-allow-origin")
            .cloned()
    }

    #[rstest::rstest]
    #[case("tauri://localhost")]
    #[case("http://tauri.localhost")]
    #[tokio::test]
    async fn the_native_app_may_read_the_api(#[case] origin: &str) {
        assert_eq!(
            allowed_origin(origin).await,
            HeaderValue::from_str(origin).ok()
        );
    }

    #[tokio::test]
    async fn the_native_app_may_send_the_media_key() {
        use tower::ServiceExt;

        let request = axum::http::Request::options("/api/media")
            .header("origin", "tauri://localhost")
            .header("access-control-request-method", "GET")
            .header("access-control-request-headers", "authorization")
            .body(axum::body::Body::empty())
            .unwrap_or_default();
        let allowed = routes(app_state(Config::default()))
            .oneshot(request)
            .await
            .ok()
            .and_then(|response| {
                response
                    .headers()
                    .get("access-control-allow-headers")
                    .cloned()
            });
        assert_eq!(allowed, Some(HeaderValue::from_static("authorization")));
    }

    #[tokio::test]
    async fn other_sites_may_not() {
        assert_eq!(allowed_origin("https://example.com").await, None);
    }

    #[tokio::test]
    async fn network_state_answers_even_when_tools_are_missing() {
        let mut config = Config::default();
        config.wireguard.command = "/nonexistent/wg".to_string();
        config.headscale.command = "/nonexistent/headscale".to_string();
        let Json(state) = network_state(State(app_state(config))).await;
        assert!(!state.personal.up);
        assert!(!state.external.up);
    }

    #[tokio::test]
    async fn history_serves_what_the_checks_recorded() {
        let state = app_state(Config::default());
        state.history.write().await.insert(
            "personal:squid".to_string(),
            vec![crate::history::Sample {
                t: 1000,
                up: true,
                age: Some(5),
            }],
        );
        let Json(served) = history(State(state)).await;
        assert_eq!(
            serde_json::to_string(&served).ok().as_deref(),
            Some(r#"{"personal:squid":[{"t":1000,"up":true,"age":5}]}"#)
        );
    }
}
