/** One measurement of the machine; a value is null when the machine doesn't report it. */
export interface Metrics {
  /** CPU busy, in %. */
  cpu_pct: number | null;
  load1: number | null;
  cpu_freq_mhz: number | null;
  /** CPU package temperature, in °C. */
  cpu_temp_c: number | null;
  nvme_temp_c: number | null;
  /** GPU busy, in %. */
  gpu_pct: number | null;
  gpu_freq_mhz: number | null;
  /** CPU package power, the integrated GPU included, in W. */
  package_w: number | null;
  /** Integrated GPU power, in W. */
  gpu_w: number | null;
  /** In bytes. */
  mem_used: number | null;
  mem_total: number | null;
  swap_used: number | null;
  /** In bytes per second. */
  disk_read_bps: number | null;
  disk_write_bps: number | null;
  net_rx_bps: number | null;
  net_tx_bps: number | null;
}

/** Which value of {@link Metrics}. */
export type MetricKey = keyof Metrics;

/** One sample of the live view. */
export interface Sample extends Metrics {
  /** Seconds since the Unix epoch. */
  t: number;
}

/** A minute or an hour of samples: each value's mean and peak. */
export interface Bucket {
  /** Start of the minute, in seconds since the Unix epoch. */
  t: number;
  avg: Metrics;
  max: Metrics;
}

/** Space on a mounted file system, in bytes. */
export interface Mount {
  path: string;
  used: number;
  total: number;
}

/** What `/api/resources` answers. */
export interface LiveState {
  host: string;
  /** Whether the machine reported recently. */
  online: boolean;
  /** When it last reported, in seconds since the Unix epoch. */
  last_seen: number | null;
  uptime_secs: number | null;
  interval_secs: number;
  latest: Sample | null;
  /** The last 15 minutes, oldest first. */
  live: Sample[];
  mounts: Mount[];
}

/** A machine in what `/api/resources/hosts` answers. */
export interface HostSummary {
  host: string;
  /** Whether it is the machine the server runs on; it comes first. */
  own: boolean;
  online: boolean;
  last_seen: number | null;
  uptime_secs: number | null;
  latest: Sample | null;
}

/** What `/api/resources/history` answers. */
export interface ResourceHistory {
  range: string;
  /** One per minute up to a day, one per hour past that; oldest first. */
  buckets: Bucket[];
}

/** The time spans the page offers. */
export const RANGES = ["live", "1h", "24h", "7d", "30d"] as const;

/** One of {@link RANGES}. */
export type Range = (typeof RANGES)[number];

/** `path` on the server at `server`, or relative to the page when it is empty. */
function apiUrl(path: string, server: string): string {
  return server === "" ? path : new URL(path, `${server.replace(/\/+$/, "")}/`).href;
}

/** GETs `path` from the server and parses its JSON. */
async function getJson<T>(path: string, server: string, signal?: AbortSignal): Promise<T> {
  const response = await fetch(apiUrl(path, server), signal ? { signal } : {});
  if (!response.ok) {
    throw new Error(`Server answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/** `&host=<host>`, or nothing for the server's own machine. */
function hostParam(host: string | null): string {
  return host === null ? "" : `host=${encodeURIComponent(host)}`;
}

/** Every machine the server knows: its own first, then the agents'. */
export function fetchHosts(signal?: AbortSignal, server = ""): Promise<HostSummary[]> {
  return getJson("api/resources/hosts", server, signal);
}

/** `host` (null: the server's own machine) now and over the last 15 minutes. */
export function fetchLive(
  signal?: AbortSignal,
  server = "",
  host: string | null = null,
): Promise<LiveState> {
  const query = hostParam(host);
  return getJson(`api/resources${query ? `?${query}` : ""}`, server, signal);
}

/** Summaries of `host` over `range`: per minute up to a day, per hour past that. */
export function fetchHistory(
  range: Exclude<Range, "live">,
  signal?: AbortSignal,
  server = "",
  host: string | null = null,
): Promise<ResourceHistory> {
  const query = hostParam(host);
  return getJson(`api/resources/history?range=${range}${query ? `&${query}` : ""}`, server, signal);
}

/** "512 B", "3.2 kB", "6.5 GB": decimal units, as disks and links are sold. */
export function formatBytes(bytes: number): string {
  const units = ["B", "kB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (Math.abs(value) >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits).replace(/\.0$/, "")} ${units[unit]}`;
}

/** "45 s", "12 min", "4 h 10 min" or "12 d 4 h". */
export function formatUptime(seconds: number): string {
  const s = Math.floor(seconds);
  if (s < 60) {
    return `${s} s`;
  }
  if (s < 3600) {
    return `${Math.floor(s / 60)} min`;
  }
  if (s < 86400) {
    return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  }
  return `${Math.floor(s / 86400)} d ${Math.floor((s % 86400) / 3600)} h`;
}

/** How alarming a value is. */
export type Level = "good" | "warn" | "bad";

/** "good" under `warn`, "bad" from `bad` on, "warn" between. */
export function level(value: number, warn: number, bad: number): Level {
  if (value >= bad) {
    return "bad";
  }
  return value >= warn ? "warn" : "good";
}

/** Energy used over `points`, each standing for `seconds`, in Wh. */
export function energyWh(watts: (number | null)[], seconds: number): number {
  return watts.reduce<number>((sum, value) => sum + (value ?? 0) * seconds, 0) / 3600;
}
