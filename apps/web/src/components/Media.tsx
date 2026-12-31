import { useState } from "react";
import { ago } from "../network";
import { describe, type HostServices, type ServiceState } from "../services";
import { Heartbeat } from "./Heartbeat";
import { Resources } from "./Resources";

// Older servers don't tag services by category. Match whole names and systemd units.
const mediaName =
  /(?:^|[^a-z0-9])(?:jellyfin|jellyseerr|plex(?:mediaserver)?|emby|navidrome|audiobookshelf|immich|qbittorrent|transmission|sabnzbd|sonarr|radarr|lidarr|readarr|bazarr|prowlarr|overseerr|seerr|tautulli)(?:[^a-z0-9]|$)/i;
function isMedia(service: ServiceState) {
  return mediaName.test(service.name) || mediaName.test(service.unit ?? "");
}

interface Props {
  hosts: HostServices[];
  server: string;
  now: number;
  checksState: "loading" | "ready" | "failed";
}

export function Media({ hosts, server, now, checksState }: Props) {
  const [selected, setSelected] = useState("");
  const choices = hosts.filter((h) => h.services.some(isMedia));
  const host = choices.find((h) => h.host === selected) ?? choices[0];
  if (checksState === "loading")
    return (
      <p role="status" className="empty">
        Loading media checks…
      </p>
    );
  if (!host)
    return (
      <section>
        <h2>Media</h2>
        <p role="status" className="card">
          {checksState === "failed"
            ? "Service checks unavailable. Pull down to retry."
            : "No media checks on this network. Configure a service check such as Jellyfin or qBittorrent on the server or agent."}
        </p>
      </section>
    );
  const services = host.services.filter(isMedia);
  const fresh = host.fresh && checksState === "ready";
  const up = services.filter((s) => s.status === "up").length;
  return (
    <section aria-label="Media">
      <div className="m-row media-heading">
        <h2 className="grow">Media</h2>
        {choices.length > 1 ? (
          <select
            aria-label="Media host"
            value={host.host}
            onChange={(e) => setSelected(e.target.value)}
          >
            {choices.map((h) => (
              <option key={h.host}>{h.host}</option>
            ))}
          </select>
        ) : (
          <strong>{host.host}</strong>
        )}
      </div>
      <div className="m-hero media-summary">
        <div>
          <span className="muted">Media services</span>
          <strong>{fresh ? `${up} / ${services.length}` : "—"}</strong>
          <span className={fresh && up === services.length ? "m-ok" : "m-warn"}>
            {fresh
              ? up === services.length
                ? "All operational"
                : `Checks needing attention · ${services.length - up}`
              : "Last known checks"}
          </span>
        </div>
      </div>
      <div className="m-list media-checks" key={host.host}>
        {services.map((s) => {
          const status = fresh ? s.status : "stale";
          return (
            <details key={s.name}>
              <summary>
                <span className="grow">
                  {s.name}
                  <small>{s.t == null ? "Awaiting check" : ago(s.t, now)}</small>
                </span>
                <span className={status === "up" ? "m-ok" : "m-warn"}>
                  {{ up: "Up", down: "Down", stale: "No report", unknown: "Waiting" }[status]}
                </span>
              </summary>
              <div className="media-history">
                <Heartbeat samples={s.recent} count={30} />
                <p>
                  {s.uptime === null
                    ? "Uptime unavailable"
                    : `${(100 * s.uptime).toFixed(1)}% uptime · 24 h`}
                </p>
                {describe(s) && <p>{describe(s)}</p>}
                {s.error && <p className="status error">{s.error}</p>}
              </div>
            </details>
          );
        })}
      </div>
      <h2>Host traffic</h2>
      <div className="m-hero">
        <Resources key={host.host} server={server} host={host.own ? null : host.host} networkOnly />
      </div>
    </section>
  );
}
