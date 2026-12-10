import { useEffect, useState } from "react";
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
import { type Point, ResourceChart, type Series } from "./ResourceChart";

/** How often the live state is refreshed, in milliseconds. */
const LIVE_MS = 5_000;
/** How often a longer range is refreshed, in milliseconds. */
const HISTORY_MS = 60_000;

/** Props of {@link Resources}. */
interface ResourcesProps {
  /** The server's address, or "" for the page's own origin. */
  server?: string;
  /** Whether the page is on screen; it only polls while it is. */
  active?: boolean;
}

/** What each range button says. */
const RANGE_LABELS: Record<Range, string> = {
  live: "Live",
  "1h": "1 h",
  "24h": "24 h",
  "7d": "7 d",
  "30d": "30 d",
};

/** "14%". */
const percent = (value: number) => `${Math.round(value)}%`;
/** "9.2 W". */
const watts = (value: number) => `${value < 10 ? value.toFixed(1) : Math.round(value)} W`;
/** "52 °C". */
const celsius = (value: number) => `${Math.round(value)} °C`;
/** "1.2 MB/s". */
const rate = (value: number) => `${formatBytes(value)}/s`;

/** The machine's CPU, GPU, memory, power, temperatures, disks and network, live and over time. */
export function Resources({ server = "", active = true }: ResourcesProps) {
  const [live, setLive] = useState<LiveState | null>(null);
  const [buckets, setBuckets] = useState<Bucket[]>([]);
  const [range, setRange] = useState<Range>("live");
  const [error, setError] = useState<string | null>(null);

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
    const loadLive = () =>
      fetchLive(controller.signal, server)
        .then((next) => {
          setLive(next);
          setError(null);
        })
        .catch(fail);
    const loadHistory = () => {
      if (range !== "live") {
        fetchHistory(range, controller.signal, server)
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
  }, [server, active, range]);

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
  const power = points("package_w");
  const step = { live: live.interval_secs, "1h": 60, "24h": 60, "7d": 3600, "30d": 3600 }[range];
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
    <div className="monitor picked resources">
      <aside className="list">
        <h2>
          <span className="dot up" aria-hidden="true" />
          <span className="grow">Machines</span>
        </h2>
        <HostCard host={live.host} uptime={live.uptime_secs} latest={latest} />
      </aside>
      <section className="pane" aria-label="Machine">
        <div className="resource-title">
          <div className="grow">
            <h2 className="detail-title">{live.host}</h2>
            <p className="address">
              {live.uptime_secs === null
                ? "Uptime unknown"
                : `up ${formatUptime(live.uptime_secs)}`}
            </p>
          </div>
          <fieldset className="range">
            <legend className="sr-only">Time range</legend>
            {RANGES.map((option) => (
              <button
                key={option}
                type="button"
                aria-pressed={range === option}
                onClick={() => setRange(option)}
              >
                {RANGE_LABELS[option]}
              </button>
            ))}
          </fieldset>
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
            top={100}
            format={percent}
            series={[
              line("CPU", "var(--accent)", "cpu_pct"),
              line("GPU", "var(--info)", "gpu_pct"),
            ]}
          />
          <ResourceChart
            title="Memory"
            top={latest?.mem_total ?? undefined}
            format={formatBytes}
            series={[
              line("used", "var(--accent)", "mem_used"),
              line("swap", "var(--muted)", "swap_used"),
            ]}
          />
          <ResourceChart
            title="Power"
            format={watts}
            note={powerNote}
            series={[
              line("CPU package", "var(--accent)", "package_w"),
              line("iGPU", "var(--info)", "gpu_w"),
            ]}
          />
          <ResourceChart
            title="Temperature"
            top={100}
            format={celsius}
            series={[
              line("CPU", "var(--warn)", "cpu_temp_c"),
              line("NVMe", "var(--info)", "nvme_temp_c"),
            ]}
          />
          <ResourceChart
            title="Network"
            format={rate}
            series={[
              line("in", "var(--accent)", "net_rx_bps"),
              line("out", "var(--info)", "net_tx_bps"),
            ]}
          />
          <Disks live={live} />
        </div>
      </section>
    </div>
  );
}

/** Props of {@link HostCard}. */
interface HostCardProps {
  host: string;
  uptime: number | null;
  latest: Sample | null;
}

/** The machine in the list: its name, uptime, and a bar per main value. */
function HostCard({ host, uptime, latest }: HostCardProps) {
  const memory =
    latest?.mem_used != null && latest.mem_total
      ? (100 * latest.mem_used) / latest.mem_total
      : null;
  const bars: [string, number | null, string][] = [
    ["CPU", latest?.cpu_pct ?? null, percent(latest?.cpu_pct ?? 0)],
    ["RAM", memory, percent(memory ?? 0)],
    ["GPU", latest?.gpu_pct ?? null, percent(latest?.gpu_pct ?? 0)],
  ];
  return (
    <div className="host selected">
      <div className="line">
        <span className="name">{host}</span>
        {uptime !== null && <span className="tag">up {formatUptime(uptime)}</span>}
      </div>
      <dl className="bars">
        {bars
          .filter(([, value]) => value !== null)
          .map(([label, value, text]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                <span className="bar">
                  <i style={{ width: `${Math.min(100, value ?? 0)}%` }} />
                </span>
                {text}
              </dd>
            </div>
          ))}
      </dl>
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
