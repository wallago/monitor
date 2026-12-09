//! Server core.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, Method, StatusCode},
    routing::get,
    serve,
};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::{config::Config, network, prelude::*};

/// Liveness probe: answers as long as the server is up.
async fn health() -> StatusCode {
    StatusCode::OK
}

/// Connection state of the personal and external networks.
async fn network_state(State(config): State<Arc<Config>>) -> Json<network::NetworkState> {
    Json(network::state(&config).await)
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
}

/// Global server routes.
fn routes(config: Arc<Config>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/network", get(network_state))
        .layer(cors())
        .with_state(config)
}

/// Start web services.
pub(super) async fn start(config: &Config) -> Result<()> {
    let address = format!("{}:{}", config.server.address, config.server.port);
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|source| Error::Bind {
            address: address.clone(),
            source,
        })?;
    tracing::info!("Server listening on {address}");
    let routes = routes(Arc::new(config.clone()));
    Ok(serve(listener, routes).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Access-Control-Allow-Origin` the server answers a request from `origin` with.
    async fn allowed_origin(origin: &str) -> Option<HeaderValue> {
        use tower::ServiceExt;

        let request = axum::http::Request::get("/health")
            .header("origin", origin)
            .body(axum::body::Body::empty())
            .ok()?;
        let response = routes(Arc::new(Config::default()))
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
    async fn other_sites_may_not() {
        assert_eq!(allowed_origin("https://example.com").await, None);
    }

    #[tokio::test]
    async fn start_fails_on_an_address_it_cannot_bind() {
        let mut config = Config::default();
        config.server.address = String::new();
        let error = start(&config).await.err();
        assert!(
            matches!(&error, Some(Error::Bind { address, .. }) if address == ":3000"),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn network_state_answers_even_when_tools_are_missing() {
        let mut config = Config::default();
        config.wireguard.command = "/nonexistent/wg".to_string();
        config.headscale.command = "/nonexistent/headscale".to_string();
        let Json(state) = network_state(State(Arc::new(config))).await;
        assert!(!state.personal.up);
        assert!(!state.external.up);
    }
}
