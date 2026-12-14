//! Agent mode: samples this machine like the server samples its own, and
//! sends the samples to the server every `push_secs`.
//!
//! Samples the server hasn't taken wait for the next push, up to a day of
//! them, so a network drop leaves no hole; only time the machine was off does.

use std::{collections::VecDeque, time::Duration};

use reqwest::{Client, header::HeaderValue};

use crate::{
    config::{agent::AgentConfig, resources::ResourcesConfig},
    prelude::*,
    resources::{
        Sample, Sampler, Snapshot,
        push::{MAX_SAMPLES, Push},
    },
};

/// How long the agent keeps samples the server hasn't taken.
const KEPT_SECS: u64 = 24 * 3600;
/// How long one push may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Samples waiting to be sent, and what the machine looks like now.
#[derive(Debug, Default)]
struct Outbox {
    /// Samples not sent yet, oldest first.
    samples: VecDeque<Sample>,
    /// The newest reading's uptime and mounts.
    last: Snapshot,
    /// Most samples kept.
    capacity: usize,
}

impl Outbox {
    /// An outbox keeping a day of samples taken every `interval_secs`.
    fn new(interval_secs: u64) -> Self {
        Self {
            capacity: usize::try_from(KEPT_SECS / interval_secs.max(1)).unwrap_or(usize::MAX),
            ..Self::default()
        }
    }

    /// Takes in a reading, dropping the oldest sample when full.
    fn add(&mut self, snapshot: Snapshot) {
        if let Some(sample) = snapshot.sample {
            self.samples.push_back(sample);
        }
        let excess = self.samples.len().saturating_sub(self.capacity);
        self.samples.drain(..excess);
        self.last = snapshot;
    }

    /// The next push: the oldest samples, at most [`MAX_SAMPLES`].
    fn next(&self, host: &str, interval_secs: u64, push_secs: u64) -> Push {
        Push {
            host: host.to_string(),
            interval_secs,
            push_secs,
            uptime_secs: self.last.uptime_secs,
            mounts: self.last.mounts.clone(),
            samples: self.samples.iter().take(MAX_SAMPLES).copied().collect(),
        }
    }

    /// Drops the `count` oldest samples, once the server has them.
    fn sent(&mut self, count: usize) {
        self.samples.drain(..count.min(self.samples.len()));
    }
}

/// Where and how pushes go.
#[derive(Debug)]
struct Sender {
    /// HTTP client, reused across pushes.
    client: Client,
    /// `<url>/api/resources/push`.
    url: String,
    /// `Bearer <token>`.
    bearer: HeaderValue,
}

impl Sender {
    /// A sender to the server `config` names.
    fn new(config: &AgentConfig) -> Result<Self> {
        let mut bearer = HeaderValue::from_str(&format!("Bearer {}", config.token()?))
            .map_err(|_| Error::Config("the agent token is not a valid header value".into()))?;
        bearer.set_sensitive(true);
        // reqwest is built without a crypto provider; this picks ring. It is
        // an error only if one is already installed, which is just as good.
        #[expect(
            deprecated,
            reason = "aws-lc, the provider with post-quantum key exchange, fails deny.toml's licence list"
        )]
        let _already = rustls::crypto::ring::default_provider().install_default();
        Ok(Self {
            client: Client::builder().timeout(TIMEOUT).build()?,
            url: format!("{}/api/resources/push", config.url.trim_end_matches('/')),
            bearer,
        })
    }

    /// Sends `push`.
    async fn send(&self, push: &Push) -> Result<()> {
        let body = serde_json::to_vec(push).map_err(std::io::Error::other)?;
        self.client
            .post(&self.url)
            .header("authorization", self.bearer.clone())
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}

/// Samples this machine and sends what it reads to the server, until the
/// process stops.
///
/// # Errors
///
/// Returns an error if the token can't be read; a push that fails is logged
/// and retried.
pub(crate) async fn start(resources: &ResourcesConfig, config: &AgentConfig) -> Result<()> {
    let sender = Sender::new(config)?;
    let mut sampler = Sampler::new(resources);
    let host = config.host.clone().unwrap_or_else(|| sampler.host());
    let interval_secs = resources.interval_secs.max(1);
    let push_secs = config.push_secs.max(1);
    let mut outbox = Outbox::new(interval_secs);
    tracing::info!("Sending {host}'s resources to {}", config.url);

    let mut read_ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    read_ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut push_ticks = tokio::time::interval(Duration::from_secs(push_secs));
    push_ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first push waits for samples.
    push_ticks.tick().await;
    let mut failing = false;
    loop {
        tokio::select! {
            _ = read_ticks.tick() => {
                if let Some(snapshot) = sampler.read().await {
                    outbox.add(snapshot);
                }
            }
            _ = push_ticks.tick() => {
                // A backlog goes in parts, one after the other.
                loop {
                    let push = outbox.next(&host, interval_secs, push_secs);
                    let count = push.samples.len();
                    match sender.send(&push).await {
                        Ok(()) => {
                            if failing {
                                tracing::info!("Server reachable again");
                                failing = false;
                            }
                            outbox.sent(count);
                            if count < MAX_SAMPLES || outbox.samples.is_empty() {
                                break;
                            }
                        }
                        Err(error) => {
                            if !failing {
                                tracing::warn!(
                                    "Could not send resources, keeping them for the next try: {error}"
                                );
                                failing = true;
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::resources::Metrics;

    /// A reading whose sample is taken at `t`.
    fn snapshot(t: u64) -> Snapshot {
        Snapshot {
            sample: Some(Sample {
                t,
                metrics: Metrics::default(),
            }),
            uptime_secs: u32::try_from(t).ok().map(f64::from),
            mounts: Vec::new(),
        }
    }

    #[test]
    fn keeps_a_day_of_samples() {
        let mut outbox = Outbox::new(3600);
        for hour in 0..30 {
            outbox.add(snapshot(hour * 3600));
        }
        assert_eq!(outbox.samples.len(), 24);
        assert_eq!(
            outbox.samples.front().map(|sample| sample.t),
            Some(6 * 3600)
        );
    }

    #[test]
    fn sends_a_backlog_in_parts_and_drops_what_was_sent() {
        let mut outbox = Outbox::new(5);
        for i in 0..1000 {
            outbox.add(snapshot(i * 5));
        }
        let push = outbox.next("squid", 5, 15);
        assert_eq!(push.samples.len(), MAX_SAMPLES);
        assert_eq!(push.uptime_secs, Some(999.0 * 5.0));
        outbox.sent(push.samples.len());
        let rest = outbox.next("squid", 5, 15);
        assert_eq!(rest.samples.len(), 1000 - MAX_SAMPLES);
        assert_eq!(
            rest.samples.first().map(|sample| sample.t),
            Some(MAX_SAMPLES as u64 * 5)
        );
    }

    #[test]
    fn the_first_reading_has_no_sample_to_send() {
        let mut outbox = Outbox::new(5);
        outbox.add(Snapshot {
            uptime_secs: Some(1.0),
            ..Snapshot::default()
        });
        assert_eq!(outbox.samples, VecDeque::new());
        assert_eq!(outbox.next("squid", 5, 15).uptime_secs, Some(1.0));
    }

    #[tokio::test]
    async fn a_push_to_nowhere_is_an_error() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "{}-{}-agent-send",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::write(&path, "token")?;
        // Nothing listens on port 9 of the loopback.
        let sender = Sender::new(&AgentConfig {
            url: "http://127.0.0.1:9".to_string(),
            token_file: Some(path),
            host: None,
            push_secs: 15,
        })?;
        assert!(sender.send(&Push::default()).await.is_err());
        Ok(())
    }
}
