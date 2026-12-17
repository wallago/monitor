import { ago } from "../network";
import { describe, type HostServices, type ServiceStatus } from "../services";
import { Heartbeat } from "./Heartbeat";

/** Props of {@link Services}. */
interface ServicesProps {
  host: HostServices;
  now: number;
}

/** How many beats each service shows. */
const BEATS = 60;

/** What each status's pill says. */
const LABELS: Record<ServiceStatus, string> = {
  up: "Up",
  down: "Down",
  stale: "No report",
  unknown: "Waiting",
};

/** "every 30 s", "every minute". */
function every(seconds: number): string {
  return seconds === 60 ? "every minute" : `every ${seconds} s`;
}

/** "99.8%", "100%". */
function percent(share: number): string {
  const value = share * 100;
  return `${value >= 99.95 || value === 0 ? Math.round(value) : value.toFixed(1)}%`;
}

/**
 * One host's services, such as Attic: each one's state, what its unit and
 * its probe said, its last checks and its uptime.
 */
export function Services({ host, now }: ServicesProps) {
  return (
    <section className="services" aria-label={`Services of ${host.host}`}>
      {!host.fresh && (
        <p role="status" className="status error">
          No checks from {host.host} since {ago(host.last_seen, now)}: the states below are its last
          ones.
        </p>
      )}
      <ul>
        {host.services.map((service) => {
          const seen = describe(service);
          return (
            <li key={service.name} className="card service">
              <div className="line">
                <span
                  className={`dot ${service.status === "up" ? "up" : service.status === "down" ? "down" : ""}`}
                  aria-hidden="true"
                />
                <span className="grow">
                  <strong className="service-name">{service.name}</strong>
                  {service.unit && <span className="muted small"> {service.unit}</span>}
                </span>
                <span className={`pill ${service.status}`}>{LABELS[service.status]}</span>
              </div>
              <Heartbeat samples={service.recent} count={BEATS} />
              {service.status === "down" && service.error && (
                <p className="status error small">{service.error}</p>
              )}
              <p className="muted small service-meta">
                {[
                  seen,
                  service.uptime === null ? "" : `${percent(service.uptime)} up over 24 h`,
                  `checked ${every(host.interval_secs)}`,
                ]
                  .filter((part) => part !== "")
                  .join(" · ")}
              </p>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
