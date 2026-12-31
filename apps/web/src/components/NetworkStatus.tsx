import { type ReactNode, useEffect, useRef, useState } from "react";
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
import { fetchMedia, type MediaAnswer, mediaServices, savedMediaKey, saveMediaKey } from "../media";
import { fetchNetworkState, type NetworkState } from "../network";
import { fetchHosts, type HostSummary } from "../resources";
import { fetchServices, type HostServices, ownServices, servicesOf } from "../services";
import { DeviceDetail } from "./DeviceDetail";
import { DeviceList, type NetworkGroup } from "./DeviceList";
import { Media } from "./Media";
import { MEDIA, type MediaEntry, NetworkSidebar } from "./NetworkSidebar";
import { Pages } from "./Pages";
import { PullToRefresh, RefreshContext } from "./PullToRefresh";
import { Resources } from "./Resources";
import { Services } from "./Services";
import { ServicesTag } from "./ServicesTag";

/** How often the state is refreshed, in milliseconds. */
const REFRESH_MS = 10_000;

/** How often the server's history is fetched again, in milliseconds. */
const HISTORY_MS = 5 * 60_000;

/** How often the machines whose resources are recorded are fetched again, in milliseconds. */
const HOSTS_MS = 60_000;

/** How often every host's services are fetched again, in milliseconds. */
const SERVICES_MS = 30_000;

/** How often the media stack is fetched again, in milliseconds. */
const MEDIA_MS = 10_000;

/** How many round trips the average ping is taken over. */
const PINGS = 30;

/** What `selected` holds when the server itself is picked. */
const SERVER = "server";

/** Where the picked network is saved on the device. */
const NETWORK_KEY = "monitor.network";

/** Where whether the sidebar is folded is saved on the device. */
const SIDEBAR_KEY = "monitor.sidebar";

/** Whether the screen is too narrow for the list and the device side by side. */
function narrow(): boolean {
  return globalThis.matchMedia?.("(max-width: 859px)").matches ?? false;
}

/** `localStorage`'s value for `key`, or null where it can't be read. */
function stored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Saves `value` under `key`, where `localStorage` can be written. */
function store(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private mode or full: the choice lasts until the page is closed.
  }
}

/** Props of {@link NetworkStatus}. */
interface NetworkStatusProps {
  /** The server's address, or "" for the page's own origin. */
  server?: string;
}

/**
 * The networks in a sidebar, the picked one's devices as a list, and the
 * device picked in a pane beside it.
 */
export function NetworkStatus({ server = "" }: NetworkStatusProps) {
  const [state, setState] = useState<NetworkState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<History>(() => loadHistory());
  const [pings, setPings] = useState<number[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [hosts, setHosts] = useState<HostSummary[]>([]);
  const [services, setServices] = useState<HostServices[]>([]);
  // Null until the server first answers.
  const [media, setMedia] = useState<MediaAnswer | null>(null);
  const [mediaKey, setMediaKey] = useState(savedMediaKey);
  const [network, setNetwork] = useState(() => stored(NETWORK_KEY) ?? "personal");
  // A phone starts folded: unfolded, the sidebar covers the list.
  const [open, setOpen] = useState(() => !narrow() && stored(SIDEBAR_KEY) !== "folded");
  // Bumped by a pull to refresh: every fetch runs again at once.
  const [tick, setTick] = useState(0);
  // Settles the pull's spinner once the networks are fetched again.
  const refreshed = useRef<(() => void) | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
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
        })
        .finally(() => {
          refreshed.current?.();
          refreshed.current = null;
        });
    };
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [server, tick]);

  // The server checks while the app is closed: take its history on opening,
  // on coming back to the app, and now and then while open.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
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
  }, [server, tick]);

  // Which machines have their resources recorded, to tag their devices.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
  useEffect(() => {
    const controller = new AbortController();
    const load = () => {
      // A server from before agents has no list: no device is tagged.
      fetchHosts(controller.signal, server)
        .then((next) => {
          if (!controller.signal.aborted) {
            setHosts(next);
          }
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setHosts([]);
          }
        });
    };
    load();
    const timer = setInterval(load, HOSTS_MS);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [server, tick]);

  // Every host's services, for their devices' cards and panes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
  useEffect(() => {
    const controller = new AbortController();
    const load = () => {
      fetchServices(controller.signal, server)
        .then((next) => {
          if (!controller.signal.aborted) {
            setServices(next);
          }
        })
        .catch(() => {
          // Unreachable: keep the last states, which say how old they are.
        });
    };
    load();
    const timer = setInterval(load, SERVICES_MS);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [server, tick]);

  // The media stack, for its entry in the sidebar and its page.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` changes on a pull to refresh, to fetch again at once.
  useEffect(() => {
    const controller = new AbortController();
    const load = () => {
      fetchMedia(mediaKey, controller.signal, server)
        .then((next) => {
          if (!controller.signal.aborted) {
            setMedia(next);
          }
        })
        .catch(() => {
          // Unreachable: keep the last state, which says how old it is.
        });
    };
    load();
    const timer = setInterval(load, MEDIA_MS);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [server, tick, mediaKey]);

  const refresh = () =>
    new Promise<void>((resolve) => {
      refreshed.current?.();
      refreshed.current = resolve;
      setTick((past) => past + 1);
    });
  /** `content`, which a pull from the top refreshes. */
  const refreshable = (content: ReactNode) => (
    <PullToRefresh onRefresh={refresh}>
      <RefreshContext value={tick}>{content}</RefreshContext>
    </PullToRefresh>
  );

  if (state === null) {
    return refreshable(
      error ? (
        <p role="status" className="status error">
          Server unreachable: {error}
        </p>
      ) : (
        <p role="status" className="empty">
          Loading…
        </p>
      ),
    );
  }

  const now = Date.now() / 1000;
  const groups = toGroups(state, history, hosts, services);
  const serverServices = ownServices(services);
  const group = groups.find((entry) => entry.id === network) ?? groups[0];
  const picked = groups
    .flatMap((entry) => entry.devices.map((device) => ({ device, network: entry.title })))
    .find(({ device }) => device.id === selected);
  const ping = pings[pings.length - 1];
  const average = pings.reduce((sum, value) => sum + value, 0) / Math.max(1, pings.length);
  const serverPicked = selected === SERVER;
  const serverName = hosts.find((summary) => summary.own)?.host ?? "Server";

  const mediaEntry = toMediaEntry(media, services);
  const onMedia = network === MEDIA && media !== null && mediaEntry !== undefined;

  const pickNetwork = (id: string) => {
    setNetwork(id);
    store(NETWORK_KEY, id);
    if (narrow()) {
      setOpen(false);
    }
  };
  const toggle = () => {
    setOpen(!open);
    store(SIDEBAR_KEY, open ? "folded" : "open");
  };

  return refreshable(
    <div className={!onMedia && (picked || serverPicked) ? "monitor picked" : "monitor"}>
      <NetworkSidebar
        networks={groups.map((entry) => ({
          id: entry.id,
          name: entry.name,
          short: entry.short,
          rail: entry.rail,
          up: entry.up,
          online: entry.devices.filter((device) => device.online).length,
          total: entry.devices.length,
        }))}
        media={mediaEntry}
        selected={onMedia ? MEDIA : (group?.id ?? network)}
        onSelect={pickNetwork}
        open={open}
        onToggle={toggle}
      />
      {open && (
        <button
          type="button"
          className="scrim"
          aria-hidden="true"
          tabIndex={-1}
          onClick={() => setOpen(false)}
        />
      )}
      {onMedia ? (
        <Media
          answer={media}
          services={services}
          now={now}
          tried={mediaKey !== ""}
          onKey={(key) => {
            saveMediaKey(key);
            setMediaKey(key);
          }}
        />
      ) : (
        <>
          <aside className="list">
            <button
              type="button"
              className={serverPicked ? "card server-ping selected" : "card server-ping"}
              aria-pressed={serverPicked}
              onClick={() => setSelected(SERVER)}
            >
              <span className="label">
                Server ping
                {serverServices && <ServicesTag host={serverServices} />}
              </span>
              <strong>{ping === undefined ? "–" : `${Math.round(ping)} ms`}</strong>
              <span className="muted">avg {Math.round(average)} ms</span>
            </button>
            {error && (
              <p role="status" className="status error">
                Server unreachable, showing the last state: {error}
              </p>
            )}
            {group && <DeviceList group={group} selected={selected} onSelect={setSelected} />}
          </aside>
          <section className="pane" aria-label="Device">
            {picked ? (
              <DeviceDetail
                key={picked.device.id}
                device={picked.device}
                network={picked.network}
                now={now}
                server={server}
                onBack={() => setSelected(null)}
              />
            ) : serverPicked ? (
              <article className="detail" aria-label="Server">
                <button type="button" className="back" onClick={() => setSelected(null)}>
                  ‹ Devices
                </button>
                <h2 className="detail-title">{serverName}</h2>
                <p className="address">Server · {server || window.location.host}</p>
                {serverServices ? (
                  <Pages
                    label="Views"
                    pages={[
                      {
                        id: "resources",
                        label: "Resources",
                        render: (active) => <Resources server={server} active={active} />,
                      },
                      {
                        id: "services",
                        label: "Services",
                        render: () => <Services host={serverServices} now={now} />,
                      },
                    ]}
                  />
                ) : (
                  <Resources server={server} />
                )}
              </article>
            ) : (
              <p className="empty">Pick a device to see its history.</p>
            )}
          </section>
        </>
      )}
    </div>,
  );
}

/** The media page's entry in the sidebar; none while no agent reports a media stack. */
function toMediaEntry(media: MediaAnswer | null, services: HostServices[]): MediaEntry | undefined {
  if (media === null || media.access === "none") {
    return undefined;
  }
  const hosts = media.access === "open" ? media.hosts : [];
  const checks = hosts.flatMap((host) => mediaServices(host, services));
  return {
    host: hosts.map((host) => host.host).join(", "),
    up: checks.filter((check) => check.status === "up").length,
    total: checks.length,
  };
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

/** A network of the sidebar, and its devices. */
interface Network extends NetworkGroup {
  id: string;
  name: string;
  short: string;
  rail: string;
}

/**
 * The machine `name`'s resources are recorded under, as `?host=` takes it
 * (null: the server's own), or undefined if none is: a device and its
 * machine go by the same name, whatever its case.
 */
function recordedAs(name: string, hosts: HostSummary[]): string | null | undefined {
  const host = hosts.find((summary) => summary.host.toLowerCase() === name.toLowerCase());
  if (host === undefined) {
    return undefined;
  }
  return host.own ? null : host.host;
}

/**
 * The two networks of `state`, each device with its history, where its
 * resources are, and the services its machine checks.
 */
function toGroups(
  state: NetworkState,
  history: History,
  hosts: HostSummary[],
  services: HostServices[],
): Network[] {
  const { personal, external } = state;
  return [
    {
      id: "personal",
      name: "Personal network",
      short: personal.interface,
      rail: personal.interface,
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
          resources: recordedAs(peer.name, hosts),
          services: servicesOf(services, peer.name),
        };
      }),
    },
    {
      id: "external",
      name: "External network",
      short: "Headscale",
      rail: "HS",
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
          resources: recordedAs(node.name, hosts),
          services: servicesOf(services, node.name),
        };
      }),
    },
  ];
}
