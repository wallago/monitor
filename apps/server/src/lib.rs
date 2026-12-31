//! Self-hosted service to monitor home network, devices and homelab from anywhere.

/// Agent mode: sends this machine's resources to a server elsewhere.
pub(crate) mod agent;
/// Alerts sent to ntfy when a service goes down or an agent goes quiet.
pub(crate) mod alerts;
/// Main application.
pub mod app;
/// Command-line arguments parser.
pub mod args;
/// Config file.
pub mod config;
/// Error handler implementation.
pub mod error;
/// Helper functions.
pub mod help;
/// Background checks and the uptime history they build.
pub(crate) mod history;
/// The media stack of an agent's machine, such as Jellyfin and Radarr.
pub(crate) mod media;
/// Connection state of the personal and external networks.
pub(crate) mod network;
/// Common types that can be glob-imported for convenience.
pub mod prelude;
/// This machine's CPU, GPU, memory, power, temperatures, disks and network.
pub(crate) mod resources;
/// Services on this machine and other hosts, such as `atticd`.
pub(crate) mod services;

/// Web layer.
pub mod server;

use prelude::*;

use crate::config::Config;

/// Runs `server`.
///
/// # Errors
///
/// Returns an [`Error`] if the config can't be loaded or a component fails
/// to start.
pub async fn run(args: &Args) -> Result<()> {
    better_panic::install();
    let config = Config::load(args.config.as_deref())?;
    tracing::debug!("Loaded {config:?}");
    if let Some(agent) = &config.agent {
        // An agent runs nothing but its sampler and its pushes.
        tokio::select! {
            result = tokio::signal::ctrl_c() => {
                tracing::info!("Interrupted: {:?}", result);
            },
            result = agent::start(&config, agent) => {
                tracing::info!("Agent stopped: {:?}", result);
                result?;
            },
        }
        return Ok(());
    }
    // A bad Supabase setting stops the server here, before it starts.
    let store = config
        .supabase
        .as_ref()
        .map(history::Store::new)
        .transpose()?;
    let history = history::SharedHistory::default();
    let resources = resources::SharedStore::default();
    let services = services::SharedServices::default();

    let alerts = {
        let (ntfy, resources, services) =
            (config.ntfy.as_ref(), resources.clone(), services.clone());
        async move {
            match ntfy {
                Some(ntfy) => alerts::start(ntfy, resources, services).await,
                None => alerts::disabled().await,
            }
        }
    };

    // Runs until Ctrl-C or until any component stops.
    tokio::select! {
        result = tokio::signal::ctrl_c() => {
            tracing::info!("Interrupted: {:?}", result);
        },
        result = server::start(&config, history.clone(), resources.clone(), services.clone(), media::Store::new(&config)) => {
            tracing::info!("Server stopped: {:?}", result);
        },
        result = history::start(&config, store.clone(), history) => {
            tracing::info!("Background checks stopped: {:?}", result);
        },
        result = resources::start(&config.resources, store.clone(), resources) => {
            tracing::info!("Resource sampling stopped: {:?}", result);
        },
        result = alerts => {
            tracing::info!("Alerts stopped: {:?}", result);
            result?;
        },
        result = services::start(&config.services, &config.resources, store, services) => {
            tracing::info!("Service checks stopped: {:?}", result);
            result?;
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn example_config_loads() -> Result<()> {
        // Only written when an option adds settings.
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("config.example.toml");
        if path.exists() {
            Config::from_file(&path)?;
        }
        Ok(())
    }
}
