/**
 * Each device's past states. The server checks every device in the background
 * and serves what it recorded; this device keeps a copy, and adds its own
 * checks while the app is open, so it still has a history when the server
 * is out of reach or doesn't record one.
 */

import { apiUrl } from "./network";

/** One check of one device. */
export interface Sample {
  /** When it was taken, in seconds since the Unix epoch. */
  t: number;
  /** Whether the device was online. */
  up: boolean;
  /** Seconds since the device was last seen, or null if never. */
  age: number | null;
}

/** Samples by device id, oldest first. */
export type History = Record<string, Sample[]>;

/** A device as the history records it. */
export interface Observed {
  id: string;
  online: boolean;
  lastSeen: number | null;
}

/** How far back samples are kept, in seconds. */
export const KEEP_SECONDS = 24 * 3600;

/** The shortest time between two kept samples of a device, in seconds. */
export const SAMPLE_SECONDS = 60;

/** Where the history is kept. */
const KEY = "monitor.history";

/** What reading and saving the history needs of `localStorage`. */
export type HistoryStorage = Pick<Storage, "getItem" | "setItem">;

/** A sample as stored: `[t, 1 or 0, age or -1]`, to keep the storage small. */
type Packed = [number, number, number];

/** The id a device's history is kept under. */
export function deviceId(network: "personal" | "external", name: string): string {
  return `${network}:${name}`;
}

/**
 * Adds a sample of each device seen `now`, at most one per
 * {@link SAMPLE_SECONDS}, and drops samples older than {@link KEEP_SECONDS}.
 */
export function record(history: History, devices: Observed[], now: number): History {
  const next: History = {};
  const since = now - KEEP_SECONDS;
  for (const [id, samples] of Object.entries(history)) {
    const kept = samples.filter((sample) => sample.t > since);
    if (kept.length > 0) {
      next[id] = kept;
    }
  }
  for (const device of devices) {
    const samples = next[device.id] ?? [];
    const last = samples[samples.length - 1];
    if (last === undefined || now - last.t >= SAMPLE_SECONDS) {
      const age = device.lastSeen === null ? null : Math.max(0, now - device.lastSeen);
      next[device.id] = [...samples, { t: now, up: device.online, age }];
    }
  }
  return next;
}

/** The share of samples where the device was online, in percent, or null with none. */
export function uptime(samples: Sample[]): number | null {
  if (samples.length === 0) {
    return null;
  }
  const up = samples.filter((sample) => sample.up).length;
  return (up / samples.length) * 100;
}

/** "100%", "99.5%", "12.3%" or "–". */
export function formatUptime(percent: number | null): string {
  if (percent === null) {
    return "–";
  }
  return percent === 100 ? "100%" : `${percent.toFixed(1)}%`;
}

/** The history saved on this device, or an empty one. */
export function loadHistory(storage: HistoryStorage = localStorage): History {
  let parsed: unknown;
  try {
    parsed = JSON.parse(storage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
  if (typeof parsed !== "object" || parsed === null) {
    return {};
  }
  const history: History = {};
  for (const [id, packed] of Object.entries(parsed)) {
    if (Array.isArray(packed)) {
      history[id] = packed.filter(isPacked).map(([t, up, age]) => ({
        t,
        up: up === 1,
        age: age < 0 ? null : age,
      }));
    }
  }
  return history;
}

/** Saves the history on this device; a full storage only loses the history. */
export function saveHistory(history: History, storage: HistoryStorage = localStorage): void {
  const packed: Record<string, Packed[]> = {};
  for (const [id, samples] of Object.entries(history)) {
    packed[id] = samples.map((sample) => [sample.t, sample.up ? 1 : 0, sample.age ?? -1]);
  }
  try {
    storage.setItem(KEY, JSON.stringify(packed));
  } catch {
    // Over quota: the history still lives in memory until the page closes.
  }
}

/**
 * The history the server recorded, or null if it can't be had, such as from a
 * server too old to record one.
 */
export async function fetchHistory(signal?: AbortSignal, server = ""): Promise<History | null> {
  try {
    const response = await fetch(apiUrl("api/history", server), signal ? { signal } : {});
    return response.ok ? parseServerHistory(await response.json()) : null;
  } catch {
    return null;
  }
}

/** The samples in what `/api/history` answered, skipping anything else. */
export function parseServerHistory(body: unknown): History {
  const history: History = {};
  if (typeof body !== "object" || body === null) {
    return history;
  }
  for (const [id, samples] of Object.entries(body)) {
    if (Array.isArray(samples)) {
      history[id] = samples.flatMap(toSample);
    }
  }
  return history;
}

/**
 * The server's history, plus the checks this device made after the server's
 * last one of each device, and the devices only this device has seen.
 */
export function merge(local: History, server: History): History {
  const merged: History = { ...local };
  for (const [id, samples] of Object.entries(server)) {
    const last = samples[samples.length - 1];
    const newer = last === undefined ? [] : (local[id] ?? []).filter((sample) => sample.t > last.t);
    merged[id] = last === undefined ? (local[id] ?? []) : [...samples, ...newer];
  }
  return merged;
}

/** `value` as a sample, if it is one as the server sends it: `{ t, up, age }`. */
function toSample(value: unknown): Sample[] {
  if (typeof value !== "object" || value === null) {
    return [];
  }
  const { t, up, age } = value as Record<string, unknown>;
  if (typeof t !== "number" || typeof up !== "boolean") {
    return [];
  }
  return [{ t, up, age: typeof age === "number" ? age : null }];
}

/** Whether `value` is a stored sample. */
function isPacked(value: unknown): value is Packed {
  return (
    Array.isArray(value) && value.length === 3 && value.every((item) => typeof item === "number")
  );
}
