import { formatUptime, SAMPLE_SECONDS, uptime } from "../history";
import { ago } from "../network";
import { AgeChart, formatAge } from "./AgeChart";
import type { DeviceView } from "./DeviceList";
import { Heartbeat } from "./Heartbeat";
import { type Page, Pages } from "./Pages";
import { Resources } from "./Resources";
import { Services } from "./Services";

/** Props of {@link DeviceDetail}. */
interface DeviceDetailProps {
  device: DeviceView;
  /** The network it is on. */
  network: string;
  now: number;
  /** The server's address, or "" for the page's own origin. */
  server?: string;
  /** Goes back to the list, on screens too narrow to show both. */
  onBack: () => void;
}

/** How many beats the detail pane shows. */
const BEATS = 60;

/**
 * One device: its state now, its last checks, its uptime and how recently it
 * was seen; a swipe away, its resources and its services, when the server
 * records them.
 */
export function DeviceDetail({ device, network, now, server = "", onBack }: DeviceDetailProps) {
  const { resources, services } = device;
  const status = <Status device={device} now={now} />;
  const pages: Page[] = [{ id: "status", label: "Status", render: () => status }];
  if (resources !== undefined) {
    pages.push({
      id: "resources",
      label: "Resources",
      render: (active) => <Resources server={server} host={resources} active={active} />,
    });
  }
  if (services !== undefined) {
    pages.push({
      id: "services",
      label: "Services",
      render: () => <Services host={services} now={now} />,
    });
  }
  return (
    <article className="detail" aria-label={device.name}>
      <button type="button" className="back" onClick={onBack}>
        ‹ Devices
      </button>
      <h2 className="detail-title">{device.name}</h2>
      <p className="address">
        {network} · {device.detail || "no address"}
      </p>
      {pages.length === 1 ? status : <Pages label="Views" pages={pages} />}
    </article>
  );
}

/** Props of {@link Status}. */
interface StatusProps {
  device: DeviceView;
  now: number;
}

/** The device's last checks, its state, uptime and how recently it was seen. */
function Status({ device, now }: StatusProps) {
  const { samples } = device;
  const shown = samples.slice(-BEATS);
  const oldest = shown[0];
  return (
    <>
      <div className="card beats">
        <div className="grow">
          <Heartbeat samples={samples} count={BEATS} />
          <span className="beat-axis">
            <span>{oldest ? formatAge(now - oldest.t) : ""} ago</span>
            <span>now</span>
          </span>
          <span className="muted small">
            Checked every {SAMPLE_SECONDS === 60 ? "minute" : `${SAMPLE_SECONDS} s`} by the server
          </span>
        </div>
        <span className={device.online ? "status-pill up" : "status-pill down"}>
          {device.online ? "Up" : "Down"}
        </span>
      </div>

      <div className="card tiles">
        <div className="tile">
          <span className="label">Status</span>
          <span className="sub">(current)</span>
          <strong className={device.online ? "good" : "bad"}>
            {device.online ? "Online" : "Offline"}
          </strong>
        </div>
        <div className="tile">
          <span className="label">Last seen</span>
          <span className="sub">(last contact)</span>
          <strong>{ago(device.lastSeen, now)}</strong>
        </div>
        <div className="tile">
          <span className="label">Uptime</span>
          <span className="sub">(24 h)</span>
          <strong>{formatUptime(uptime(samples))}</strong>
        </div>
        <div className="tile">
          <span className="label">Checks</span>
          <span className="sub">(24 h)</span>
          <strong>{samples.length}</strong>
        </div>
      </div>

      <div className="card">
        <h3>Time since last seen</h3>
        <AgeChart samples={samples} />
      </div>
      {device.resources === undefined && (
        <p className="muted small hint">
          Its resources aren't recorded: run the monitor agent on it to see them here.
        </p>
      )}
    </>
  );
}
