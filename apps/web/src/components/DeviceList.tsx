import { formatUptime, type Sample, uptime } from "../history";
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
  groups: NetworkGroup[];
  selected: string | null;
  onSelect: (id: string) => void;
}

/** How many beats each row shows. */
const BEATS = 30;

/** Every device, by network: its uptime, name and last checks. */
export function DeviceList({ groups, selected, onSelect }: DeviceListProps) {
  return (
    <>
      {groups.map((group) => {
        const online = group.devices.filter((device) => device.online).length;
        return (
          <section key={group.title} aria-label={group.title} className="group">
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
                      </span>
                      <Heartbeat samples={device.samples} count={BEATS} />
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </>
  );
}
