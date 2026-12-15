/**
 * The services each host checks, such as Attic on coral: a systemd unit, an
 * HTTP probe, or both, checked by the server on its own machine and by the
 * agents on theirs.
 */

import { apiUrl } from "./network";

/** One past check of a service. */
export interface ServiceSample {
  /** Seconds since the Unix epoch. */
  t: number;
  up: boolean;
  /** How long its HTTP probe took, in milliseconds. */
  ms: number | null;
}

/** What the page shows of a service now. */
export type ServiceStatus = "up" | "down" | "stale" | "unknown";

/** A service as `/api/services` serves it. */
export interface ServiceState {
  name: string;
  status: ServiceStatus;
  /** When it was last checked, absent before its first check since the server started. */
  t?: number;
  unit?: string | null;
  /** "active (running)", "failed (failed)", "not found". */
  unit_state?: string | null;
  url?: string | null;
  http_status?: number | null;
  latency_ms?: number | null;
  /** Why it is down. */
  error?: string | null;
  /** Its newest checks, oldest first. */
  recent: ServiceSample[];
  /** Share of the kept checks it was up, from 0 to 1. */
  uptime: number | null;
}

/** A host's services as `/api/services` serves them. */
export interface HostServices {
  host: string;
  /** Whether it is the machine the server runs on; it comes first. */
  own: boolean;
  /** Whether it checked recently enough that its states still hold. */
  fresh: boolean;
  last_seen: number | null;
  interval_secs: number;
  services: ServiceState[];
}

/** Every host's services; an empty list from a server that doesn't check any. */
export async function fetchServices(signal?: AbortSignal, server = ""): Promise<HostServices[]> {
  const response = await fetch(apiUrl("api/services", server), signal ? { signal } : {});
  if (response.status === 404) {
    return [];
  }
  if (!response.ok) {
    throw new Error(`Server answered ${response.status}`);
  }
  const hosts: unknown = await response.json();
  return Array.isArray(hosts) ? (hosts as HostServices[]) : [];
}

/** The host named `name`, whatever its case, if it checks any service. */
export function servicesOf(hosts: HostServices[], name: string): HostServices | undefined {
  return hosts.find(
    (host) => host.host.toLowerCase() === name.toLowerCase() && host.services.length > 0,
  );
}

/** The server's own host, if it checks any service. */
export function ownServices(hosts: HostServices[]): HostServices | undefined {
  return hosts.find((host) => host.own && host.services.length > 0);
}

/** How many of `host`'s services are down or no longer reported. */
export function notUp(host: HostServices): number {
  return host.services.filter((service) => service.status !== "up").length;
}

/** "active (running) · HTTP 200 in 12 ms": what was seen of a service. */
export function describe(service: ServiceState): string {
  const parts: string[] = [];
  if (service.unit_state) {
    parts.push(service.unit_state);
  }
  if (service.http_status !== undefined && service.http_status !== null) {
    const latency =
      service.latency_ms !== undefined && service.latency_ms !== null
        ? ` in ${service.latency_ms} ms`
        : "";
    parts.push(`HTTP ${service.http_status}${latency}`);
  }
  return parts.join(" · ");
}
