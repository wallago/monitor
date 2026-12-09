import { useEffect, useState } from "react";
import { ago, fetchNetworkState, type NetworkState } from "../network";

/** How often the state is refreshed, in milliseconds. */
const REFRESH_MS = 10_000;

/** One device row: its name, whether it is connected, and when it was last seen. */
interface Device {
  name: string;
  detail: string;
  online: boolean;
  lastSeen: number | null;
}

/** Props of {@link NetworkStatus}. */
interface NetworkStatusProps {
  /** The server's address, or "" for the page's own origin. */
  server?: string;
}

/** Connection state of the personal (WireGuard) and external (Headscale) networks. */
export function NetworkStatus({ server = "" }: NetworkStatusProps) {
  const [state, setState] = useState<NetworkState | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const load = () => {
      fetchNetworkState(controller.signal, server)
        .then((next) => {
          setState(next);
          setError(null);
        })
        .catch((reason: unknown) => {
          if (!controller.signal.aborted) {
            setError(reason instanceof Error ? reason.message : String(reason));
          }
        });
    };
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [server]);

  if (state === null) {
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

  const now = Date.now() / 1000;
  const { personal, external } = state;
  return (
    <>
      {error && (
        <p role="status" className="status error">
          Server unreachable, showing the last state: {error}
        </p>
      )}
      <Network
        title={`Personal network (${personal.interface})`}
        up={personal.up}
        error={personal.error}
        now={now}
        devices={personal.peers.map((peer) => ({
          name: peer.name,
          detail: peer.allowed_ips.join(", "),
          online: peer.connected,
          lastSeen: peer.last_handshake,
        }))}
      />
      <Network
        title="External network (Headscale)"
        up={external.up}
        error={external.error}
        now={now}
        devices={external.nodes.map((node) => ({
          name: node.name,
          detail: node.ip_addresses.join(", "),
          online: node.online,
          lastSeen: node.last_seen,
        }))}
      />
    </>
  );
}

/** Props of {@link Network}. */
interface NetworkProps {
  title: string;
  up: boolean;
  error: string | null;
  devices: Device[];
  now: number;
}

/** One network: whether it is up and how many devices are online, then each of its devices. */
function Network({ title, up, error, devices, now }: NetworkProps) {
  const online = devices.filter((device) => device.online).length;
  const share = devices.length === 0 ? 0 : (online / devices.length) * 100;
  return (
    <section aria-label={title}>
      <h2>
        <span className={up ? "dot up" : "dot down"} aria-hidden="true" />
        {title}
      </h2>
      {up ? (
        <div className="summary">
          <span className="ratio">
            {online} of {devices.length} online
          </span>
          <span className="progress" aria-hidden="true">
            <span style={{ width: `${share}%` }} />
          </span>
        </div>
      ) : (
        <div className="summary down">
          <span className="ratio">{`Down${error ? `: ${error}` : ""}`}</span>
        </div>
      )}
      {devices.length > 0 && (
        <ul>
          {devices.map((device) => (
            <li key={device.name} className={device.online ? "device" : "device offline"}>
              <span className={device.online ? "dot up" : "dot"} aria-hidden="true" />
              <div className="body">
                <span className="name">{device.name}</span>
                <span className="state">{device.online ? "online" : "offline"}</span>
                <span className="meta">
                  {device.detail} · last seen {ago(device.lastSeen, now)}
                </span>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
