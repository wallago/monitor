//! This machine's resources: CPU, GPU, memory, power, temperatures, disks and network.
//!
//! [`start`] reads them every few seconds, turns counters into rates, keeps the
//! last 15 minutes of samples and a day of per-minute summaries in memory, and
//! [`routes`] serves both.

use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{config::resources::ResourcesConfig, prelude::*};

/// Readers for `/proc` and `/sys`.
pub(crate) mod read;

use read::{Energy, Mount, Reader, Reading};

/// How far back the live view goes.
const LIVE_SECS: u64 = 15 * 60;
/// How far back per-minute summaries go.
const MINUTES_KEPT: usize = 24 * 60;

/// Rates and gauges over one interval. A value is `None` when the machine
/// doesn't report it, or on the first sample, before there's a rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Metrics {
    /// CPU busy, in %.
    pub(crate) cpu_pct: Option<f64>,
    /// One-minute load average.
    pub(crate) load1: Option<f64>,
    /// Mean core frequency, in MHz.
    pub(crate) cpu_freq_mhz: Option<f64>,
    /// CPU package temperature, in °C.
    pub(crate) cpu_temp_c: Option<f64>,
    /// `NVMe` temperature, in °C.
    pub(crate) nvme_temp_c: Option<f64>,
    /// GPU busy, in %.
    pub(crate) gpu_pct: Option<f64>,
    /// GPU frequency, in MHz.
    pub(crate) gpu_freq_mhz: Option<f64>,
    /// CPU package power (cores and iGPU included), in W.
    pub(crate) package_w: Option<f64>,
    /// Integrated GPU power, in W.
    pub(crate) gpu_w: Option<f64>,
    /// Memory in use, in bytes.
    pub(crate) mem_used: Option<f64>,
    /// Installed memory, in bytes.
    pub(crate) mem_total: Option<f64>,
    /// Swap in use, in bytes.
    pub(crate) swap_used: Option<f64>,
    /// Disk reads, in bytes/s.
    pub(crate) disk_read_bps: Option<f64>,
    /// Disk writes, in bytes/s.
    pub(crate) disk_write_bps: Option<f64>,
    /// Network traffic in, in bytes/s.
    pub(crate) net_rx_bps: Option<f64>,
    /// Network traffic out, in bytes/s.
    pub(crate) net_tx_bps: Option<f64>,
}

/// How many values a [`Metrics`] holds.
const FIELDS: usize = 16;

impl Metrics {
    /// Every value, in field order.
    const fn values(&self) -> [Option<f64>; FIELDS] {
        [
            self.cpu_pct,
            self.load1,
            self.cpu_freq_mhz,
            self.cpu_temp_c,
            self.nvme_temp_c,
            self.gpu_pct,
            self.gpu_freq_mhz,
            self.package_w,
            self.gpu_w,
            self.mem_used,
            self.mem_total,
            self.swap_used,
            self.disk_read_bps,
            self.disk_write_bps,
            self.net_rx_bps,
            self.net_tx_bps,
        ]
    }

    /// The metrics holding `values`, in field order.
    #[expect(clippy::similar_names, reason = "the fields' own names")]
    const fn from_values(values: [Option<f64>; FIELDS]) -> Self {
        let [
            cpu_pct,
            load1,
            cpu_freq_mhz,
            cpu_temp_c,
            nvme_temp_c,
            gpu_pct,
            gpu_freq_mhz,
            package_w,
            gpu_w,
            mem_used,
            mem_total,
            swap_used,
            disk_read_bps,
            disk_write_bps,
            net_rx_bps,
            net_tx_bps,
        ] = values;
        Self {
            cpu_pct,
            load1,
            cpu_freq_mhz,
            cpu_temp_c,
            nvme_temp_c,
            gpu_pct,
            gpu_freq_mhz,
            package_w,
            gpu_w,
            mem_used,
            mem_total,
            swap_used,
            disk_read_bps,
            disk_write_bps,
            net_rx_bps,
            net_tx_bps,
        }
    }

    /// Metrics over the `secs` between `previous` and `current`.
    fn between(previous: &Reading, current: &Reading, secs: f64) -> Self {
        let rate = |before: Option<u64>, after: Option<u64>| -> Option<f64> {
            let (before, after) = (before?, after?);
            (after >= before && secs > 0.0).then(|| to_f64(after - before) / secs)
        };
        let pair = |value: Option<(u64, u64)>, second: bool| {
            value.map(|(a, b)| if second { b } else { a })
        };
        let cpu_pct = match (previous.cpu, current.cpu) {
            (Some(before), Some(after)) if after.total > before.total => {
                let total = to_f64(after.total - before.total);
                let idle = to_f64(after.idle.saturating_sub(before.idle));
                Some((100.0 * (1.0 - idle / total)).clamp(0.0, 100.0))
            }
            _ => None,
        };
        let gpu_pct = rate(previous.gpu_idle_ms, current.gpu_idle_ms)
            .map(|idle_ms_per_sec| (100.0 - idle_ms_per_sec / 10.0).clamp(0.0, 100.0));
        let memory = current.memory;
        Self {
            cpu_pct,
            load1: current.load1,
            cpu_freq_mhz: current.cpu_freq_mhz,
            cpu_temp_c: current.cpu_temp_c,
            nvme_temp_c: current.nvme_temp_c,
            gpu_pct,
            gpu_freq_mhz: current.gpu_freq_mhz,
            package_w: watts(previous.package_energy, current.package_energy, secs),
            gpu_w: watts(previous.gpu_energy, current.gpu_energy, secs),
            mem_used: memory.map(|memory| to_f64(memory.total.saturating_sub(memory.available))),
            mem_total: memory.map(|memory| to_f64(memory.total)),
            swap_used: memory
                .map(|memory| to_f64(memory.swap_total.saturating_sub(memory.swap_free))),
            disk_read_bps: rate(
                pair(previous.disk_bytes, false),
                pair(current.disk_bytes, false),
            ),
            disk_write_bps: rate(
                pair(previous.disk_bytes, true),
                pair(current.disk_bytes, true),
            ),
            net_rx_bps: rate(
                pair(previous.net_bytes, false),
                pair(current.net_bytes, false),
            ),
            net_tx_bps: rate(
                pair(previous.net_bytes, true),
                pair(current.net_bytes, true),
            ),
        }
    }
}

/// Mean power between two readings of a RAPL counter, which wraps at its range.
fn watts(before: Option<Energy>, after: Option<Energy>, secs: f64) -> Option<f64> {
    let (before, after) = (before?, after?);
    if secs <= 0.0 {
        return None;
    }
    let used = if after.microjoules >= before.microjoules {
        after.microjoules - before.microjoules
    } else {
        after.range.checked_sub(before.microjoules)? + after.microjoules
    };
    Some(to_f64(used) / 1e6 / secs)
}

/// `value` as a float; counters stay far below 2^53.
#[expect(clippy::cast_precision_loss, reason = "counters stay far below 2^53")]
const fn to_f64(value: u64) -> f64 {
    value as f64
}

/// One sample, as the live view shows it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Sample {
    /// When it was taken, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// What it measured.
    #[serde(flatten)]
    pub(crate) metrics: Metrics,
}

/// A minute of samples: each value's mean and peak.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Bucket {
    /// Start of the minute, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// Mean of each value.
    pub(crate) avg: Metrics,
    /// Highest of each value.
    pub(crate) max: Metrics,
}

/// A minute being summed up.
#[derive(Clone, Debug, PartialEq)]
struct Accumulator {
    /// Start of the minute.
    t: u64,
    /// Sum of each value.
    sums: [f64; FIELDS],
    /// How many samples had each value.
    counts: [u32; FIELDS],
    /// Highest of each value.
    max: [Option<f64>; FIELDS],
}

impl Accumulator {
    /// An empty minute starting at `t`.
    const fn new(t: u64) -> Self {
        Self {
            t,
            sums: [0.0; FIELDS],
            counts: [0; FIELDS],
            max: [None; FIELDS],
        }
    }

    /// Counts `metrics` in.
    fn add(&mut self, metrics: &Metrics) {
        for (index, value) in metrics.values().into_iter().enumerate() {
            let Some(value) = value else { continue };
            if let (Some(sum), Some(count), Some(max)) = (
                self.sums.get_mut(index),
                self.counts.get_mut(index),
                self.max.get_mut(index),
            ) {
                *sum += value;
                *count += 1;
                *max = Some(max.map_or(value, |max: f64| max.max(value)));
            }
        }
    }

    /// The minute's summary so far.
    fn bucket(&self) -> Bucket {
        let mut avg = [None; FIELDS];
        for (index, slot) in avg.iter_mut().enumerate() {
            if let (Some(&sum), Some(&count)) = (self.sums.get(index), self.counts.get(index))
                && count > 0
            {
                *slot = Some(sum / f64::from(count));
            }
        }
        Bucket {
            t: self.t,
            avg: Metrics::from_values(avg),
            max: Metrics::from_values(self.max),
        }
    }
}

/// What the sampler has gathered, shared with the routes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Store {
    /// This machine's name.
    host: String,
    /// Seconds between samples.
    interval_secs: u64,
    /// Seconds since boot, at the last sample.
    uptime_secs: Option<f64>,
    /// Samples of the last [`LIVE_SECS`], oldest first.
    live: VecDeque<Sample>,
    /// Finished minutes, oldest first.
    minutes: VecDeque<Bucket>,
    /// The minute in progress.
    current: Option<Accumulator>,
    /// Space on each configured mount, at the last sample.
    mounts: Vec<Mount>,
}

/// The store, shared between the sampler and the routes.
pub(crate) type SharedStore = Arc<RwLock<Store>>;

impl Store {
    /// Adds a sample: to the live view, and to its minute.
    fn push(&mut self, sample: &Sample) {
        self.live.push_back(*sample);
        let oldest = sample.t.saturating_sub(LIVE_SECS);
        while self.live.front().is_some_and(|first| first.t < oldest) {
            self.live.pop_front();
        }

        let minute = sample.t - sample.t % 60;
        match &mut self.current {
            Some(current) if current.t == minute => current.add(&sample.metrics),
            current => {
                if let Some(done) = current.take() {
                    self.minutes.push_back(done.bucket());
                    while self.minutes.len() > MINUTES_KEPT {
                        self.minutes.pop_front();
                    }
                }
                let mut next = Accumulator::new(minute);
                next.add(&sample.metrics);
                *current = Some(next);
            }
        }
    }

    /// Minutes from `since` on, the one in progress last.
    fn minutes_since(&self, since: u64) -> Vec<Bucket> {
        self.minutes
            .iter()
            .copied()
            .chain(self.current.as_ref().map(Accumulator::bucket))
            .filter(|bucket| bucket.t >= since)
            .collect()
    }
}

/// Seconds since the Unix epoch.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Samples this machine every `interval_secs` into `store`, until the process stops.
///
/// # Errors
///
/// Never in practice: a reading that fails is logged and skipped.
pub(crate) async fn start(config: &ResourcesConfig, store: SharedStore) -> Result<()> {
    if !config.enable {
        // Off: let the other components run on.
        std::future::pending::<()>().await;
        return Ok(());
    }
    let reader = Reader::new("/", config.interfaces.clone());
    let interval_secs = config.interval_secs.max(1);
    {
        let mut store = store.write().await;
        store.host = reader
            .hostname()
            .unwrap_or_else(|| "this machine".to_string());
        store.interval_secs = interval_secs;
    }
    let mut ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut previous: Option<(Instant, Reading)> = None;
    loop {
        ticks.tick().await;
        let (reader, mounts) = (reader.clone(), config.mounts.clone());
        let read = tokio::task::spawn_blocking(move || (reader.read(), reader.mounts(&mounts)));
        let (reading, mounts) = match read.await {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!("Reading resources failed: {error}");
                continue;
            }
        };
        let now = Instant::now();
        let sample = previous.as_ref().map(|(at, before)| Sample {
            t: unix_now(),
            metrics: Metrics::between(before, &reading, now.duration_since(*at).as_secs_f64()),
        });
        let mut store = store.write().await;
        store.uptime_secs = reading.uptime_secs;
        store.mounts = mounts;
        if let Some(sample) = sample {
            store.push(&sample);
        }
        drop(store);
        previous = Some((now, reading));
    }
}

/// This machine right now and over the last 15 minutes, as served by `/api/resources`.
#[derive(Debug, Serialize)]
struct LiveState {
    /// Machine name.
    host: String,
    /// Seconds since boot.
    uptime_secs: Option<f64>,
    /// Seconds between samples.
    interval_secs: u64,
    /// The newest sample.
    latest: Option<Sample>,
    /// Every sample of the last 15 minutes, oldest first.
    live: Vec<Sample>,
    /// Space on each configured mount.
    mounts: Vec<Mount>,
}

/// Query of `/api/resources/history`.
#[derive(Debug, Deserialize)]
struct HistoryQuery {
    /// `1h` or `24h`.
    range: String,
}

/// Per-minute summaries over a range, as served by `/api/resources/history`.
#[derive(Debug, Serialize)]
struct History {
    /// The range asked for.
    range: String,
    /// One per minute, oldest first.
    buckets: Vec<Bucket>,
}

/// This machine now.
async fn live(State(store): State<SharedStore>) -> Json<LiveState> {
    let store = store.read().await;
    Json(LiveState {
        host: store.host.clone(),
        uptime_secs: store.uptime_secs,
        interval_secs: store.interval_secs,
        latest: store.live.back().copied(),
        live: store.live.iter().copied().collect(),
        mounts: store.mounts.clone(),
    })
}

/// This machine over a range.
async fn history(
    State(store): State<SharedStore>,
    Query(query): Query<HistoryQuery>,
) -> std::result::Result<Json<History>, (StatusCode, String)> {
    let secs = match query.range.as_str() {
        "1h" => 3600,
        "24h" => 86_400,
        other => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("unknown range `{other}`: use 1h or 24h"),
            ));
        }
    };
    let buckets = store
        .read()
        .await
        .minutes_since(unix_now().saturating_sub(secs));
    Ok(Json(History {
        range: query.range,
        buckets,
    }))
}

/// Routes serving `store`.
pub(crate) fn routes<S>(store: SharedStore) -> Router<S> {
    Router::new()
        .route("/api/resources", get(live))
        .route("/api/resources/history", get(history))
        .with_state(store)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{read::CpuTimes, read::Memory, *};

    /// A reading with every counter at `scale` times a fixed step.
    fn reading(scale: u64) -> Reading {
        Reading {
            cpu: Some(CpuTimes {
                total: 1000 * scale,
                idle: 750 * scale,
            }),
            load1: Some(0.5),
            gpu_idle_ms: Some(4000 * scale),
            package_energy: Some(Energy {
                microjoules: 50_000_000 * scale,
                range: u64::MAX,
            }),
            memory: Some(Memory {
                total: 16,
                available: 10,
                swap_total: 4,
                swap_free: 3,
            }),
            disk_bytes: Some((5000 * scale, 1000 * scale)),
            net_bytes: Some((100 * scale, 10 * scale)),
            ..Reading::default()
        }
    }

    #[test]
    fn counters_become_rates() {
        let metrics = Metrics::between(&reading(1), &reading(2), 5.0);
        assert_eq!(metrics.cpu_pct, Some(25.0));
        assert_eq!(metrics.gpu_pct, Some(20.0));
        assert_eq!(metrics.package_w, Some(10.0));
        assert_eq!(metrics.mem_used, Some(6.0));
        assert_eq!(metrics.swap_used, Some(1.0));
        assert_eq!(metrics.disk_read_bps, Some(1000.0));
        assert_eq!(metrics.net_tx_bps, Some(2.0));
        assert_eq!(metrics.load1, Some(0.5));
        assert_eq!(metrics.gpu_w, None);
    }

    #[test]
    fn a_counter_going_back_gives_no_rate() {
        let metrics = Metrics::between(&reading(2), &reading(1), 5.0);
        assert_eq!(metrics.cpu_pct, None);
        assert_eq!(metrics.net_rx_bps, None);
    }

    #[test]
    fn energy_wraps_at_its_range() {
        let before = Energy {
            microjoules: 900,
            range: 1000,
        };
        let after = Energy {
            microjoules: 100,
            range: 1000,
        };
        assert_eq!(watts(Some(before), Some(after), 1.0), Some(0.0002));
    }

    #[test]
    fn values_round_trip() {
        let metrics = Metrics::between(&reading(1), &reading(2), 5.0);
        assert_eq!(Metrics::from_values(metrics.values()), metrics);
    }

    /// A sample at `t` with only CPU use set.
    fn cpu_sample(t: u64, cpu: f64) -> Sample {
        Sample {
            t,
            metrics: Metrics {
                cpu_pct: Some(cpu),
                ..Metrics::default()
            },
        }
    }

    #[test]
    fn minutes_hold_mean_and_peak() {
        let mut store = Store::default();
        store.push(&cpu_sample(120, 10.0));
        store.push(&cpu_sample(150, 30.0));
        store.push(&cpu_sample(185, 50.0));
        let minutes = store.minutes_since(0);
        assert_eq!(minutes.len(), 2);
        assert_eq!(
            minutes
                .first()
                .map(|bucket| (bucket.t, bucket.avg.cpu_pct, bucket.max.cpu_pct)),
            Some((120, Some(20.0), Some(30.0)))
        );
        assert_eq!(
            minutes.last().map(|bucket| (bucket.t, bucket.avg.cpu_pct)),
            Some((180, Some(50.0)))
        );
        assert_eq!(store.minutes_since(150).len(), 1);
        assert_eq!(minutes.first().and_then(|bucket| bucket.avg.gpu_pct), None);
    }

    #[test]
    fn live_keeps_fifteen_minutes() {
        let mut store = Store::default();
        for t in (0..=2000).step_by(5) {
            store.push(&cpu_sample(t, 1.0));
        }
        assert_eq!(
            store.live.front().map(|sample| sample.t),
            Some(2000 - LIVE_SECS)
        );
    }

    /// The status and body of `uri` from routes over an empty store.
    async fn get_body(uri: &str) -> Option<(StatusCode, String)> {
        use tower::ServiceExt;

        let request = axum::http::Request::get(uri)
            .body(axum::body::Body::empty())
            .ok()?;
        let response = routes::<()>(SharedStore::default())
            .oneshot(request)
            .await
            .ok()?;
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .ok()?;
        Some((status, String::from_utf8_lossy(&body).into_owned()))
    }

    #[tokio::test]
    async fn serves_the_live_state() {
        let response = get_body("/api/resources").await;
        assert_eq!(
            response.as_ref().map(|(status, _)| *status),
            Some(StatusCode::OK)
        );
        assert!(
            response.is_some_and(|(_, body)| body.contains(r#""latest":null"#)),
            "no empty latest sample"
        );
    }

    #[tokio::test]
    async fn serves_history_for_known_ranges_only() {
        let response = get_body("/api/resources/history?range=24h").await;
        assert_eq!(
            response.as_ref().map(|(status, _)| *status),
            Some(StatusCode::OK)
        );
        assert!(
            response.is_some_and(|(_, body)| body.contains(r#""buckets":[]"#)),
            "no empty buckets"
        );
        let response = get_body("/api/resources/history?range=2y").await;
        assert_eq!(
            response.map(|(status, _)| status),
            Some(StatusCode::BAD_REQUEST)
        );
    }
}
