//! Sends an alert to an ntfy topic when a service goes down or an agent stops
//! reporting, and another once it recovers.
//!
//! Only changes are sent, never every check, and a change has to hold for
//! `[ntfy] confirm` looks in a row first, so a blip or a restart stays quiet.
//! Everything starts out assumed up: what is down when the server starts is
//! sent once it has held that long. A host gone quiet sends one alert for
//! itself, not one per service.

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use reqwest::{Client, header::HeaderValue};
use serde::Serialize;

use crate::{
    config::ntfy::NtfyConfig,
    prelude::*,
    resources::{SharedStore, unix_now},
    services::SharedServices,
};

/// Seconds an ntfy request may take.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Most alerts kept for a later try while ntfy is out of reach; older ones
/// are dropped first.
const OUTBOX_KEPT: usize = 100;

/// ntfy's priorities: `high` sounds and pops up, `low` stays silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
enum Priority {
    /// Shown without a sound.
    Low,
    /// Sounds and pops up.
    High,
}

impl From<Priority> for u8 {
    fn from(priority: Priority) -> Self {
        match priority {
            Priority::Low => 2,
            Priority::High => 4,
        }
    }
}

/// What is watched.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Subject {
    /// A service of a host.
    Service {
        /// Machine name.
        host: String,
        /// Service name.
        service: String,
    },
    /// An agent's host, by whether it still reports.
    Agent {
        /// Machine name.
        host: String,
    },
}

/// What one look saw of one subject.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Observation {
    /// What it is of.
    subject: Subject,
    /// Whether it is fine.
    up: bool,
    /// Why it is not, to show in the alert.
    detail: Option<String>,
}

/// One message to the topic.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Alert {
    /// Its title.
    title: String,
    /// Its text.
    message: String,
    /// How loudly it arrives.
    priority: Priority,
    /// ntfy tag, shown as an emoji.
    tag: &'static str,
}

/// One subject's state, as last sent.
#[derive(Clone, Copy, Debug, Default)]
struct Track {
    /// When it went down, as sent; none while it is up.
    down_since: Option<u64>,
    /// Looks in a row that disagreed with the state sent, and when the
    /// first of them was.
    pending: Option<(u32, u64)>,
}

/// Every subject's state, turning looks into alerts.
#[derive(Debug)]
struct Tracker {
    /// Looks in a row a change must hold before it is sent.
    confirm: u32,
    /// Each subject, once seen.
    tracks: BTreeMap<Subject, Track>,
}

impl Tracker {
    /// A tracker sending a change once it holds `confirm` looks in a row.
    fn new(confirm: u32) -> Self {
        Self {
            confirm: confirm.max(1),
            tracks: BTreeMap::new(),
        }
    }

    /// Takes in one look, at `now`, and returns the alerts it confirms. A
    /// subject missing from the look keeps its state.
    fn observe(&mut self, observations: Vec<Observation>, now: u64) -> Vec<Alert> {
        let mut alerts = Vec::new();
        for observation in observations {
            let track = self.tracks.entry(observation.subject.clone()).or_default();
            if observation.up == track.down_since.is_none() {
                track.pending = None;
                continue;
            }
            let (count, first) = track.pending.map_or((1, now), |(n, t)| (n + 1, t));
            if count < self.confirm {
                track.pending = Some((count, first));
                continue;
            }
            track.pending = None;
            if observation.up {
                let since = track.down_since.take().unwrap_or(first);
                alerts.push(recovered(&observation.subject, first.saturating_sub(since)));
            } else {
                track.down_since = Some(first);
                alerts.push(down(&observation));
            }
        }
        alerts
    }
}

/// The alert for a subject that went down.
fn down(observation: &Observation) -> Alert {
    let (title, message) = match &observation.subject {
        Subject::Service { host, service } => (
            format!("{service} is down on {host}"),
            observation
                .detail
                .clone()
                .unwrap_or_else(|| "Its check failed.".to_string()),
        ),
        Subject::Agent { host } => (
            format!("{host} stopped reporting"),
            observation
                .detail
                .clone()
                .unwrap_or_else(|| "Its agent has gone quiet.".to_string()),
        ),
    };
    Alert {
        title,
        message,
        priority: Priority::High,
        tag: "rotating_light",
    }
}

/// The alert for a subject back up after `secs` down.
fn recovered(subject: &Subject, secs: u64) -> Alert {
    let (title, message) = match subject {
        Subject::Service { host, service } => (
            format!("{service} is back up on {host}"),
            format!("Down for {}.", duration(secs)),
        ),
        Subject::Agent { host } => (
            format!("{host} is reporting again"),
            format!("Quiet for {}.", duration(secs)),
        ),
    };
    Alert {
        title,
        message,
        priority: Priority::Low,
        tag: "white_check_mark",
    }
}

/// `secs` the way a person says it: `40 s`, `6 min`, `2 h 5 min`, `3 d 4 h`.
fn duration(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        3600..86_400 => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
        _ => format!("{} d {} h", secs / 86_400, secs % 86_400 / 3600),
    }
}

/// What the alerts watch now: every agent, and the services of hosts still
/// checking.
async fn look(resources: &SharedStore, services: &SharedServices, now: u64) -> Vec<Observation> {
    let agents = resources.read().await.agents(now);
    let statuses = services.read().await.statuses(now);
    let agents = agents.into_iter().map(|agent| Observation {
        detail: Some(format!(
            "Last report {} ago.",
            duration(now.saturating_sub(agent.last_seen))
        )),
        up: agent.online,
        subject: Subject::Agent { host: agent.host },
    });
    let services = statuses.into_iter().map(|status| Observation {
        subject: Subject::Service {
            host: status.host,
            service: status.service,
        },
        up: status.up,
        detail: status.detail,
    });
    agents.chain(services).collect()
}

/// What ntfy's JSON publishing takes.
#[derive(Debug, Serialize)]
struct Publish<'a> {
    /// Topic it goes to.
    topic: &'a str,
    /// Its title.
    title: &'a str,
    /// Its text.
    message: &'a str,
    /// How loudly it arrives.
    priority: Priority,
    /// Emoji tags.
    tags: [&'a str; 1],
    /// Page opened on a tap.
    #[serde(skip_serializing_if = "Option::is_none")]
    click: Option<&'a str>,
}

/// Where and how alerts go.
#[derive(Debug)]
struct Sender {
    /// HTTP client, reused across alerts.
    client: Client,
    /// The ntfy server, without a trailing `/`.
    url: String,
    /// Topic the alerts go to.
    topic: String,
    /// `Bearer <token>`, if there is a token.
    bearer: Option<HeaderValue>,
    /// Page opened on a tap.
    click: Option<String>,
}

impl Sender {
    /// A sender to the topic `config` names.
    fn new(config: &NtfyConfig) -> Result<Self> {
        let bearer = config
            .token()?
            .map(|token| {
                let mut bearer =
                    HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                        Error::Config("the ntfy token is not a valid header value".into())
                    })?;
                bearer.set_sensitive(true);
                Ok::<_, Error>(bearer)
            })
            .transpose()?;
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
            topic: config.topic.clone(),
            bearer,
            click: config.click.clone(),
        })
    }

    /// Publishes `alert`.
    async fn send(&self, alert: &Alert) -> Result<()> {
        let body = serde_json::to_vec(&Publish {
            topic: &self.topic,
            title: &alert.title,
            message: &alert.message,
            priority: alert.priority,
            tags: [alert.tag],
            click: self.click.as_deref(),
        })
        .map_err(std::io::Error::other)?;
        let mut request = self
            .client
            .post(&self.url)
            .header("content-type", "application/json")
            .body(body);
        if let Some(bearer) = &self.bearer {
            request = request.header("authorization", bearer.clone());
        }
        request.send().await?.error_for_status()?;
        Ok(())
    }

    /// Sends what waits in `outbox`, oldest first, and stops at the first
    /// failure to try again later.
    async fn flush(&self, outbox: &mut VecDeque<Alert>) {
        while let Some(alert) = outbox.front() {
            if let Err(error) = self.send(alert).await {
                tracing::warn!("Could not send {} alerts to ntfy: {error}", outbox.len());
                return;
            }
            tracing::info!("Sent alert: {}", alert.title);
            outbox.pop_front();
        }
    }
}

/// Looks at the agents and services every `[ntfy] interval_secs` and sends
/// what changed, until the process stops.
///
/// # Errors
///
/// Returns an error if the token can't be read or the HTTP client can't be
/// built; a send that fails is logged and retried at the next look.
pub(crate) async fn start(
    config: &NtfyConfig,
    resources: SharedStore,
    services: SharedServices,
) -> Result<()> {
    let sender = Sender::new(config)?;
    let mut tracker = Tracker::new(config.confirm);
    let mut outbox = VecDeque::new();
    let mut ticks = tokio::time::interval(Duration::from_secs(config.interval_secs.max(1)));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick is now: give checks and agents a moment to come in.
    ticks.tick().await;
    loop {
        ticks.tick().await;
        let now = unix_now();
        outbox.extend(tracker.observe(look(&resources, &services, now).await, now));
        let excess = outbox.len().saturating_sub(OUTBOX_KEPT);
        outbox.drain(..excess);
        sender.flush(&mut outbox).await;
    }
}

/// Never sends: there is no `[ntfy]`.
pub(crate) async fn disabled() -> Result<()> {
    std::future::pending::<()>().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    /// attic on coral, up or down.
    fn attic(up: bool) -> Observation {
        Observation {
            subject: Subject::Service {
                host: "coral".to_string(),
                service: "attic".to_string(),
            },
            up,
            detail: (!up).then(|| "failed (failed)".to_string()),
        }
    }

    #[test]
    fn sends_a_change_once_it_holds() {
        let mut tracker = Tracker::new(2);
        assert_eq!(tracker.observe(vec![attic(true)], 0), vec![]);
        assert_eq!(tracker.observe(vec![attic(false)], 30), vec![]);
        let alerts = tracker.observe(vec![attic(false)], 60);
        assert_eq!(
            alerts,
            vec![Alert {
                title: "attic is down on coral".to_string(),
                message: "failed (failed)".to_string(),
                priority: Priority::High,
                tag: "rotating_light",
            }]
        );
        // Still down: nothing more.
        assert_eq!(tracker.observe(vec![attic(false)], 90), vec![]);
        assert_eq!(tracker.observe(vec![attic(true)], 400), vec![]);
        let alerts = tracker.observe(vec![attic(true)], 430);
        assert_eq!(
            alerts,
            vec![Alert {
                title: "attic is back up on coral".to_string(),
                message: "Down for 6 min.".to_string(),
                priority: Priority::Low,
                tag: "white_check_mark",
            }]
        );
    }

    #[test]
    fn a_blip_stays_quiet() {
        let mut tracker = Tracker::new(2);
        assert_eq!(tracker.observe(vec![attic(false)], 0), vec![]);
        assert_eq!(tracker.observe(vec![attic(true)], 30), vec![]);
        assert_eq!(tracker.observe(vec![attic(false)], 60), vec![]);
        assert_eq!(tracker.observe(vec![attic(true)], 90), vec![]);
    }

    #[test]
    fn down_at_start_is_sent_once_it_holds() {
        let mut tracker = Tracker::new(2);
        assert_eq!(tracker.observe(vec![attic(false)], 0), vec![]);
        assert_eq!(tracker.observe(vec![attic(false)], 30).len(), 1);
    }

    #[test]
    fn a_missing_subject_keeps_its_state() {
        let mut tracker = Tracker::new(1);
        assert_eq!(tracker.observe(vec![attic(false)], 0).len(), 1);
        assert_eq!(tracker.observe(vec![], 30), vec![]);
        assert_eq!(tracker.observe(vec![attic(false)], 60), vec![]);
    }

    #[test]
    fn an_agent_going_quiet_says_when_it_last_reported() {
        let mut tracker = Tracker::new(1);
        let quiet = Observation {
            subject: Subject::Agent {
                host: "krill".to_string(),
            },
            up: false,
            detail: Some("Last report 4 min ago.".to_string()),
        };
        let alerts = tracker.observe(vec![quiet], 0);
        assert_eq!(
            alerts
                .first()
                .map(|alert| (alert.title.as_str(), alert.message.as_str())),
            Some(("krill stopped reporting", "Last report 4 min ago."))
        );
    }

    #[test]
    fn durations_read_like_speech() {
        assert_eq!(duration(40), "40 s");
        assert_eq!(duration(360), "6 min");
        assert_eq!(duration(7500), "2 h 5 min");
        assert_eq!(duration(273_600), "3 d 4 h");
    }

    /// What a stand-in ntfy received: each request's `authorization` and body.
    type Seen = std::sync::Arc<tokio::sync::Mutex<Vec<(Option<String>, serde_json::Value)>>>;

    /// A stand-in ntfy, keeping what it receives.
    async fn ntfy(
        axum::extract::State(seen): axum::extract::State<Seen>,
        headers: axum::http::HeaderMap,
        axum::Json(body): axum::Json<serde_json::Value>,
    ) {
        let auth = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        seen.lock().await.push((auth, body));
    }

    #[tokio::test]
    async fn sends_with_the_token_and_keeps_what_fails() -> Result<()> {
        let seen = Seen::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let app = axum::Router::new()
            .route("/", axum::routing::post(ntfy))
            .with_state(seen.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let path = std::env::temp_dir().join(format!("monitor-alerts-{}", std::process::id()));
        std::fs::write(&path, "tk_test")?;
        let config = NtfyConfig {
            url: format!("http://{address}/"),
            topic: "monitor".to_string(),
            token_file: Some(path),
            click: Some("https://monitor.example".to_string()),
            interval_secs: 30,
            confirm: 2,
        };
        let mut outbox = VecDeque::from(Tracker::new(1).observe(vec![attic(false)], 0));
        Sender::new(&config)?.flush(&mut outbox).await;
        assert_eq!(outbox, VecDeque::new());
        let seen = seen.lock().await.clone();
        assert_eq!(seen.len(), 1);
        let (auth, body) = seen.first().cloned().unwrap_or_default();
        assert_eq!(auth.as_deref(), Some("Bearer tk_test"));
        assert_eq!(body["topic"], "monitor");
        assert_eq!(body["click"], "https://monitor.example");

        // Nothing listens on port 9 of the loopback: the alert waits.
        let nowhere = NtfyConfig {
            url: "http://127.0.0.1:9".to_string(),
            token_file: None,
            ..config
        };
        let mut outbox = VecDeque::from(Tracker::new(1).observe(vec![attic(false)], 0));
        Sender::new(&nowhere)?.flush(&mut outbox).await;
        assert_eq!(outbox.len(), 1);
        Ok(())
    }

    #[test]
    fn publishes_ntfy_json() -> std::result::Result<(), serde_json::Error> {
        let json = serde_json::to_value(Publish {
            topic: "monitor",
            title: "attic is down on coral",
            message: "failed (failed)",
            priority: Priority::High,
            tags: ["rotating_light"],
            click: None,
        })?;
        assert_eq!(
            json,
            serde_json::json!({
                "topic": "monitor",
                "title": "attic is down on coral",
                "message": "failed (failed)",
                "priority": 4,
                "tags": ["rotating_light"],
            })
        );
        Ok(())
    }
}
