import { formatUptime, SAMPLE_SECONDS, uptime } from "../history";
import { ago } from "../network";
import { AgeChart, formatAge } from "./AgeChart";
import type { DeviceView } from "./DeviceList";
import { Heartbeat } from "./Heartbeat";

/** Props of {@link DeviceDetail}. */
interface DeviceDetailProps {
  device: DeviceView;
  /** The network it is on. */
  network: string;
  now: number;
  /** Goes back to the list, on screens too narrow to show both. */
  onBack: () => void;
}

/** How many beats the detail pane shows. */
const BEATS = 60;

/** One device: its state now, its last checks, its uptime and how recently it was seen. */
export function DeviceDetail({ device, network, now, onBack }: DeviceDetailProps) {
  const { samples } = device;
  const shown = samples.slice(-BEATS);
  const oldest = shown[0];
  return (
    <article className="detail" aria-label={device.name}>
      <button type="button" className="back" onClick={onBack}>
        ‹ Devices
      </button>
      <h2 className="detail-title">{device.name}</h2>
      <p className="address">
        {network} · {device.detail || "no address"}
      </p>

      <div className="card beats">
        <div className="grow">
          <Heartbeat samples={samples} count={BEATS} />
          <span className="beat-axis">
            <span>{oldest ? formatAge(now - oldest.t) : ""} ago</span>
            <span>now</span>
          </span>
          <span className="muted small">
            Checked every {SAMPLE_SECONDS === 60 ? "minute" : `${SAMPLE_SECONDS} s`} while the app
            is open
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
    </article>
  );
}
