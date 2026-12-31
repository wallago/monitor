//! Agent mode: samples this machine like the server samples its own, checks
//! its services, and sends both to the server every `push_secs`. The media
//! stack, if there is one, goes on its own timer: only its newest state counts.
//!
//! Samples and checks the server hasn't taken wait for the next push, up to a
//! day of them, so a network drop leaves no hole; only time the machine was
//! off does.

use std::{collections::VecDeque, time::Duration};

use reqwest::{Client, header::HeaderValue};
use serde::Serialize;

use crate::{
    config::{Config, agent::AgentConfig},
    media::{self, Reader as MediaReader},
    prelude::*,
    resources::{
        Sample, Sampler, Snapshot,
        push::{MAX_SAMPLES, Push},
        unix_now,
    },
    services::{
        Checker, Reading,
        push::{MAX_READINGS, Push as ServicesPush},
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
    /// The server's address, without a trailing `/`.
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
            url: config.url.trim_end_matches('/').to_string(),
            bearer,
        })
    }

    /// Sends `push` to the server's `path`.
    async fn send<T: Serialize>(&self, path: &str, push: &T) -> Result<()> {
        let body = serde_json::to_vec(push).map_err(std::io::Error::other)?;
        self.client
            .post(format!("{}{path}", self.url))
            .header("authorization", self.bearer.clone())
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}

/// Service checks waiting to be sent.
#[derive(Debug, Default)]
struct CheckOutbox {
    /// Checks not sent yet, oldest first.
    readings: VecDeque<Reading>,
    /// Most checks kept.
    capacity: usize,
}

impl CheckOutbox {
    /// An outbox keeping a day of checks of `services` services, taken every
    /// `interval_secs`.
    fn new(interval_secs: u64, services: usize) -> Self {
        let per_service = usize::try_from(KEPT_SECS / interval_secs.max(1)).unwrap_or(usize::MAX);
        Self {
            readings: VecDeque::new(),
            capacity: per_service.saturating_mul(services.max(1)),
        }
    }

    /// Takes in a round of checks, dropping the oldest when full.
    fn add(&mut self, readings: Vec<Reading>) {
        self.readings.extend(readings);
        let excess = self.readings.len().saturating_sub(self.capacity);
        self.readings.drain(..excess);
    }

    /// The next push: the oldest checks, at most [`MAX_READINGS`].
    fn next(&self, host: &str, interval_secs: u64) -> ServicesPush {
        ServicesPush {
            host: host.to_string(),
            interval_secs,
            readings: self.readings.iter().take(MAX_READINGS).cloned().collect(),
        }
    }

    /// Drops the `count` oldest checks, once the server has them.
    fn sent(&mut self, count: usize) {
        self.readings.drain(..count.min(self.readings.len()));
    }
}

/// Logs a push's outcome once per change, so a long outage logs twice.
#[derive(Debug, Default)]
struct Health {
    /// Whether the last push failed.
    failing: bool,
}

impl Health {
    /// Notes that a push worked.
    fn ok(&mut self) {
        if self.failing {
            tracing::info!("Server reachable again");
            self.failing = false;
        }
    }

    /// Notes that a push of `what` failed with `error`.
    fn failed(&mut self, what: &str, error: &Error) {
        if !self.failing {
            tracing::warn!("Could not send {what}, trying again: {error}");
            self.failing = true;
        }
    }
}

/// Reads the media stack and sends what it sees every `interval_secs`, until
/// the process stops; waits forever if there is none.
async fn send_media(reader: Option<MediaReader>, interval_secs: u64, sender: &Sender, host: &str) {
    let Some(mut reader) = reader else {
        return std::future::pending().await;
    };
    let mut ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut health = Health::default();
    loop {
        ticks.tick().await;
        let push = media::Push {
            host: host.to_string(),
            interval_secs,
            media: reader.read().await,
        };
        match sender.send("/api/media/push", &push).await {
            Ok(()) => health.ok(),
            Err(error) => health.failed("the media stack", &error),
        }
    }
}

/// Samples this machine, checks its services, and sends what it gathers to
/// the server, until the process stops.
///
/// # Errors
///
/// Returns an error if the token or an app's API key can't be read; a push that fails is logged
/// and retried.
pub(crate) async fn start(config: &Config, agent: &AgentConfig) -> Result<()> {
    let resources = &config.resources;
    let sender = Sender::new(agent)?;
    let checker = Checker::new(&config.services)?;
    let mut sampler = Sampler::new(resources);
    let host = agent.host.clone().unwrap_or_else(|| sampler.host());
    let interval_secs = resources.interval_secs.max(1);
    let check_secs = config.services.interval_secs.max(1);
    let push_secs = agent.push_secs.max(1);
    let mut outbox = Outbox::new(interval_secs);
    let mut checks = CheckOutbox::new(check_secs, config.services.checks.len());
    tracing::info!("Sending {host}'s resources to {}", agent.url);

    let mut read_ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    read_ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut check_ticks = tokio::time::interval(Duration::from_secs(check_secs));
    check_ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut push_ticks = tokio::time::interval(Duration::from_secs(push_secs));
    push_ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first push waits for samples.
    push_ticks.tick().await;
    let mut health = Health::default();
    let media = &config.media;
    let reader = media.reads().then(|| MediaReader::new(media)).transpose()?;
    let sending_media = send_media(reader, media.interval_secs.max(1), &sender, &host);
    tokio::pin!(sending_media);
    loop {
        tokio::select! {
            () = &mut sending_media => {}
            _ = read_ticks.tick() => {
                if let Some(snapshot) = sampler.read().await {
                    outbox.add(snapshot);
                }
            }
            _ = check_ticks.tick(), if !checker.is_empty() => {
                checks.add(checker.check_all(unix_now()).await);
            }
            _ = push_ticks.tick() => {
                // A backlog goes in parts, one after the other.
                loop {
                    let push = outbox.next(&host, interval_secs, push_secs);
                    let count = push.samples.len();
                    match sender.send("/api/resources/push", &push).await {
                        Ok(()) => {
                            health.ok();
                            outbox.sent(count);
                            if count < MAX_SAMPLES || outbox.samples.is_empty() {
                                break;
                            }
                        }
                        Err(error) => {
                            health.failed("resources", &error);
                            break;
                        }
                    }
                }
                while !checks.readings.is_empty() && !health.failing {
                    let push = checks.next(&host, check_secs);
                    let count = push.readings.len();
                    match sender.send("/api/services/push", &push).await {
                        Ok(()) => checks.sent(count),
                        Err(error) => health.failed("service checks", &error),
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

    #[test]
    fn keeps_a_day_of_checks_and_sends_them_in_parts() {
        let mut checks = CheckOutbox::new(3600, 2);
        for hour in 0..30 {
            checks.add(vec![
                Reading {
                    name: "a".to_string(),
                    t: hour * 3600,
                    ..Reading::default()
                },
                Reading {
                    name: "b".to_string(),
                    t: hour * 3600,
                    ..Reading::default()
                },
            ]);
        }
        assert_eq!(checks.readings.len(), 48);
        assert_eq!(checks.readings.front().map(|r| r.t), Some(6 * 3600));
        let push = checks.next("krill", 3600);
        assert_eq!(push.readings.len(), 48);
        checks.sent(push.readings.len());
        assert_eq!(checks.readings, VecDeque::new());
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
        assert!(
            sender
                .send("/api/resources/push", &Push::default())
                .await
                .is_err()
        );
        Ok(())
    }
}
