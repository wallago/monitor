//! Checks services, such as `atticd`, on this machine and takes in other
//! hosts' checks from their agents; keeps each service's past checks.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{
    config::{resources::ResourcesConfig, services::ServicesConfig},
    history,
    prelude::*,
    resources::{self, unix_now},
};

/// Checks one service.
mod check;
/// What an agent sends, and the route taking it in.
pub(crate) mod push;

pub(crate) use check::{Checker, Reading};

/// Supabase table of the checks.
const TABLE: &str = "service_checks";
/// Checks a page shows in each service's bar.
const RECENT: usize = 60;
/// Most checks kept for a later save while Supabase is out of reach.
const UNSAVED_KEPT: usize = 20_000;
/// Seconds between two prunings of the saved checks.
const PRUNE_SECS: u64 = 3600;

/// One past check of one service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sample {
    /// When it was taken, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// Whether the service was up.
    pub(crate) up: bool,
    /// How long its HTTP probe took, in milliseconds.
    pub(crate) ms: Option<u32>,
}

/// One service of one host.
#[derive(Debug, Default)]
struct Service {
    /// Its newest check, with the details; none before the first one since
    /// the server started.
    current: Option<Reading>,
    /// Its past checks, oldest first.
    samples: VecDeque<Sample>,
}

/// One host's services.
#[derive(Debug, Default)]
struct Host {
    /// Seconds between its checks.
    interval_secs: u64,
    /// When it last checked, in seconds since the Unix epoch.
    last_seen: Option<u64>,
    /// Each service, by name.
    services: BTreeMap<String, Service>,
}

impl Host {
    /// Whether it checked recently enough that its states still hold:
    /// within three of its checks, and half a minute to spare.
    fn fresh(&self, now: u64) -> bool {
        self.last_seen
            .is_some_and(|seen| now.saturating_sub(seen) <= 3 * self.interval_secs.max(1) + 30)
    }
}

/// A row of the Supabase table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Row {
    /// Machine name.
    host: String,
    /// Service name.
    service: String,
    /// When it was checked.
    t: u64,
    /// Whether it was up.
    up: bool,
    /// How long its HTTP probe took, in milliseconds.
    latency_ms: Option<u32>,
}

/// Every host's services: this machine's, then each agent's.
#[derive(Debug, Default)]
pub(crate) struct Services {
    /// This machine's name.
    own: String,
    /// How far back checks are kept, in seconds.
    keep_secs: u64,
    /// SHA-256 of each agent's token, in lowercase hex, by host.
    tokens: BTreeMap<String, String>,
    /// Each host, by name.
    hosts: BTreeMap<String, Host>,
    /// Where checks are saved, if anywhere.
    db: Option<history::Store>,
    /// Checks not saved yet.
    unsaved: Vec<Row>,
    /// When saved checks were last pruned.
    pruned: u64,
}

impl Services {
    /// Takes in `host`'s `readings`, taken every `interval_secs`: each
    /// becomes its service's newest state and a past check, unless one as
    /// new is already there. Drops checks past `keep_secs`.
    fn record(&mut self, host: &str, interval_secs: u64, readings: Vec<Reading>, now: u64) {
        let keep = self.keep_secs;
        let entry = self.hosts.entry(host.to_string()).or_default();
        entry.interval_secs = interval_secs.max(1);
        for reading in readings {
            entry.last_seen = entry.last_seen.max(Some(reading.t));
            let service = entry.services.entry(reading.name.clone()).or_default();
            if service
                .samples
                .back()
                .is_some_and(|last| last.t >= reading.t)
            {
                continue;
            }
            let sample = Sample {
                t: reading.t,
                up: reading.up,
                ms: reading.latency_ms,
            };
            service.samples.push_back(sample);
            if self.db.is_some() {
                self.unsaved.push(Row {
                    host: host.to_string(),
                    service: reading.name.clone(),
                    t: sample.t,
                    up: sample.up,
                    latency_ms: sample.ms,
                });
            }
            service.current = Some(reading);
        }
        let since = now.saturating_sub(keep);
        for host in self.hosts.values_mut() {
            for service in host.services.values_mut() {
                while service.samples.front().is_some_and(|s| s.t <= since) {
                    service.samples.pop_front();
                }
            }
            host.services
                .retain(|_, service| service.current.is_some() || !service.samples.is_empty());
        }
        let excess = self.unsaved.len().saturating_sub(UNSAVED_KEPT);
        self.unsaved.drain(..excess);
    }
}

/// One service's state now, as the alerts see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    /// Machine name.
    pub(crate) host: String,
    /// Service name.
    pub(crate) service: String,
    /// Whether its newest check passed.
    pub(crate) up: bool,
    /// Why it is down: the probe's error, else the unit's state.
    pub(crate) detail: Option<String>,
}

impl Services {
    /// Every service's newest state, for hosts that checked lately: a host
    /// gone quiet leaves its services out, since its states no longer hold.
    pub(crate) fn statuses(&self, now: u64) -> Vec<Status> {
        self.hosts
            .iter()
            .filter(|(_, host)| host.fresh(now))
            .flat_map(|(host, entry)| {
                entry.services.iter().filter_map(move |(name, service)| {
                    let reading = service.current.as_ref()?;
                    Some(Status {
                        host: host.clone(),
                        service: name.clone(),
                        up: reading.up,
                        detail: reading.error.clone().or_else(|| reading.unit_state.clone()),
                    })
                })
            })
            .collect()
    }
}

/// The services, shared between the checks, the agents' pushes and the routes.
pub(crate) type SharedServices = Arc<RwLock<Services>>;

/// Loads the checks saved after `since` from `db`.
async fn load(db: &history::Store, since: u64) -> Result<Vec<Row>> {
    db.select(
        TABLE,
        &[
            ("select", "host,service,t,up,latency_ms".to_string()),
            ("t", format!("gt.{since}")),
            ("order", "t.asc".to_string()),
        ],
    )
    .await
}

/// Saves the checks not saved yet, keeping them for the next try if that
/// fails, and drops saved ones past their age once an hour.
async fn save(shared: &SharedServices) {
    let (db, rows, prune) = {
        let mut services = shared.write().await;
        let Some(db) = services.db.clone() else {
            return;
        };
        let now = unix_now();
        let prune = (now.saturating_sub(services.pruned) >= PRUNE_SECS).then(|| {
            services.pruned = now;
            now.saturating_sub(services.keep_secs)
        });
        (db, std::mem::take(&mut services.unsaved), prune)
    };
    if let Err(error) = db.upsert(TABLE, &rows, "host,service,t").await {
        tracing::warn!("Could not save {} service checks: {error}", rows.len());
        let mut services = shared.write().await;
        let newer = std::mem::replace(&mut services.unsaved, rows);
        services.unsaved.extend(newer);
        let excess = services.unsaved.len().saturating_sub(UNSAVED_KEPT);
        services.unsaved.drain(..excess);
    }
    if let Some(before) = prune
        && let Err(error) = db.delete(TABLE, &[("t", format!("lte.{before}"))]).await
    {
        tracing::warn!("Could not drop old service checks: {error}");
    }
}

/// Checks this machine's services every `interval_secs` into `shared`, and
/// takes in the agents `resources` lists, until the process stops. With a
/// Supabase `db`, loads the saved checks first and saves each new one.
///
/// # Errors
///
/// Returns an error if the HTTP client can't be built; a check or a save
/// that fails is logged and retried.
pub(crate) async fn start(
    config: &ServicesConfig,
    resources: &ResourcesConfig,
    db: Option<history::Store>,
    shared: SharedServices,
) -> Result<()> {
    let checker = Checker::new(config)?;
    let own = resources::Sampler::new(resources).host();
    let interval_secs = config.interval_secs.max(1);
    let now = unix_now();
    {
        let mut services = shared.write().await;
        services.own.clone_from(&own);
        services.keep_secs = config.keep_secs;
        services.db.clone_from(&db);
        services.pruned = now;
        services.tokens = resources
            .agents
            .iter()
            .map(|(host, hash)| (host.clone(), hash.trim().to_ascii_lowercase()))
            .collect();
    }
    if let Some(db) = &db {
        match load(db, now.saturating_sub(config.keep_secs)).await {
            Ok(rows) => {
                let mut services = shared.write().await;
                for row in rows {
                    let host = services.hosts.entry(row.host).or_default();
                    host.services
                        .entry(row.service)
                        .or_default()
                        .samples
                        .push_back(Sample {
                            t: row.t,
                            up: row.up,
                            ms: row.latency_ms,
                        });
                }
            }
            Err(error) => tracing::warn!("Could not load the service checks: {error}"),
        }
    }
    if checker.is_empty() {
        // Nothing to check here; agents' pushes still come in.
        std::future::pending::<()>().await;
        return Ok(());
    }
    let mut ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let now = unix_now();
        let readings = checker.check_all(now).await;
        shared
            .write()
            .await
            .record(&own, interval_secs, readings, now);
        save(&shared).await;
    }
}

/// What a service's newest check saw, as served by `/api/services`.
#[derive(Debug, Serialize)]
struct Seen {
    /// When it was checked, in seconds since the Unix epoch.
    t: u64,
    /// Its systemd unit, if it is checked.
    unit: Option<String>,
    /// The unit's state, such as `active (running)`.
    unit_state: Option<String>,
    /// The URL probed, if any.
    url: Option<String>,
    /// The probe's HTTP status.
    http_status: Option<u16>,
    /// How long the probe took to answer, in milliseconds.
    latency_ms: Option<u32>,
    /// Why it is down.
    error: Option<String>,
}

impl From<&Reading> for Seen {
    fn from(reading: &Reading) -> Self {
        Self {
            t: reading.t,
            unit: reading.unit.clone(),
            unit_state: reading.unit_state.clone(),
            url: reading.url.clone(),
            http_status: reading.http_status,
            latency_ms: reading.latency_ms,
            error: reading.error.clone(),
        }
    }
}

/// A service now, as served by `/api/services`.
#[derive(Debug, Serialize)]
struct ServiceState {
    /// Its name.
    name: String,
    /// What its newest check saw, if any since the server started.
    #[serde(flatten)]
    current: Option<Seen>,
    /// What the page shows: `up`, `down`, `stale` when its host hasn't
    /// checked lately, or `unknown` before its first check since the server
    /// started.
    status: &'static str,
    /// Its newest checks, oldest first, for the page's bar.
    recent: Vec<Sample>,
    /// Share of the kept checks it was up, from 0 to 1.
    uptime: Option<f64>,
}

/// One host's services, as served by `/api/services`.
#[derive(Debug, Serialize)]
struct HostState {
    /// Machine name.
    host: String,
    /// Whether it is the machine the server runs on.
    own: bool,
    /// Whether it checked recently enough that its states still hold.
    fresh: bool,
    /// When it last checked, in seconds since the Unix epoch.
    last_seen: Option<u64>,
    /// Seconds between its checks.
    interval_secs: u64,
    /// Its services, by name.
    services: Vec<ServiceState>,
}

/// Every host's services: this machine's first, then the agents' by name.
async fn list(State(shared): State<SharedServices>) -> Json<Vec<HostState>> {
    let now = unix_now();
    let services = shared.read().await;
    let mut hosts: Vec<HostState> = services
        .hosts
        .iter()
        .map(|(name, host)| {
            let fresh = host.fresh(now);
            HostState {
                host: name.clone(),
                own: *name == services.own,
                fresh,
                last_seen: host.last_seen,
                interval_secs: host.interval_secs,
                services: host
                    .services
                    .iter()
                    .map(|(name, service)| {
                        let total = service.samples.len();
                        let up_count = service.samples.iter().filter(|s| s.up).count();
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "a day of checks is far below 2^52"
                        )]
                        let uptime = (total > 0).then_some(up_count as f64 / total as f64);
                        ServiceState {
                            name: name.clone(),
                            status: match &service.current {
                                None => "unknown",
                                Some(_) if !fresh => "stale",
                                Some(reading) if reading.up => "up",
                                Some(_) => "down",
                            },
                            current: service.current.as_ref().map(Seen::from),
                            recent: service
                                .samples
                                .iter()
                                .skip(total.saturating_sub(RECENT))
                                .copied()
                                .collect(),
                            uptime,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    drop(services);
    hosts.sort_by_key(|host| !host.own);
    Json(hosts)
}

/// Query of `/api/services/history`.
#[derive(Debug, Deserialize)]
struct HistoryQuery {
    /// The machine; none means the server's own.
    host: Option<String>,
    /// The service.
    service: String,
}

/// Every kept check of one service, oldest first.
async fn service_history(
    State(shared): State<SharedServices>,
    Query(query): Query<HistoryQuery>,
) -> std::result::Result<Json<Vec<Sample>>, (StatusCode, String)> {
    let services = shared.read().await;
    let host = query.host.as_deref().unwrap_or(&services.own);
    services
        .hosts
        .get(host)
        .and_then(|h| h.services.get(&query.service))
        .map(|service| Json(service.samples.iter().copied().collect()))
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                format!("unknown service `{}` on `{host}`", query.service),
            )
        })
}

/// Routes serving `shared`, and taking in the agents' checks.
pub(crate) fn routes<S>(shared: SharedServices) -> Router<S> {
    Router::new()
        .route("/api/services", get(list))
        .route("/api/services/history", get(service_history))
        .route("/api/services/push", post(push::receive))
        .with_state(shared)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use tower::ServiceExt;

    use super::*;

    /// A check of `name` at `t`.
    pub(super) fn reading(name: &str, t: u64, up: bool) -> Reading {
        Reading {
            name: name.to_string(),
            t,
            up,
            unit: Some(format!("{name}.service")),
            unit_state: Some(
                if up {
                    "active (running)"
                } else {
                    "failed (failed)"
                }
                .to_string(),
            ),
            ..Reading::default()
        }
    }

    /// Services kept for a day, with coral as this machine.
    fn services() -> Services {
        Services {
            own: "coral".to_string(),
            keep_secs: 86_400,
            ..Services::default()
        }
    }

    #[test]
    fn statuses_leave_out_hosts_gone_quiet() {
        let mut services = services();
        services.record("coral", 30, vec![reading("attic", 1000, false)], 1000);
        services.record("squid", 30, vec![reading("todo", 100, true)], 1000);
        assert_eq!(
            services.statuses(1000),
            vec![Status {
                host: "coral".to_string(),
                service: "attic".to_string(),
                up: false,
                detail: Some("failed (failed)".to_string()),
            }]
        );
    }

    #[test]
    fn records_each_check_once_and_keeps_the_newest_state() {
        let mut services = services();
        services.record("coral", 30, vec![reading("atticd", 100, true)], 100);
        services.record(
            "coral",
            30,
            vec![reading("atticd", 130, false), reading("atticd", 100, true)],
            130,
        );
        let attic = services
            .hosts
            .get("coral")
            .and_then(|h| h.services.get("atticd"));
        assert_eq!(attic.map(|s| s.samples.len()), Some(2));
        assert_eq!(
            attic.and_then(|s| s.current.as_ref()).map(|r| r.up),
            Some(false)
        );
    }

    #[test]
    fn drops_checks_past_their_age() {
        let mut services = services();
        services.keep_secs = 50;
        services.record("coral", 30, vec![reading("atticd", 100, true)], 100);
        services.record("coral", 30, vec![reading("atticd", 140, true)], 140);
        services.record("coral", 30, vec![], 160);
        let attic = services
            .hosts
            .get("coral")
            .and_then(|h| h.services.get("atticd"));
        assert_eq!(attic.map(|s| s.samples.len()), Some(1));
    }

    #[test]
    fn queues_checks_for_supabase_only_with_a_project() {
        let mut services = services();
        services.record("coral", 30, vec![reading("atticd", 100, true)], 100);
        assert_eq!(services.unsaved, Vec::new());
    }

    /// The JSON the routes answer `uri` with.
    async fn get_json(shared: &SharedServices, uri: &str) -> Option<serde_json::Value> {
        let request = axum::http::Request::get(uri)
            .body(axum::body::Body::empty())
            .ok()?;
        let response = routes::<()>(shared.clone()).oneshot(request).await.ok()?;
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .ok()?;
        serde_json::from_slice(&body).ok()
    }

    #[tokio::test]
    async fn lists_this_machine_first_with_each_services_state() {
        let now = unix_now();
        let mut services = services();
        services.record("anemone", 30, vec![reading("docker", now, true)], now);
        services.record(
            "coral",
            30,
            vec![
                reading("atticd", now - 30, true),
                reading("atticd", now, false),
            ],
            now,
        );
        // An agent gone quiet: its last state no longer holds.
        services.record("krill", 30, vec![reading("todo", now - 3600, true)], now);
        let shared = Arc::new(RwLock::new(services));
        let list = get_json(&shared, "/api/services").await;
        let hosts: Vec<&str> = list
            .as_ref()
            .and_then(|l| l.as_array())
            .map_or_else(Vec::new, |a| {
                a.iter().filter_map(|h| h["host"].as_str()).collect()
            });
        assert_eq!(hosts, vec!["coral", "anemone", "krill"]);
        let list = list.unwrap_or_default();
        let attic = &list[0]["services"][0];
        assert_eq!(attic["name"], "atticd");
        assert_eq!(
            attic
                .as_object()
                .map(|fields| fields.keys().filter(|k| *k == "name").count()),
            Some(1)
        );
        assert_eq!(attic["status"], "down");
        assert_eq!(attic["unit_state"], "failed (failed)");
        assert_eq!(attic["uptime"], 0.5);
        assert_eq!(attic["recent"].as_array().map(Vec::len), Some(2));
        assert_eq!(list[2]["fresh"], false);
        assert_eq!(list[2]["services"][0]["status"], "stale");
    }

    #[tokio::test]
    #[ignore = "needs the local stack: `just server::test-live` runs it"]
    async fn saves_and_loads_the_checks() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-services-live",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("key");
        std::fs::write(&path, history::local_secret_key()?)?;
        let db = history::Store::new(&crate::config::supabase::SupabaseConfig {
            url: "http://127.0.0.1:54321".to_string(),
            key_file: Some(path),
            table: "monitor_samples".to_string(),
        })?;
        // Far in the past, so the seed's rows and the pruning leave each other be.
        let host = format!("live-test-{}", std::process::id());
        let mut services = services();
        services.db = Some(db.clone());
        services.keep_secs = u64::MAX;
        services.pruned = unix_now();
        services.record(&host, 30, vec![reading("attic", 1000, true)], 1000);
        let shared = Arc::new(RwLock::new(services));
        save(&shared).await;
        // Saving it again is a no-op, not a conflict.
        shared.write().await.unsaved = vec![Row {
            host: host.clone(),
            service: "attic".to_string(),
            t: 1000,
            up: true,
            latency_ms: None,
        }];
        save(&shared).await;
        assert_eq!(shared.read().await.unsaved, Vec::new(), "a save failed");
        let rows = load(&db, 999).await?;
        assert!(rows.iter().any(|row| row.host == host && row.t == 1000));
        db.delete(TABLE, &[("host", format!("eq.{host}"))]).await?;
        Ok(())
    }

    #[tokio::test]
    async fn serves_one_services_history() {
        let mut services = services();
        let now = unix_now();
        services.record("coral", 30, vec![reading("atticd", now, true)], now);
        let shared = Arc::new(RwLock::new(services));
        let history = get_json(&shared, "/api/services/history?service=atticd").await;
        assert_eq!(history.and_then(|h| h.as_array().map(Vec::len)), Some(1));
        let missing = get_json(&shared, "/api/services/history?service=nope").await;
        assert_eq!(
            missing, None,
            "an unknown service is a 404 with a text body"
        );
    }
}
