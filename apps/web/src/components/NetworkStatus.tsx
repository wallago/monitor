import { useEffect, useState } from "react";
import {
  deviceId,
  fetchHistory,
  type History,
  loadHistory,
  merge,
  type Observed,
  record,
  saveHistory,
} from "../history";
import { fetchNetworkState, type NetworkState } from "../network";
import { DeviceDetail } from "./DeviceDetail";
import { DeviceList, type NetworkGroup } from "./DeviceList";

/** How often the state is refreshed, in milliseconds. */
const REFRESH_MS = 10_000;

/** How often the server's history is fetched again, in milliseconds. */
const HISTORY_MS = 5 * 60_000;

/** How many round trips the average ping is taken over. */
const PINGS = 30;

/** Props of {@link NetworkStatus}. */
interface NetworkStatusProps {
  /** The server's address, or "" for the page's own origin. */
  server?: string;
}

/** The networks' devices as a list, and the one picked in a detail pane beside it. */
export function NetworkStatus({ server = "" }: NetworkStatusProps) {
  const [state, setState] = useState<NetworkState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<History>(() => loadHistory());
  const [pings, setPings] = useState<number[]>([]);
  const [selected, setSelected] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const load = () => {
      const sent = performance.now();
      fetchNetworkState(controller.signal, server)
        .then((next) => {
          const ping = performance.now() - sent;
          setState(next);
          setError(null);
          setPings((past) => [...past, ping].slice(-PINGS));
          setHistory((past) => {
            const updated = record(past, observe(next), Date.now() / 1000);
            saveHistory(updated);
            return updated;
          });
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

  // The server checks while the app is closed: take its history on opening,
  // on coming back to the app, and now and then while open.
  useEffect(() => {
    const controller = new AbortController();
    const sync = () => {
      fetchHistory(controller.signal, server).then((recorded) => {
        if (recorded !== null && !controller.signal.aborted) {
          setHistory((past) => {
            const merged = merge(past, recorded);
            saveHistory(merged);
            return merged;
          });
        }
      });
    };
    const onVisible = () => {
      if (document.visibilityState === "visible") {
        sync();
      }
    };
    sync();
    const timer = setInterval(sync, HISTORY_MS);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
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
  const groups = toGroups(state, history);
  const picked = groups
    .flatMap((group) => group.devices.map((device) => ({ device, network: group.title })))
    .find(({ device }) => device.id === selected);
  const ping = pings[pings.length - 1];
  const average = pings.reduce((sum, value) => sum + value, 0) / Math.max(1, pings.length);

  return (
    <div className={picked ? "monitor picked" : "monitor"}>
      <aside className="list">
        <div className="card server-ping">
          <span className="label">Server ping</span>
          <strong>{ping === undefined ? "–" : `${Math.round(ping)} ms`}</strong>
          <span className="muted">avg {Math.round(average)} ms</span>
        </div>
        {error && (
          <p role="status" className="status error">
            Server unreachable, showing the last state: {error}
          </p>
        )}
        <DeviceList groups={groups} selected={selected} onSelect={setSelected} />
      </aside>
      <section className="pane" aria-label="Device">
        {picked ? (
          <DeviceDetail
            device={picked.device}
            network={picked.network}
            now={now}
            onBack={() => setSelected(null)}
          />
        ) : (
          <p className="empty">Pick a device to see its history.</p>
        )}
      </section>
    </div>
  );
}

/** Every device of `state`, as the history records it. */
function observe(state: NetworkState): Observed[] {
  return [
    ...state.personal.peers.map((peer) => ({
      id: deviceId("personal", peer.name),
      online: peer.connected,
      lastSeen: peer.last_handshake,
    })),
    ...state.external.nodes.map((node) => ({
      id: deviceId("external", node.name),
      online: node.online,
      lastSeen: node.last_seen,
    })),
  ];
}

/** The two networks of `state`, each device with its history. */
function toGroups(state: NetworkState, history: History): NetworkGroup[] {
  const { personal, external } = state;
  return [
    {
      title: `Personal network (${personal.interface})`,
      up: personal.up,
      error: personal.error,
      devices: personal.peers.map((peer) => {
        const id = deviceId("personal", peer.name);
        return {
          id,
          name: peer.name,
          detail: peer.allowed_ips.join(", "),
          online: peer.connected,
          lastSeen: peer.last_handshake,
          samples: history[id] ?? [],
        };
      }),
    },
    {
      title: "External network (Headscale)",
      up: external.up,
      error: external.error,
      devices: external.nodes.map((node) => {
        const id = deviceId("external", node.name);
        return {
          id,
          name: node.name,
          detail: node.ip_addresses.join(", "),
          online: node.online,
          lastSeen: node.last_seen,
          samples: history[id] ?? [],
        };
      }),
    },
  ];
}
