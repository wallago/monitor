//! Server core.

use std::sync::Arc;

use axum::{Json, Router, extract::State, http::StatusCode, routing::get, serve};

use crate::{config::Config, network, prelude::*};

/// Liveness probe: answers as long as the server is up.
async fn health() -> StatusCode {
    StatusCode::OK
}

/// Connection state of the personal and external networks.
async fn network_state(State(config): State<Arc<Config>>) -> Json<network::NetworkState> {
    Json(network::state(&config).await)
}

/// Global server routes.
fn routes(config: Arc<Config>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/network", get(network_state))
        .with_state(config)
}

/// Start web services.
pub(super) async fn start(config: &Config) -> Result<()> {
    let (address, port) = (&config.server.address, config.server.port);
    let listener = tokio::net::TcpListener::bind(format!("{address}:{port}")).await?;
    tracing::info!("Server running");
    let routes = routes(Arc::new(config.clone()));
    Ok(serve(listener, routes).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
