/**
 * The media stack an agent reports: what plays, downloads, comes up and was
 * requested. Reading it takes a key, typed once per device.
 */

import { apiUrl } from "./network";
import { type HostServices, type ServiceState, servicesOf } from "./services";

/** Something being watched. */
export interface Playing {
  title: string;
  device: string | null;
  position_secs: number | null;
  length_secs: number | null;
  paused: boolean;
  /** Whether the video is converted on the fly, to `height` lines. */
  transcoding: boolean;
  height: number | null;
}

/** Where a download is at. */
export type Stage =
  | "downloading"
  | "queued"
  | "stalled"
  | "paused"
  | "importing"
  | "blocked"
  | "failed";

/** A download, its sizes in bytes. */
export interface Download {
  title: string;
  stage: Stage;
  size: number;
  done: number;
  eta_secs: number | null;
}

/** An episode or a film out soon. */
export interface Upcoming {
  title: string;
  /** ISO 8601. */
  at: string;
  film: boolean;
}

/** A request, waiting to be approved or on its way. */
export interface MediaRequest {
  title: string;
  waiting: boolean;
}

/** The media drive, in bytes. */
export interface Drive {
  path: string;
  total: number;
  used: number;
  films: number | null;
  series: number | null;
}

/**
 * One machine's media stack, as `/api/media` serves it. A section is null
 * when its app isn't configured or didn't answer; `errors` then says why.
 */
export interface MediaHost {
  host: string;
  last_seen: number;
  /** Whether it was read recently enough to still hold. */
  fresh: boolean;
  playing: Playing[] | null;
  downloads: Download[] | null;
  /** Bytes per second. */
  speed: number | null;
  upcoming: Upcoming[] | null;
  requests: MediaRequest[] | null;
  drive: Drive | null;
  /** Address each app opens at, by the name of its check. */
  links: Record<string, string>;
  /** Name of the VPN's check. */
  vpn: string | null;
  /** Names of the stack's other checks. */
  checks: string[];
  errors: Record<string, string>;
}

/**
 * What the server lets this device see: the media, or why not. `none`: no
 * agent reports any; `locked`: it wants a key, or another one; `closed`: it
 * has no key configured, so nobody may read it.
 */
export type MediaAnswer =
  | { access: "open"; hosts: MediaHost[] }
  | { access: "none" | "locked" | "closed" };

/** Where the key is kept on this device. */
const KEY = "monitor.media-key";

/** The key saved on this device, or "". */
export function savedMediaKey(): string {
  try {
    return localStorage.getItem(KEY) ?? "";
  } catch {
    return "";
  }
}

/** Saves the key on this device. */
export function saveMediaKey(key: string): void {
  try {
    localStorage.setItem(KEY, key);
  } catch {
    // Private mode or full: the key lasts until the page is closed.
  }
}

/** Asks the server for the media, with `key` if there is one. */
export async function fetchMedia(
  key: string,
  signal?: AbortSignal,
  server = "",
): Promise<MediaAnswer> {
  const response = await fetch(apiUrl("api/media", server), {
    ...(key === "" ? {} : { headers: { authorization: `Bearer ${key}` } }),
    ...(signal ? { signal } : {}),
  });
  switch (response.status) {
    case 404:
      return { access: "none" };
    case 401:
      return { access: "locked" };
    case 403:
      return { access: "closed" };
  }
  if (!response.ok) {
    throw new Error(`Server answered ${response.status}`);
  }
  const hosts: unknown = await response.json();
  return Array.isArray(hosts) && hosts.every((host) => Array.isArray(host?.checks))
    ? { access: "open", hosts: hosts as MediaHost[] }
    : { access: "none" };
}

/** The checks of `media`'s stack, among every host's services. */
export function mediaServices(media: MediaHost, services: HostServices[]): ServiceState[] {
  const names = new Set([...Object.keys(media.links), ...media.checks]);
  if (media.vpn !== null) {
    names.add(media.vpn);
  }
  return (servicesOf(services, media.host)?.services ?? []).filter(({ name }) => names.has(name));
}

/** Names whose capitals can't be guessed. */
const NAMES: Record<string, string> = { qbittorrent: "qBittorrent" };

/** "Jellyfin" for `jellyfin`. */
export function appName(check: string): string {
  return NAMES[check] ?? check.charAt(0).toUpperCase() + check.slice(1);
}

/** "1.9 TB", "850 GB", "3 MB": as drives and downloads are sold, by thousands. */
export function size(bytes: number): string {
  const units = ["B", "kB", "MB", "GB", "TB", "PB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 999.5 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit > 0 && value < 9.95 ? 1 : 0;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

/** "1:12:05", "42:10". */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const pad = (value: number) => String(value).padStart(2, "0");
  const minutes = Math.floor(whole / 60) % 60;
  const hours = Math.floor(whole / 3600);
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(whole % 60)}`
    : `${minutes}:${pad(whole % 60)}`;
}

/** "12 min left", "2 h 5 min left", "3 d left". */
export function timeLeft(seconds: number): string {
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) {
    return `${minutes} min left`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return minutes % 60 === 0 ? `${hours} h left` : `${hours} h ${minutes % 60} min left`;
  }
  return `${Math.round(hours / 24)} d left`;
}

/** "Today", "Tomorrow", "Sun 3 Jan": the day `at` falls on here. */
export function day(at: string, now: Date): string {
  const date = new Date(at);
  const midnight = (value: Date) =>
    new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  // Rounded: a day is an hour off when the clocks change.
  const days = Math.round((midnight(date) - midnight(now)) / 86_400_000);
  if (days === 0) {
    return "Today";
  }
  if (days === 1) {
    return "Tomorrow";
  }
  const weekday = date.toLocaleDateString("en-GB", { weekday: "short" });
  const month = date.toLocaleDateString("en-GB", { month: "short" });
  return `${weekday} ${date.getDate()} ${month}`;
}
