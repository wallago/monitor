import { type ReactNode, useState } from "react";
import { formatUptime, uptime } from "../history";
import { type HostServices, ownServices } from "../services";
import { Media } from "./Media";
import type { Network } from "./NetworkStatus";
import { Resources } from "./Resources";
import { Services } from "./Services";
import { ServicesTag } from "./ServicesTag";

const paths = {
  Overview: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  Devices: "M3 4h15v6M13 14H3V4M7 18h5M10 14v4M16 10h6v11h-6z",
  Services: "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
  Media: "M3 5h18v14H3zM10 9l5 3-5 3z",
  Settings: "M4 6h7M15 6h5M4 18h3M11 18h9M4 12h11M19 12h1M11 4h4v4h-4zM7 16h4v4H7zM15 10h4v4h-4z",
  server: "M3 3h18v7H3zM3 14h18v7H3zM7 6.5h1M7 17.5h1M12 6.5h5M12 17.5h5",
  pulse: "M2 12h5l3-9 4 18 3-9h5",
  bell: "M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9M10 21h4",
};
function Icon({ name }: { name: keyof typeof paths }) {
  return (
    <svg
      width="22"
      height="22"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
const tabs = ["Overview", "Devices", "Services", "Media", "Settings"] as const;
type Tab = (typeof tabs)[number];
interface Props {
  group: Network;
  groups: Network[];
  onNetwork: (id: string) => void;
  onSelect: (id: string | null) => void;
  server: string;
  serverName: string;
  ping: number | undefined;
  average: number;
  services: HostServices[];
  checksState: "loading" | "ready" | "failed";
  now: number;
  error: string | null;
  detail: ReactNode;
  settings: ReactNode;
}

export function Mobile({
  group,
  groups,
  onNetwork,
  onSelect,
  server,
  serverName,
  ping,
  average,
  services,
  checksState,
  now,
  error,
  detail,
  settings,
}: Props) {
  const [tab, setTab] = useState<Tab>("Overview");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("All");
  const [issues, setIssues] = useState(false);
  const go = (next: Tab, alerts = false) => {
    onSelect(null);
    setTab(next);
    setIssues(alerts);
    setFilter("All");
    setQuery("");
    document.documentElement.scrollTop = 0;
  };
  const select = (id: string) => {
    onSelect(id);
    document.documentElement.scrollTop = 0;
  };
  const own = ownServices(services);
  const targets = new Set(group.devices.map((device) => device.services));
  const hosts = services.filter((h) => h.own || targets.has(h));
  const checks = hosts.flatMap((h) =>
    h.services.map((s) => ({ host: h.host, service: s, healthy: h.fresh && s.status === "up" })),
  );
  const failures = checks.filter((check) => !check.healthy);
  const first = failures[0];
  const visible = hosts
    .map((h) => ({
      ...h,
      services: h.services.filter((s) => !issues || !h.fresh || s.status !== "up"),
    }))
    .filter((h) => h.services.length);
  const overview = tab === "Overview";
  const online = group.devices.filter((d) => d.online).length;
  const devices = overview
    ? group.devices.slice(0, 4)
    : group.devices.filter(
        (d) =>
          (filter === "All" || d.online === (filter === "Online")) &&
          `${d.name} ${d.detail}`.toLowerCase().includes(query.trim().toLowerCase()),
      );
  return (
    <div className="mobile">
      <div className="m-row m-brand">
        <Icon name="pulse" />
        <span className="grow">Monitor</span>
        <button
          type="button"
          className="m-bell"
          aria-label="Service alerts"
          onClick={() => go("Services", true)}
        >
          <Icon name="bell" />
          {first && <i />}
        </button>
      </div>
      {error && (
        <p role="status" className="status error">
          Server unreachable, showing the last state: {error}
        </p>
      )}
      {detail || (
        <>
          <div className="m-row m-network">
            <select
              aria-label="Network"
              value={group.id}
              onChange={(e) => {
                onNetwork(e.target.value);
                setQuery("");
                setFilter("All");
              }}
            >
              {groups.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.id === "personal" ? `WireGuard · ${n.short}` : n.short}
                </option>
              ))}
            </select>
            <small className={group.up && !error ? "m-ok" : "m-warn"}>
              ● {error ? "Last known" : group.up ? "Connected" : "Down"}
            </small>
          </div>
          {group.error && <p className="status error">{group.error}</p>}
          {overview && (
            <>
              <div className="m-hero">
                <Resources server={server} summary="network" />
                <div className="m-stats">
                  <button type="button" onClick={() => select("server")}>
                    <strong>{ping === undefined ? "—" : `${Math.round(average)} ms`}</strong>Avg
                    ping
                  </button>
                  <button type="button" onClick={() => go("Devices")}>
                    <strong>
                      {online}/{group.devices.length}
                    </strong>
                    Online
                  </button>
                  <button type="button" onClick={() => go("Services")}>
                    <strong>
                      {checks.length ? `${checks.length - failures.length}/${checks.length}` : "—"}
                    </strong>
                    Services up
                  </button>
                </div>
              </div>
              {first && (
                <button
                  type="button"
                  className="m-alert m-row"
                  onClick={() => go("Services", true)}
                >
                  <Icon name="bell" />
                  <span className="grow">
                    {first.service.name} · {first.host}
                    <small>
                      {first.service.status === "down" ? "Down" : "Check unavailable"}
                      {failures.length > 1 && ` · +${failures.length - 1} more`}
                    </small>
                  </span>
                  ›
                </button>
              )}
            </>
          )}
          {(overview || tab === "Devices") && (
            <>
              <div className="m-row m-heading">
                <h2 className="grow">Devices</h2>
                {overview && (
                  <button type="button" onClick={() => go("Devices")}>
                    View all →
                  </button>
                )}
              </div>
              {!overview && (
                <>
                  <input
                    type="search"
                    aria-label="Search devices"
                    placeholder="Search name or IP address"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                  <div className="m-filters">
                    {["All", "Online", "Offline"].map((f) => (
                      <button
                        type="button"
                        key={f}
                        aria-pressed={filter === f}
                        onClick={() => setFilter(f)}
                      >
                        {f}
                      </button>
                    ))}
                  </div>
                </>
              )}
              <div className="m-list">
                {overview && (
                  <button type="button" className="m-row" onClick={() => select("server")}>
                    <span className="m-icon">
                      <Icon name="server" />
                    </span>
                    <span className="grow">
                      {serverName}
                      <small>Monitor server</small>
                    </span>
                    <span>
                      {ping === undefined ? "—" : `${Math.round(ping)} ms`}
                      {own && <ServicesTag host={own} />}
                    </span>
                    ›
                  </button>
                )}
                {devices.map((d) => (
                  <button type="button" className="m-row" key={d.id} onClick={() => select(d.id)}>
                    <span className="m-icon">
                      <Icon name={d.resources === undefined ? "Devices" : "server"} />
                    </span>
                    <span className="grow">
                      {d.name}
                      <small>{d.detail}</small>
                    </span>
                    <span className={d.online ? "m-ok" : "m-warn"}>
                      {d.online ? "Online" : "Offline"}
                      {d.services ? (
                        <ServicesTag host={d.services} />
                      ) : (
                        <small>{formatUptime(uptime(d.samples))} uptime</small>
                      )}
                    </span>
                    ›
                  </button>
                ))}
                {!devices.length && <p className="empty">No devices</p>}
              </div>
            </>
          )}
          {tab === "Services" && (
            <>
              <h2>Services</h2>
              <div className="m-filters">
                <button type="button" aria-pressed={!issues} onClick={() => setIssues(false)}>
                  All {checks.length}
                </button>
                <button type="button" aria-pressed={issues} onClick={() => setIssues(true)}>
                  Alerts {failures.length}
                </button>
              </div>
              {visible.map((h) => (
                <section key={h.host}>
                  <h2>{h.host}</h2>
                  <Services host={h} now={now} />
                </section>
              ))}
              {!visible.length && (
                <p className="empty">
                  {checks.length ? "No active alerts" : "No service checks reported"}
                </p>
              )}
            </>
          )}
          {tab === "Media" && (
            <Media
              key={group.id}
              hosts={hosts}
              server={server}
              now={now}
              checksState={checksState}
            />
          )}
          {tab === "Settings" && (
            <>
              <h2>Settings</h2>
              {settings}
            </>
          )}
        </>
      )}
      <nav aria-label="Main">
        {tabs.map((t) => (
          <button
            type="button"
            key={t}
            aria-current={tab === t ? "page" : undefined}
            onClick={() => go(t)}
          >
            <Icon name={t} />
            {t}
          </button>
        ))}
      </nav>
    </div>
  );
}
