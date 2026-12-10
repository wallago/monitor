/** A peer of the personal network, as `/api/network` reports it. */
export interface Peer {
  name: string;
  public_key: string;
  endpoint: string | null;
  allowed_ips: string[];
  /** Seconds since the Unix epoch, or null if the peer never connected. */
  last_handshake: number | null;
  connected: boolean;
}

/** A node of the external network, as `/api/network` reports it. */
export interface Node {
  name: string;
  ip_addresses: string[];
  tags: string[];
  online: boolean;
  /** Seconds since the Unix epoch, or null if never seen. */
  last_seen: number | null;
}

/** The personal network: one WireGuard interface. */
export interface PersonalNetwork {
  interface: string;
  up: boolean;
  error: string | null;
  peers: Peer[];
}

/** The external network: Headscale. */
export interface ExternalNetwork {
  up: boolean;
  error: string | null;
  nodes: Node[];
}

/** What `/api/network` answers. */
export interface NetworkState {
  personal: PersonalNetwork;
  external: ExternalNetwork;
}

/** The URL of `path` on the server at `server`, or relative to the page when it is empty. */
export function apiUrl(path: string, server: string): string {
  return server === "" ? path : new URL(path, `${server.replace(/\/+$/, "")}/`).href;
}

/**
 * Fetches the connection state from the server at `server`, or, when it is
 * empty, relative to the page, so it works under any base path.
 */
export async function fetchNetworkState(signal?: AbortSignal, server = ""): Promise<NetworkState> {
  const response = await fetch(apiUrl("api/network", server), signal ? { signal } : {});
  if (!response.ok) {
    throw new Error(`Server answered ${response.status}`);
  }
  return (await response.json()) as NetworkState;
}

/** "just now", "5 min ago", "3 h ago", "2 d ago", or "never". */
export function ago(seconds: number | null, now: number): string {
  if (seconds === null) {
    return "never";
  }
  const elapsed = Math.max(0, Math.floor(now - seconds));
  if (elapsed < 60) {
    return "just now";
  }
  if (elapsed < 3600) {
    return `${Math.floor(elapsed / 60)} min ago`;
  }
  if (elapsed < 86400) {
    return `${Math.floor(elapsed / 3600)} h ago`;
  }
  return `${Math.floor(elapsed / 86400)} d ago`;
}
