import { useContext, useEffect, useState } from "react";
import { ago } from "../network";
import {
  type Bucket,
  energyWh,
  fetchHistory,
  fetchLive,
  formatBytes,
  formatUptime,
  type Level,
  type LiveState,
  level,
  type MetricKey,
  type Metrics,
  RANGES,
  type Range,
  type Sample,
} from "../resources";
import { RefreshContext } from "./PullToRefresh";
import { type Point, ResourceChart, type Series } from "./ResourceChart";

/** How often the live state is refreshed, in milliseconds. */
const LIVE_MS = 5_000;
/** How often a longer range is refreshed, in milliseconds. */
const HISTORY_MS = 60_000;

/** Props of {@link Resources}. */
interface ResourcesProps {
  /** The server's address, or "" for the page's own origin. */
  server?: string;
  /** The machine shown, as its agent names it; null is the server's own. */
  host?: string | null;
  /** Whether the page is on screen; it only polls while it is. */
  active?: boolean;
  /** Compact chart, optionally with the media host's drive usage. */
  summary?: "network" | "media";
}

/** What each range button says. */
const RANGE_LABELS: Record<Range, string> = {
  live: "Live",
  "1h": "1 h",
  "24h": "24 h",
  "7d": "7 d",
  "30d": "30 d",
};

/** How far back each range goes, in seconds. */
const RANGE_SECS: Record<Range, number> = {
  live: 15 * 60,
  "1h": 3600,
  "24h": 86400,
  "7d": 7 * 86400,
  "30d": 30 * 86400,
};

/** "14%". */
const percent = (value: number) => `${Math.round(value)}%`;
/** "9.2 W". */
const watts = (value: number) => `${value < 10 ? value.toFixed(1) : Math.round(value)} W`;
/** "52 °C". */
const celsius = (value: number) => `${Math.round(value)} °C`;
/** "1.2 MB/s". */
const rate = (value: number) => `${formatBytes(value)}/s`;

/**
 * One machine's CPU, GPU, memory, power, temperatures, disks and network,
 * live and over time: the server's own, or a host whose agent reports to it.
 */
export function Resources({ server = "", host = null, active = true, summary }: ResourcesProps) {
  const [live, setLive] = useState<LiveState | null>(null);
  const [buckets, setBuckets] = useState<Bucket[]>([]);
  const [range, setRange] = useState<Range>("live");
  const [error, setError] = useState<string | null>(null);
  const tick = useContext(RefreshContext);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
  useEffect(() => {
    if (!active) {
      return;
    }
    const controller = new AbortController();
    const fail = (reason: unknown) => {
      if (!controller.signal.aborted) {
        setError(reason instanceof Error ? reason.message : String(reason));
      }
    };
    const loadLive = () => {
      fetchLive(controller.signal, server, host)
        .then((next) => {
          setLive(next);
          setError(null);
        })
        .catch(fail);
    };
    const loadHistory = () => {
      if (range !== "live") {
        fetchHistory(range, controller.signal, server, host)
          .then((next) => setBuckets(next.buckets))
          .catch(fail);
      }
    };
    loadLive();
    loadHistory();
    const liveTimer = setInterval(loadLive, LIVE_MS);
    const historyTimer = setInterval(loadHistory, HISTORY_MS);
    return () => {
      clearInterval(liveTimer);
      clearInterval(historyTimer);
      controller.abort();
    };
  }, [server, active, range, host, tick]);

  if (live === null) {
    return error ? (
      <p role="status" className="status error">
        Server unreachable: {error}
      </p>
    ) : (
      <p role="status" className="empty">
        Loading…
      </p>
    );
  }

  const latest = live.latest;
  /** The series of `key` over the picked range. */
  const points = (key: MetricKey): Point[] =>
    range === "live"
      ? live.live.map((sample: Sample) => ({ t: sample.t, v: sample[key] }))
      : buckets.map((bucket) => ({ t: bucket.t, v: bucket.avg[key], peak: bucket.max[key] }));
  const line = (label: string, color: string, key: MetricKey): Series => ({
    label,
    color,
    points: points(key),
  });

  const step = { live: live.interval_secs, "1h": 60, "24h": 60, "7d": 3600, "30d": 3600 }[range];
  const now = Date.now() / 1000;
  const span: [number, number] = [now - RANGE_SECS[range], now];
  // Past this, the machine was off: a missed minute or hour, or a minute
  // without samples in the live view.
  const gap = range === "live" ? Math.max(60, 3 * live.interval_secs) : 1.5 * step;
  const chart = { gap, span };
  const ranges = (
    <fieldset className="range">
      <legend className="sr-only">Time range</legend>
      {RANGES.map((option) => (
        <button
          key={option}
          type="button"
          aria-pressed={range === option}
          onClick={() => {
            if (range !== option) {
              setBuckets([]);
              setRange(option);
            }
          }}
        >
          {RANGE_LABELS[option]}
        </button>
      ))}
    </fieldset>
  );
  const networkChart = (
    <ResourceChart
      title="Network"
      {...chart}
      format={rate}
      series={[line("in", "var(--accent)", "net_rx_bps"), line("out", "var(--info)", "net_tx_bps")]}
    />
  );
  if (summary) {
    const show = (value: number | null | undefined) =>
      live.online && value != null && !error ? rate(value) : "—";
    const traffic = (
      <>
        <div className="traffic-title">Network usage · {live.host}</div>
        {ranges}
        <div className="rates">
          <div>
            ↓ Download<strong>{show(latest?.net_rx_bps)}</strong>
          </div>
          <div>
            ↑ Upload<strong>{show(latest?.net_tx_bps)}</strong>
          </div>
        </div>
        {(!live.online || error) && (
          <p role="status" className="status error">
            {error ?? "Host offline"}
          </p>
        )}
        {networkChart}
      </>
    );
    if (summary === "network") return traffic;
    return (
      <>
        <Drive live={live} stale={!!error || !live.online} />
        <h2>Host traffic</h2>
        <div className="m-hero">{traffic}</div>
      </>
    );
  }
  const power = points("package_w");
  const known = power.flatMap((point) => (point.v === null ? [] : [point.v]));
  const peak = Math.max(0, ...power.map((point) => point.peak ?? point.v ?? 0));
  const powerNote =
    known.length > 0
      ? `avg ${watts(known.reduce((sum, value) => sum + value, 0) / known.length)} · peak ${watts(peak)} · ${energyWh(
          power.map((point) => point.v),
          step,
        ).toFixed(1)} Wh`
      : undefined;

  return (
    <div className="resources">
      <div className="resource-title">
        <div className="grow">
          <p className="address">
            {live.online ? (
              live.uptime_secs === null ? (
                "Uptime unknown"
              ) : (
                `up ${formatUptime(live.uptime_secs)}`
              )
            ) : (
              <span className="offline-note">
                {live.last_seen === null
                  ? "Offline, never reported"
                  : `Offline, last seen ${ago(live.last_seen, now)}`}
              </span>
            )}
          </p>
        </div>
        {ranges}
      </div>
      {error && (
        <p role="status" className="status error">
          Server unreachable, showing the last state: {error}
        </p>
      )}
      <Tiles latest={latest} />
      <div className="charts">
        <ResourceChart
          title="CPU and GPU"
          {...chart}
          top={100}
          format={percent}
          series={[line("CPU", "var(--accent)", "cpu_pct"), line("GPU", "var(--info)", "gpu_pct")]}
        />
        <ResourceChart
          title="Memory"
          {...chart}
          top={latest?.mem_total ?? undefined}
          format={formatBytes}
          series={[
            line("used", "var(--accent)", "mem_used"),
            line("swap", "var(--muted)", "swap_used"),
          ]}
        />
        <ResourceChart
          title="Power"
          {...chart}
          format={watts}
          note={powerNote}
          series={[
            line("CPU package", "var(--accent)", "package_w"),
            line("iGPU", "var(--info)", "gpu_w"),
          ]}
        />
        <ResourceChart
          title="Temperature"
          {...chart}
          top={100}
          format={celsius}
          series={[
            line("CPU", "var(--warn)", "cpu_temp_c"),
            line("NVMe", "var(--info)", "nvme_temp_c"),
          ]}
        />
        {networkChart}
        <Disks live={live} />
      </div>
    </div>
  );
}

/** Props of {@link Tiles}. */
interface TilesProps {
  latest: Metrics | null;
}

/** The latest value of each main metric, coloured when it runs high. */
function Tiles({ latest }: TilesProps) {
  if (latest === null) {
    return <p className="empty">Waiting for the first sample…</p>;
  }
  const tiles: { label: string; sub: string; value: string; level?: Level }[] = [];
  if (latest.cpu_pct !== null) {
    tiles.push({
      label: "CPU",
      sub: "(now)",
      value: percent(latest.cpu_pct),
      level: level(latest.cpu_pct, 70, 90),
    });
  }
  if (latest.gpu_pct !== null) {
    tiles.push({
      label: "GPU",
      sub: "(now)",
      value: percent(latest.gpu_pct),
      level: level(latest.gpu_pct, 70, 90),
    });
  }
  if (latest.mem_used !== null && latest.mem_total !== null) {
    tiles.push({
      label: "RAM",
      sub: "(used)",
      value: `${formatBytes(latest.mem_used)} / ${formatBytes(latest.mem_total)}`,
      level: level(latest.mem_used / latest.mem_total, 0.8, 0.9),
    });
  }
  if (latest.package_w !== null) {
    tiles.push({ label: "Power", sub: "(CPU package)", value: watts(latest.package_w) });
  }
  if (latest.cpu_temp_c !== null) {
    tiles.push({
      label: "CPU temp",
      sub: "(package)",
      value: celsius(latest.cpu_temp_c),
      level: level(latest.cpu_temp_c, 75, 90),
    });
  }
  return (
    <div className="card tiles resource-tiles">
      {tiles.map((tile) => (
        <div key={tile.label} className="tile">
          <span className="label">{tile.label}</span>
          <span className="sub">{tile.sub}</span>
          <strong className={tile.level ?? ""}>{tile.value}</strong>
        </div>
      ))}
    </div>
  );
}

/** Props of {@link Disks}. */
interface DisksProps {
  live: LiveState;
}

/** Space on each mount, and the disks' current reads and writes. */
function Disks({ live }: DisksProps) {
  const latest = live.latest;
  return (
    <section className="card disks" aria-label="Disks">
      <h3>Disks</h3>
      {live.mounts.length === 0 && <p className="empty">No mounts reported.</p>}
      <dl className="bars">
        {live.mounts.map((mount) => {
          const used = mount.total > 0 ? (100 * mount.used) / mount.total : 0;
          return (
            <div key={mount.path}>
              <dt>{mount.path}</dt>
              <dd>
                <span className={`bar ${level(used, 80, 90)}`}>
                  <i style={{ width: `${used}%` }} />
                </span>
                {formatBytes(mount.used)} / {formatBytes(mount.total)}
              </dd>
            </div>
          );
        })}
      </dl>
      {latest?.disk_read_bps != null && latest.disk_write_bps != null && (
        <p className="muted small">
          read {rate(latest.disk_read_bps)} · write {rate(latest.disk_write_bps)}
        </p>
      )}
    </section>
  );
}

/** Keep the selected path visible if the drive disappears between reports. */
function Drive({ live, stale }: { live: LiveState; stale: boolean }) {
  const [path, setPath] = useState(
    () => live.mounts.find((m) => m.path === "/data")?.path ?? live.mounts[0]?.path ?? "",
  );
  const selected =
    path || live.mounts.find((m) => m.path === "/data")?.path || live.mounts[0]?.path;
  const mount = live.mounts.find((m) => m.path === selected);
  const percent =
    mount && mount.total > 0 ? Math.min(100, Math.max(0, (100 * mount.used) / mount.total)) : 0;
  return (
    <section aria-label="Drive">
      <div className="m-row media-heading">
        <h2 className="grow">Drive</h2>
        {live.mounts.length > 1 || (!mount && selected) ? (
          <select
            aria-label="Drive path"
            value={selected}
            onChange={(e) => setPath(e.target.value)}
          >
            {!mount && <option>{selected}</option>}
            {live.mounts.map((m) => (
              <option key={m.path}>{m.path}</option>
            ))}
          </select>
        ) : (
          <strong>{selected}</strong>
        )}
      </div>
      <div className="m-hero media-drive">
        {stale ? (
          <span className="m-warn">Drive status unavailable</span>
        ) : !mount || mount.total <= 0 ? (
          <span className="muted">
            {selected ? `No capacity reported for ${selected}` : "No mounts reported."}
          </span>
        ) : (
          <>
            <div className="m-row">
              <strong className="grow">
                {formatBytes(Math.max(0, mount.total - mount.used))} free
              </strong>
              <span className="muted">of {formatBytes(mount.total)}</span>
            </div>
            <span className={`bar ${level(percent, 80, 90)}`}>
              <i style={{ width: `${percent}%` }} />
            </span>
            <div className="m-row muted">
              <span className="grow">{formatBytes(mount.used)} used</span>
              {Math.round(percent)}% used
            </div>
          </>
        )}
      </div>
    </section>
  );
}
