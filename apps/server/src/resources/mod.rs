//! Machines' resources: CPU, GPU, memory, power, temperatures, disks and network.
//!
//! [`start`] reads this machine every few seconds and turns counters into
//! rates; agents on other hosts send theirs to [`push::receive`]. For each
//! host it keeps the last 15 minutes of samples, a day of per-minute
//! summaries and a year of per-hour ones in memory, saves the summaries to
//! Supabase when the history has a project, and [`routes`] serves them.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::{config::resources::ResourcesConfig, history, prelude::*};

/// What agents send, and how the server takes it in.
pub(crate) mod push;
/// Readers for `/proc` and `/sys`.
pub(crate) mod read;

use read::{Energy, Mount, Reader, Reading};

/// How far back the live view goes.
const LIVE_SECS: u64 = 15 * 60;
/// How far back per-minute summaries go, in seconds.
const MINUTES_SECS: u64 = 24 * 3600;
/// How far back per-hour summaries go, in seconds.
const HOURS_SECS: u64 = 365 * 24 * 3600;
/// Supabase table of the per-minute summaries; see `supabase/migrations/`.
const MINUTES_TABLE: &str = "resource_minutes";
/// Supabase table of the per-hour summaries; see `supabase/migrations/`.
const HOURS_TABLE: &str = "resource_hours";
/// Summaries kept for the next try when Supabase can't be reached.
const UNSAVED_KEPT: usize = 24 * 60;

/// Rates and gauges over one interval. A value is `None` when the machine
/// doesn't report it, or on the first sample, before there's a rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sample {
    /// When it was taken, in seconds since the Unix epoch.
    pub(crate) t: u64,
    /// What it measured.
    #[serde(flatten)]
    pub(crate) metrics: Metrics,
}

/// A minute or an hour of samples: each value's mean and peak.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Bucket {
    /// Start of the minute or hour, in seconds since the Unix epoch.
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

/// The hour starting at `t`, summed up from its `minutes`: each value's mean
/// of means, and its highest peak.
fn summarize(t: u64, minutes: &[Bucket]) -> Bucket {
    let mut sums = [0.0; FIELDS];
    let mut counts = [0_u32; FIELDS];
    let mut max = [None; FIELDS];
    for minute in minutes {
        let values = minute.avg.values().into_iter().zip(minute.max.values());
        for (index, (avg, peak)) in values.enumerate() {
            if let (Some(avg), Some(sum), Some(count)) =
                (avg, sums.get_mut(index), counts.get_mut(index))
            {
                *sum += avg;
                *count += 1;
            }
            if let (Some(peak), Some(slot)) = (peak, max.get_mut(index)) {
                *slot = Some(slot.map_or(peak, |slot: f64| slot.max(peak)));
            }
        }
    }
    let mut avg = [None; FIELDS];
    for (index, slot) in avg.iter_mut().enumerate() {
        if let (Some(&sum), Some(&count)) = (sums.get(index), counts.get(index))
            && count > 0
        {
            *slot = Some(sum / f64::from(count));
        }
    }
    Bucket {
        t,
        avg: Metrics::from_values(avg),
        max: Metrics::from_values(max),
    }
}

/// Start of the hour `t` falls in.
const fn hour_of(t: u64) -> u64 {
    t - t % 3600
}

/// What one host has reported: this machine's sampler, or an agent's pushes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Store {
    /// The machine's name.
    host: String,
    /// Seconds between samples.
    interval_secs: u64,
    /// Seconds between an agent's pushes; `None` for this machine.
    push_secs: Option<u64>,
    /// When the machine last reported, in seconds since the Unix epoch, by
    /// this server's clock.
    last_seen: Option<u64>,
    /// Time of the newest sample taken in, so a sample sent twice counts once.
    last_t: u64,
    /// Seconds since boot, at the last sample.
    uptime_secs: Option<f64>,
    /// Samples of the last [`LIVE_SECS`], oldest first.
    live: VecDeque<Sample>,
    /// Finished minutes, oldest first.
    minutes: VecDeque<Bucket>,
    /// The minute in progress.
    current: Option<Accumulator>,
    /// Finished hours, oldest first.
    hours: VecDeque<Bucket>,
    /// Minutes not yet saved to Supabase.
    unsaved_minutes: Vec<Bucket>,
    /// Hours not yet saved to Supabase.
    unsaved_hours: Vec<Bucket>,
    /// Space on each configured mount, at the last sample.
    mounts: Vec<Mount>,
}

impl Store {
    /// An empty store for `host`.
    fn named(host: &str) -> Self {
        Self {
            host: host.to_string(),
            ..Self::default()
        }
    }

    /// Adds a sample: to the live view, and to its minute. One no newer
    /// than the last is dropped.
    fn push(&mut self, sample: &Sample) {
        if sample.t <= self.last_t {
            return;
        }
        self.last_t = sample.t;
        self.live.push_back(*sample);
        let oldest = sample.t.saturating_sub(LIVE_SECS);
        while self.live.front().is_some_and(|first| first.t < oldest) {
            self.live.pop_front();
        }

        let minute = sample.t - sample.t % 60;
        match &mut self.current {
            Some(current) if current.t == minute => current.add(&sample.metrics),
            current => {
                let done = current.take().map(|done| done.bucket());
                let mut next = Accumulator::new(minute);
                next.add(&sample.metrics);
                *current = Some(next);
                if let Some(done) = done {
                    self.finish_minute(&done, minute);
                }
            }
        }
    }

    /// Files a finished minute, and its hour once `next` starts another.
    fn finish_minute(&mut self, done: &Bucket, next: u64) {
        let done = *done;
        self.minutes.push_back(done);
        self.unsaved_minutes.push(done);
        let oldest = done.t.saturating_sub(MINUTES_SECS);
        while self.minutes.front().is_some_and(|first| first.t < oldest) {
            self.minutes.pop_front();
        }
        let hour = hour_of(done.t);
        if hour_of(next) != hour {
            let minutes: Vec<Bucket> = self
                .minutes
                .iter()
                .filter(|minute| hour_of(minute.t) == hour)
                .copied()
                .collect();
            let summary = summarize(hour, &minutes);
            self.hours.retain(|kept| kept.t != hour);
            self.hours.push_back(summary);
            self.unsaved_hours.push(summary);
            let oldest = hour.saturating_sub(HOURS_SECS);
            while self.hours.front().is_some_and(|first| first.t < oldest) {
                self.hours.pop_front();
            }
        }
    }

    /// Hours from `since` on, the one in progress last.
    fn hours_since(&self, since: u64) -> Vec<Bucket> {
        let current = self.current.as_ref().map(Accumulator::bucket);
        let in_progress = current.map(|minute| {
            let hour = hour_of(minute.t);
            let minutes: Vec<Bucket> = self
                .minutes
                .iter()
                .copied()
                .chain(current)
                .filter(|kept| hour_of(kept.t) == hour)
                .collect();
            summarize(hour, &minutes)
        });
        self.hours
            .iter()
            .copied()
            .filter(|hour| in_progress.is_none_or(|current| hour.t != current.t))
            .chain(in_progress)
            .filter(|hour| hour.t >= since)
            .collect()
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

    /// Whether the machine reported recently enough to count as up at `now`:
    /// within three of its pushes, and half a minute to spare.
    fn online(&self, now: u64) -> bool {
        let push_secs = self.push_secs.unwrap_or(self.interval_secs).max(1);
        self.last_seen
            .is_some_and(|seen| now.saturating_sub(seen) <= 3 * push_secs + 30)
    }
}

/// Every host's store: this machine's, then each agent's.
#[derive(Debug, Default)]
pub(crate) struct Hosts {
    /// This machine's name.
    own: String,
    /// Each host's store, by name; this machine's included.
    stores: BTreeMap<String, Store>,
    /// SHA-256 of each agent's token, in lowercase hex, by host.
    tokens: BTreeMap<String, String>,
    /// Where summaries are saved, if anywhere.
    db: Option<history::Store>,
}

impl Hosts {
    /// The host's store, or this machine's when `host` is `None`.
    fn get(&self, host: Option<&str>) -> Option<&Store> {
        self.stores.get(host.unwrap_or(&self.own))
    }
}

/// Whether an agent is still reporting, as the alerts see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgentStatus {
    /// Machine name.
    pub(crate) host: String,
    /// Whether it reported within three of its pushes.
    pub(crate) online: bool,
    /// When it last reported, in seconds since the Unix epoch.
    pub(crate) last_seen: u64,
}

impl Hosts {
    /// Every agent heard from at least once; one never heard from since the
    /// server started, with no saved history, is left out.
    pub(crate) fn agents(&self, now: u64) -> Vec<AgentStatus> {
        self.stores
            .values()
            .filter(|store| store.host != self.own)
            .filter_map(|store| {
                Some(AgentStatus {
                    host: store.host.clone(),
                    online: store.online(now),
                    last_seen: store.last_seen?,
                })
            })
            .collect()
    }
}

/// The stores, shared between the sampler, the agents' pushes and the routes.
pub(crate) type SharedStore = Arc<RwLock<Hosts>>;

/// Seconds since the Unix epoch.
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// A summary as saved to Supabase.
#[derive(Debug, Serialize, Deserialize)]
struct Row {
    /// Machine name.
    host: String,
    /// The summary.
    #[serde(flatten)]
    bucket: Bucket,
}

/// Loads `host`'s saved minutes and hours from `db` into its store.
async fn load(db: &history::Store, host: &str, shared: &SharedStore) -> Result<()> {
    let now = unix_now();
    let query = |since: u64| {
        vec![
            ("select", "host,t,avg,max".to_string()),
            ("host", format!("eq.{host}")),
            ("t", format!("gte.{since}")),
            ("order", "t.asc".to_string()),
        ]
    };
    let minutes: Vec<Row> = db
        .select(MINUTES_TABLE, &query(now.saturating_sub(MINUTES_SECS)))
        .await?;
    let hours: Vec<Row> = db
        .select(HOURS_TABLE, &query(now.saturating_sub(HOURS_SECS)))
        .await?;
    let mut hosts = shared.write().await;
    let store = hosts
        .stores
        .entry(host.to_string())
        .or_insert_with(|| Store::named(host));
    store.minutes = minutes.into_iter().map(|row| row.bucket).collect();
    store.hours = hours.into_iter().map(|row| row.bucket).collect();
    if let Some(last) = store.minutes.back() {
        // A sample of a saved minute, sent again, is not counted twice; and
        // the host was last heard from then.
        store.last_t = store.last_t.max(last.t + 59);
        store.last_seen = store.last_seen.max(Some(last.t + 60));
    }
    Ok(())
}

/// Saves the summaries `host` hasn't saved yet, keeping those it couldn't
/// for the next try, and drops saved ones past their age.
async fn save(host: &str, shared: &SharedStore) {
    let (db, minutes, hours) = {
        let mut hosts = shared.write().await;
        let Some(db) = hosts.db.clone() else { return };
        let Some(store) = hosts.stores.get_mut(host) else {
            return;
        };
        (
            db,
            std::mem::take(&mut store.unsaved_minutes),
            std::mem::take(&mut store.unsaved_hours),
        )
    };
    if minutes.is_empty() && hours.is_empty() {
        return;
    }
    let rows = |buckets: &[Bucket]| -> Vec<Row> {
        buckets
            .iter()
            .map(|bucket| Row {
                host: host.to_string(),
                bucket: *bucket,
            })
            .collect()
    };
    let mut failed = (Vec::new(), Vec::new());
    if let Err(error) = db.upsert(MINUTES_TABLE, &rows(&minutes), "host,t").await {
        tracing::warn!(
            "Could not save {} resource minutes of {host}: {error}",
            minutes.len()
        );
        failed.0 = minutes;
    }
    if !hours.is_empty() {
        match db.upsert(HOURS_TABLE, &rows(&hours), "host,t").await {
            Ok(()) => {
                // Once an hour: drop what has aged out.
                let now = unix_now();
                for (table, keep) in [(MINUTES_TABLE, MINUTES_SECS), (HOURS_TABLE, HOURS_SECS)] {
                    let before = now.saturating_sub(keep);
                    let query = [
                        ("host", format!("eq.{host}")),
                        ("t", format!("lt.{before}")),
                    ];
                    if let Err(error) = db.delete(table, &query).await {
                        tracing::warn!("Could not drop old rows of {table}: {error}");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(
                    "Could not save {} resource hours of {host}: {error}",
                    hours.len()
                );
                failed.1 = hours;
            }
        }
    }
    if !failed.0.is_empty() || !failed.1.is_empty() {
        let mut hosts = shared.write().await;
        let Some(store) = hosts.stores.get_mut(host) else {
            return;
        };
        for (kept, unsaved) in [
            (failed.0, &mut store.unsaved_minutes),
            (failed.1, &mut store.unsaved_hours),
        ] {
            let newer = std::mem::replace(unsaved, kept);
            unsaved.extend(newer);
            let excess = unsaved.len().saturating_sub(UNSAVED_KEPT);
            unsaved.drain(..excess);
        }
    }
}

/// What one reading of the machine gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Snapshot {
    /// Rates since the reading before; `None` on the first one.
    pub(crate) sample: Option<Sample>,
    /// Seconds since boot.
    pub(crate) uptime_secs: Option<f64>,
    /// Space on each configured mount.
    pub(crate) mounts: Vec<Mount>,
}

/// Reads this machine on demand, keeping the last reading to turn counters into rates.
#[derive(Debug)]
pub(crate) struct Sampler {
    /// Reads `/proc` and `/sys`.
    reader: Reader,
    /// Mount points whose space is read.
    mounts: Vec<String>,
    /// The last reading, and when it was taken.
    previous: Option<(Instant, Reading)>,
}

impl Sampler {
    /// A sampler of this machine as `config` describes.
    pub(crate) fn new(config: &ResourcesConfig) -> Self {
        Self {
            reader: Reader::new("/", config.interfaces.clone()),
            mounts: config.mounts.clone(),
            previous: None,
        }
    }

    /// This machine's name.
    pub(crate) fn host(&self) -> String {
        self.reader
            .hostname()
            .unwrap_or_else(|| "this machine".to_string())
    }

    /// Reads the machine once; `None` if the reading task failed.
    pub(crate) async fn read(&mut self) -> Option<Snapshot> {
        let (reader, mounts) = (self.reader.clone(), self.mounts.clone());
        let read = tokio::task::spawn_blocking(move || (reader.read(), reader.mounts(&mounts)));
        let (reading, mounts) = match read.await {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!("Reading resources failed: {error}");
                return None;
            }
        };
        let now = Instant::now();
        let sample = self.previous.as_ref().map(|(at, before)| Sample {
            t: unix_now(),
            metrics: Metrics::between(before, &reading, now.duration_since(*at).as_secs_f64()),
        });
        let uptime_secs = reading.uptime_secs;
        self.previous = Some((now, reading));
        Some(Snapshot {
            sample,
            uptime_secs,
            mounts,
        })
    }
}

/// Samples this machine every `interval_secs` into `shared`, until the
/// process stops, and takes in the agents `config` lists. With a Supabase
/// `db`, loads every host's saved summaries first and saves each new one.
///
/// # Errors
///
/// Never in practice: a reading or a save that fails is logged and retried.
pub(crate) async fn start(
    config: &ResourcesConfig,
    db: Option<history::Store>,
    shared: SharedStore,
) -> Result<()> {
    let mut sampler = Sampler::new(config);
    let interval_secs = config.interval_secs.max(1);
    let own = sampler.host();
    {
        let mut hosts = shared.write().await;
        hosts.own.clone_from(&own);
        hosts.db.clone_from(&db);
        hosts.tokens = config
            .agents
            .iter()
            .map(|(host, hash)| (host.clone(), hash.trim().to_ascii_lowercase()))
            .collect();
        let mut own_store = Store::named(&own);
        own_store.interval_secs = interval_secs;
        hosts.stores.insert(own.clone(), own_store);
        for host in config.agents.keys() {
            hosts
                .stores
                .entry(host.clone())
                .or_insert_with(|| Store::named(host));
        }
    }
    if let Some(db) = &db {
        let mut names: Vec<&String> = config.agents.keys().collect();
        if config.enable {
            names.push(&own);
        }
        for host in names {
            if let Err(error) = load(db, host, &shared).await {
                tracing::warn!("Could not load the resource history of {host}: {error}");
            }
        }
    }
    if !config.enable {
        // This machine isn't sampled; agents' pushes still come in.
        shared.write().await.stores.remove(&own);
        std::future::pending::<()>().await;
        return Ok(());
    }
    let mut ticks = tokio::time::interval(Duration::from_secs(interval_secs));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let Some(snapshot) = sampler.read().await else {
            continue;
        };
        let due = {
            let mut hosts = shared.write().await;
            let store = hosts
                .stores
                .entry(own.clone())
                .or_insert_with(|| Store::named(&own));
            store.uptime_secs = snapshot.uptime_secs;
            store.mounts = snapshot.mounts;
            store.last_seen = Some(unix_now());
            if let Some(sample) = snapshot.sample {
                store.push(&sample);
            }
            !store.unsaved_minutes.is_empty()
        };
        if due {
            save(&own, &shared).await;
        }
    }
}

/// A machine now and over the last 15 minutes, as served by `/api/resources`.
#[derive(Debug, Serialize)]
struct LiveState {
    /// Machine name.
    host: String,
    /// Whether it reported recently.
    online: bool,
    /// When it last reported, in seconds since the Unix epoch.
    last_seen: Option<u64>,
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

impl LiveState {
    /// What `store` holds, at `now`.
    fn of(store: &Store, now: u64) -> Self {
        Self {
            host: store.host.clone(),
            online: store.online(now),
            last_seen: store.last_seen,
            uptime_secs: store.uptime_secs,
            interval_secs: store.interval_secs,
            latest: store.live.back().copied(),
            live: store.live.iter().copied().collect(),
            mounts: store.mounts.clone(),
        }
    }
}

/// A machine in the list of `/api/resources/hosts`.
#[derive(Debug, Serialize)]
struct HostSummary {
    /// Machine name.
    host: String,
    /// Whether it is the machine the server runs on.
    own: bool,
    /// Whether it reported recently.
    online: bool,
    /// When it last reported, in seconds since the Unix epoch.
    last_seen: Option<u64>,
    /// Seconds since boot, at its last report.
    uptime_secs: Option<f64>,
    /// Its newest sample.
    latest: Option<Sample>,
}

/// Query naming a host; none means the server's own machine.
#[derive(Debug, Deserialize)]
struct HostQuery {
    /// The machine.
    host: Option<String>,
}

/// Query of `/api/resources/history`.
#[derive(Debug, Deserialize)]
struct HistoryQuery {
    /// `1h`, `24h`, `7d` or `30d`.
    range: String,
    /// The machine; none means the server's own.
    host: Option<String>,
}

/// Summaries over a range, as served by `/api/resources/history`.
#[derive(Debug, Serialize)]
struct History {
    /// The range asked for.
    range: String,
    /// One per minute up to a day, one per hour past that; oldest first.
    buckets: Vec<Bucket>,
}

/// The answer for a host this server doesn't know.
fn unknown_host(host: Option<&str>) -> (StatusCode, String) {
    (
        StatusCode::NOT_FOUND,
        format!("unknown host `{}`", host.unwrap_or("this machine")),
    )
}

/// Every machine: this one first, then the agents by name.
async fn hosts(State(shared): State<SharedStore>) -> Json<Vec<HostSummary>> {
    let now = unix_now();
    let hosts = shared.read().await;
    let mut list: Vec<HostSummary> = hosts
        .stores
        .values()
        .map(|store| HostSummary {
            host: store.host.clone(),
            own: store.host == hosts.own,
            online: store.online(now),
            last_seen: store.last_seen,
            uptime_secs: store.uptime_secs,
            latest: store.live.back().copied(),
        })
        .collect();
    drop(hosts);
    list.sort_by_key(|summary| !summary.own);
    Json(list)
}

/// A machine now.
async fn live(
    State(shared): State<SharedStore>,
    Query(query): Query<HostQuery>,
) -> std::result::Result<Json<LiveState>, (StatusCode, String)> {
    let hosts = shared.read().await;
    let store = hosts
        .get(query.host.as_deref())
        .ok_or_else(|| unknown_host(query.host.as_deref()))?;
    Ok(Json(LiveState::of(store, unix_now())))
}

/// A machine over a range.
async fn history(
    State(shared): State<SharedStore>,
    Query(query): Query<HistoryQuery>,
) -> std::result::Result<Json<History>, (StatusCode, String)> {
    let now = unix_now();
    let hosts = shared.read().await;
    let store = hosts
        .get(query.host.as_deref())
        .ok_or_else(|| unknown_host(query.host.as_deref()))?;
    let buckets = match query.range.as_str() {
        "1h" => store.minutes_since(now.saturating_sub(3600)),
        "24h" => store.minutes_since(now.saturating_sub(86_400)),
        "7d" => store.hours_since(now.saturating_sub(7 * 86_400)),
        "30d" => store.hours_since(now.saturating_sub(30 * 86_400)),
        other => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("unknown range `{other}`: use 1h, 24h, 7d or 30d"),
            ));
        }
    };
    drop(hosts);
    Ok(Json(History {
        range: query.range,
        buckets,
    }))
}

/// Routes serving `shared`, and taking in the agents' pushes.
pub(crate) fn routes<S>(shared: SharedStore) -> Router<S> {
    Router::new()
        .route("/api/resources", get(live))
        .route("/api/resources/hosts", get(hosts))
        .route("/api/resources/history", get(history))
        .route("/api/resources/push", post(push::receive))
        .with_state(shared)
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
    fn hours_sum_up_their_minutes() {
        let mut store = Store::default();
        // Two minutes in the first hour, then one in the next.
        store.push(&cpu_sample(3600, 10.0));
        store.push(&cpu_sample(3660, 30.0));
        store.push(&cpu_sample(7200, 50.0));
        let hour = store.hours.front().copied();
        assert_eq!(hour.map(|hour| hour.t), Some(3600));
        assert_eq!(hour.and_then(|hour| hour.avg.cpu_pct), Some(20.0));
        assert_eq!(hour.and_then(|hour| hour.max.cpu_pct), Some(30.0));
        assert_eq!(store.unsaved_hours.len(), 1);
        assert_eq!(store.unsaved_minutes.len(), 2);
        // The hour in progress comes last, from its minutes so far.
        let hours = store.hours_since(0);
        assert_eq!(
            hours
                .iter()
                .map(|hour| (hour.t, hour.avg.cpu_pct))
                .collect::<Vec<_>>(),
            vec![(3600, Some(20.0)), (7200, Some(50.0))]
        );
    }

    #[test]
    fn rows_hold_the_host_and_both_summaries() -> std::result::Result<(), serde_json::Error> {
        let row = Row {
            host: "coral".to_string(),
            bucket: Bucket {
                t: 60,
                avg: Metrics::default(),
                max: Metrics::default(),
            },
        };
        let json = serde_json::to_value(&row)?;
        assert_eq!(
            json.get("host").and_then(|host| host.as_str()),
            Some("coral")
        );
        assert_eq!(json.get("t").and_then(serde_json::Value::as_u64), Some(60));
        assert!(
            json.get("avg").is_some_and(serde_json::Value::is_object),
            "{json}"
        );
        let back: Row = serde_json::from_value(json)?;
        assert_eq!(back.bucket.t, 60);
        Ok(())
    }

    #[tokio::test]
    async fn summaries_wait_for_the_next_try_when_supabase_is_down() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-resources-down",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let key_file = dir.join("key");
        std::fs::write(&key_file, "key")?;
        // Nothing listens on port 9 of the loopback.
        let db = history::Store::new(&crate::config::supabase::SupabaseConfig {
            url: "http://127.0.0.1:9".to_string(),
            key_file: Some(key_file),
            table: "monitor_samples".to_string(),
        })?;
        let shared = with_db(Some(db.clone()));
        {
            let mut hosts = shared.write().await;
            let store = hosts.stores.entry("coral".to_string()).or_default();
            store.push(&cpu_sample(3600, 10.0));
            store.push(&cpu_sample(3660, 20.0));
            store.push(&cpu_sample(7200, 30.0));
        }
        assert!(load(&db, "coral", &shared).await.is_err());
        save("coral", &shared).await;
        let hosts = shared.read().await;
        let Some(store) = hosts.stores.get("coral") else {
            return Err(Error::Config("coral's store is gone".into()));
        };
        assert_eq!(
            store
                .unsaved_minutes
                .iter()
                .map(|minute| minute.t)
                .collect::<Vec<_>>(),
            vec![3600, 3660]
        );
        assert_eq!(store.unsaved_hours.len(), 1);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs the local stack: `just server::test-live` runs it"]
    async fn summaries_round_trip_through_the_schema() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-resources-live",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let key_file = dir.join("key");
        std::fs::write(&key_file, history::local_secret_key()?)?;
        let db = history::Store::new(&crate::config::supabase::SupabaseConfig {
            url: "http://127.0.0.1:54321".to_string(),
            key_file: Some(key_file),
            table: "monitor_samples".to_string(),
        })?;
        // A host of its own, and minutes and an hour from now, so load finds them.
        let host = format!("live-test-{}", std::process::id());
        let now = unix_now();
        let hour = hour_of(now) - 3600;
        let shared = with_db(Some(db.clone()));
        {
            let mut hosts = shared.write().await;
            let store = hosts.stores.entry(host.clone()).or_default();
            store.push(&cpu_sample(hour, 10.0));
            store.push(&cpu_sample(hour + 60, 30.0));
            store.push(&cpu_sample(hour + 3600, 50.0));
        }
        save(&host, &shared).await;
        let saved = shared
            .read()
            .await
            .stores
            .get(&host)
            .cloned()
            .unwrap_or_default();
        assert!(saved.unsaved_minutes.is_empty(), "minutes not saved");
        assert!(saved.unsaved_hours.is_empty(), "hours not saved");
        // Saving the same rows again is a no-op, not a conflict.
        let again = with_db(Some(db.clone()));
        {
            let mut hosts = again.write().await;
            let store = hosts.stores.entry(host.clone()).or_default();
            store.unsaved_minutes = saved.minutes.iter().copied().collect();
        }
        save(&host, &again).await;
        assert!(
            again
                .read()
                .await
                .stores
                .get(&host)
                .is_some_and(|store| store.unsaved_minutes.is_empty()),
            "a retry failed"
        );

        let loaded = SharedStore::default();
        load(&db, &host, &loaded).await?;
        let hosts = loaded.read().await;
        let loaded = hosts.stores.get(&host).cloned().unwrap_or_default();
        drop(hosts);
        assert_eq!(
            loaded
                .minutes
                .iter()
                .map(|minute| (minute.t, minute.avg.cpu_pct))
                .collect::<Vec<_>>(),
            vec![(hour, Some(10.0)), (hour + 60, Some(30.0))]
        );
        assert_eq!(
            loaded
                .hours
                .iter()
                .map(|hour| (hour.t, hour.max.cpu_pct))
                .collect::<Vec<_>>(),
            vec![(hour, Some(30.0))]
        );
        assert_eq!(
            loaded.last_t,
            hour + 60 + 59,
            "a resent sample would count twice"
        );
        for table in [MINUTES_TABLE, HOURS_TABLE] {
            db.delete(table, &[("host", format!("eq.{host}"))]).await?;
        }
        Ok(())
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

    #[test]
    fn agents_are_listed_once_heard_from() {
        let mut hosts = Hosts {
            own: "coral".to_string(),
            ..Hosts::default()
        };
        let mut coral = Store::named("coral");
        coral.last_seen = Some(1000);
        let mut squid = Store::named("squid");
        squid.push_secs = Some(15);
        squid.last_seen = Some(1000);
        hosts.stores.insert("coral".to_string(), coral);
        hosts.stores.insert("squid".to_string(), squid);
        hosts
            .stores
            .insert("krill".to_string(), Store::named("krill"));
        assert_eq!(
            hosts.agents(1010),
            vec![AgentStatus {
                host: "squid".to_string(),
                online: true,
                last_seen: 1000,
            }]
        );
        assert_eq!(hosts.agents(2000).first().map(|a| a.online), Some(false));
    }

    /// Stores saving to `db`, with coral as this machine, nothing sampled yet.
    fn with_db(db: Option<history::Store>) -> SharedStore {
        let mut hosts = Hosts {
            own: "coral".to_string(),
            db,
            ..Hosts::default()
        };
        hosts
            .stores
            .insert("coral".to_string(), Store::named("coral"));
        Arc::new(RwLock::new(hosts))
    }

    /// The status and body of `uri` from routes over coral and squid, with
    /// nothing sampled yet.
    async fn get_body(uri: &str) -> Option<(StatusCode, String)> {
        use tower::ServiceExt;

        let request = axum::http::Request::get(uri)
            .body(axum::body::Body::empty())
            .ok()?;
        let shared = with_db(None);
        shared
            .write()
            .await
            .stores
            .insert("squid".to_string(), Store::named("squid"));
        let response = routes::<()>(shared).oneshot(request).await.ok()?;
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
    async fn serves_another_host_and_refuses_an_unknown_one() {
        let response = get_body("/api/resources?host=squid").await;
        assert!(
            response.is_some_and(|(status, body)| status == StatusCode::OK
                && body.contains(r#""host":"squid""#)
                && body.contains(r#""online":false"#)),
            "squid not served"
        );
        let response = get_body("/api/resources/history?range=1h&host=worm").await;
        assert_eq!(
            response.map(|(status, _)| status),
            Some(StatusCode::NOT_FOUND)
        );
    }

    #[tokio::test]
    async fn lists_this_machine_first() {
        let response = get_body("/api/resources/hosts").await;
        assert!(
            response.is_some_and(|(status, body)| status == StatusCode::OK
                && body.starts_with(r#"[{"host":"coral","own":true"#)
                && body.contains(r#""host":"squid","own":false,"online":false"#)),
            "hosts not listed"
        );
    }

    #[test]
    fn a_host_is_online_within_three_pushes() {
        let store = Store {
            push_secs: Some(15),
            last_seen: Some(1000),
            ..Store::default()
        };
        assert!(store.online(1075));
        assert!(!store.online(1076));
        assert!(!Store::default().online(1000), "never seen");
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
        let response = get_body("/api/resources/history?range=30d").await;
        assert_eq!(response.map(|(status, _)| status), Some(StatusCode::OK));
        let response = get_body("/api/resources/history?range=2y").await;
        assert_eq!(
            response.map(|(status, _)| status),
            Some(StatusCode::BAD_REQUEST)
        );
    }
}
