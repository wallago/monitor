import { formatUptime, type Sample, uptime } from "../history";
import { type HostServices, notUp } from "../services";
import { Heartbeat } from "./Heartbeat";

/** A device as the list and the detail pane show it. */
export interface DeviceView {
  id: string;
  name: string;
  /** Its addresses. */
  detail: string;
  online: boolean;
  /** Seconds since the Unix epoch, or null if never seen. */
  lastSeen: number | null;
  samples: Sample[];
  /**
   * The machine whose resources the server records for it, as
   * `?host=` takes it (null: the server's own), or undefined when none is.
   */
  resources?: string | null | undefined;
  /** The services its machine checks, when it checks any. */
  services?: HostServices | undefined;
}

/** A network and its devices. */
export interface NetworkGroup {
  title: string;
  up: boolean;
  error: string | null;
  devices: DeviceView[];
}

/** Props of {@link DeviceList}. */
interface DeviceListProps {
  group: NetworkGroup;
  selected: string | null;
  onSelect: (id: string) => void;
}

/** How many of a machine's services are up, on its card. */
function ServicesTag({ host }: { host: HostServices }) {
  const down = notUp(host);
  const total = host.services.length;
  return (
    <span
      className={down > 0 ? "services-tag down" : "services-tag"}
      title={down > 0 ? `${down} of its services not up` : "All its services are up"}
    >
      {total - down}/{total} services
    </span>
  );
}

/** How many beats each row shows. */
const BEATS = 30;

/** A network's devices: their uptime, name, last checks, and whether their resources are recorded. */
export function DeviceList({ group, selected, onSelect }: DeviceListProps) {
  const online = group.devices.filter((device) => device.online).length;
  return (
    <section aria-label={group.title} className="group">
      <h2>
        <span className={group.up ? "dot up" : "dot down"} aria-hidden="true" />
        <span className="grow">{group.title}</span>
        {group.up && (
          <span className="count">
            {online} of {group.devices.length} online
          </span>
        )}
      </h2>
      {!group.up && (
        <p className="status error">{`Down${group.error ? `: ${group.error}` : ""}`}</p>
      )}
      {group.up && group.devices.length === 0 && <p className="empty">No devices</p>}
      <ul>
        {group.devices.map((device) => {
          const percent = uptime(device.samples);
          return (
            <li key={device.id}>
              <button
                type="button"
                className={device.id === selected ? "device selected" : "device"}
                aria-pressed={device.id === selected}
                onClick={() => onSelect(device.id)}
              >
                <span className="line">
                  <span
                    className={device.online ? "pill up" : "pill down"}
                    title="Uptime over the last 24 h"
                  >
                    {formatUptime(percent)}
                  </span>
                  <span className="name">{device.name}</span>
                  <span className="sr-only">{device.online ? "online" : "offline"}</span>
                  {device.resources !== undefined && (
                    <span className="recorded" title="Its resources are recorded">
                      <svg className="icon" viewBox="0 0 16 16" aria-hidden="true">
                        <path d="M2 14h12M4 11V7M8 11V3M12 11V6" />
                      </svg>
                      stats
                    </span>
                  )}
                  {device.services && <ServicesTag host={device.services} />}
                </span>
                <Heartbeat samples={device.samples} count={BEATS} />
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
