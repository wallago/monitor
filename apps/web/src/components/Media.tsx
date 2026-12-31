import { type FormEvent, type ReactNode, useState } from "react";
import {
  appName,
  clock,
  type Download,
  type Drive,
  day,
  type MediaAnswer,
  type MediaHost,
  mediaServices,
  type Playing,
  type Stage,
  size,
  timeLeft,
} from "../media";
import { ago } from "../network";
import type { HostServices, ServiceState } from "../services";

/** Props of {@link Media}. */
interface MediaProps {
  answer: MediaAnswer;
  /** Every host's services, to tell which of the stack's are up. */
  services: HostServices[];
  now: number;
  /** Whether a key was already given: then `locked` means it is wrong. */
  tried: boolean;
  /** Called with the key the user types. */
  onKey: (key: string) => void;
}

/** What each stage but `downloading` says. */
const STAGES: Record<Exclude<Stage, "downloading">, string> = {
  queued: "Waiting to start",
  stalled: "Stalled",
  paused: "Paused",
  importing: "Moving to the library",
  blocked: "Needs a manual import",
  failed: "Failed",
};

/** What the media stack is doing: read-only, its apps a link away. */
export function Media({ answer, services, now, tried, onKey }: MediaProps) {
  return (
    <section className="media" aria-label="Media">
      {answer.access === "open" ? (
        answer.hosts.map((host) => (
          <Stack key={host.host} media={host} services={services} now={now} />
        ))
      ) : (
        <>
          <h2 className="detail-title">Media</h2>
          {answer.access === "locked" && <KeyForm tried={tried} onKey={onKey} />}
          {answer.access === "closed" && (
            <p role="status" className="status">
              The server has no access key set, so it shows no media: set{" "}
              <code>[media] access</code> in its config.
            </p>
          )}
          {answer.access === "none" && (
            <p role="status" className="empty">
              No agent reports a media stack.
            </p>
          )}
        </>
      )}
    </section>
  );
}

/** Asks for the key, once per device. */
function KeyForm({ tried, onKey }: { tried: boolean; onKey: (key: string) => void }) {
  const [key, setKey] = useState("");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onKey(key.trim());
  };
  return (
    <form className="card media-key" onSubmit={submit}>
      <label>
        Access key
        <input
          type="password"
          autoComplete="current-password"
          required
          value={key}
          onChange={(event) => setKey(event.target.value)}
        />
      </label>
      {tried && (
        <p role="alert" className="status error">
          The server refused this key.
        </p>
      )}
      <div className="buttons">
        <span className="muted small grow">Saved on this device.</span>
        <button type="submit" className="primary">
          Show media
        </button>
      </div>
    </form>
  );
}

/** One machine's media stack. */
function Stack({
  media,
  services,
  now,
}: {
  media: MediaHost;
  services: HostServices[];
  now: number;
}) {
  const checks = mediaServices(media, services);
  const up = checks.filter((check) => check.status === "up").length;
  const down = checks.filter((check) => check.status === "down");
  const vpn = checks.find((check) => check.name === media.vpn);
  const { playing, downloads, upcoming, requests, drive, errors } = media;
  const apps = Object.entries(media.links);

  return (
    <article aria-label={`Media on ${media.host}`}>
      <div className="media-top">
        <div className="grow">
          <h2 className="detail-title">Media</h2>
          <p className="address">{media.host}</p>
        </div>
        {checks.length > 0 && (
          <span className={up < checks.length ? "services-tag down" : "services-tag"}>
            {up}/{checks.length} services
          </span>
        )}
      </div>
      {!media.fresh && (
        <p role="status" className="status error">
          No report from {media.host} since {ago(media.last_seen, now)}: below is its last one.
        </p>
      )}
      <div className="media-grid">
        <div className="media-column">
          {down.map((check) => (
            <DownCard key={check.name} check={check} vpn={check === vpn} now={now} />
          ))}
          <Card title="Playing now" shown={playing !== null} errors={errors} apps={["jellyfin"]}>
            {playing?.length === 0 && <p className="muted small">Nothing is playing.</p>}
            <ul className="rows playing">
              {playing?.map((item) => (
                <PlayingRow key={`${item.device} ${item.title}`} item={item} />
              ))}
            </ul>
          </Card>
          <Card
            title="Downloads"
            aside={downloadsAside(media.speed, vpn)}
            shown={downloads !== null}
            errors={errors}
            apps={["qbittorrent"]}
          >
            {downloads?.length === 0 && <p className="muted small">Nothing is downloading.</p>}
            <ul className="rows">
              {downloads?.map((download, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: two downloads can share a title, and rows hold no state.
                <DownloadRow key={`${index} ${download.title}`} download={download} />
              ))}
            </ul>
          </Card>
          {apps.length > 0 && (
            <div className="card media-apps">
              <h3>Apps</h3>
              <ul className="apps">
                {apps.map(([name, url]) => {
                  const status = checks.find((check) => check.name === name)?.status;
                  return (
                    <li key={name}>
                      <a href={url} target="_blank" rel="noreferrer">
                        <span
                          className={`dot ${status === "up" ? "up" : status === "down" ? "down" : ""}`}
                          aria-hidden="true"
                        />
                        {appName(name)}
                        {status === "down" && <span className="sr-only"> (down)</span>}
                      </a>
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
        </div>
        <div className="media-column">
          <Card
            title="Drive"
            {...(drive ? { aside: drive.path } : {})}
            shown={drive !== null}
            errors={errors}
            apps={["drive"]}
          >
            {drive && <DriveSpace drive={drive} />}
          </Card>
          <Card
            title="Coming up"
            shown={upcoming !== null}
            errors={errors}
            apps={["radarr", "sonarr"]}
          >
            {upcoming?.length === 0 && (
              <p className="muted small">Nothing in the next two weeks.</p>
            )}
            <ul className="rows">
              {upcoming?.map((release) => (
                <li key={`${release.at} ${release.title}`} className="row">
                  <span className="when">{day(release.at, new Date(now * 1000))}</span>
                  <strong className="grow">{release.title}</strong>
                  {release.film && <span className="muted small">Film</span>}
                </li>
              ))}
            </ul>
          </Card>
          <Card title="Requests" shown={requests !== null} errors={errors} apps={["seerr"]}>
            {requests?.length === 0 && <p className="muted small">No open requests.</p>}
            <ul className="rows">
              {requests?.map((request, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: two people can ask for the same title, and rows hold no state.
                <li key={`${index} ${request.title}`} className="row">
                  <strong className="grow">{request.title}</strong>
                  {request.waiting ? (
                    <span className="status">To approve</span>
                  ) : (
                    <span className="muted small">On its way</span>
                  )}
                </li>
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </article>
  );
}

/** Props of {@link Card}. */
interface CardProps {
  title: string;
  /** Said at the right of the title. */
  aside?: ReactNode;
  /** Whether there is anything to show; an app's error shows the card too. */
  shown: boolean;
  errors: Record<string, string>;
  /** The apps the section comes from, as `errors` names them. */
  apps: string[];
  children: ReactNode;
}

/** A section, with why its apps didn't answer if they didn't. */
function Card({ title, aside, shown, errors, apps, children }: CardProps) {
  const failed = apps.flatMap((app) => {
    const why = errors[app];
    return why === undefined ? [] : [{ app, why }];
  });
  if (!shown && failed.length === 0) {
    return null;
  }
  return (
    <section className="card" aria-label={title}>
      <h3>
        {title}
        {aside && <span className="aside">{aside}</span>}
      </h3>
      {failed.map(({ app, why }) => (
        <p key={app} className="status error">
          {app === "drive" ? why : `${appName(app)} ${why}`}.
        </p>
      ))}
      {shown && children}
    </section>
  );
}

/** "9.2 MB/s, VPN up". */
function downloadsAside(speed: number | null, vpn: ServiceState | undefined): ReactNode {
  const parts: string[] = [];
  if (speed !== null) {
    parts.push(`${size(speed)}/s`);
  }
  if (vpn?.status === "up") {
    parts.push("VPN up");
  }
  return vpn?.status === "down" ? <span className="status error">VPN down</span> : parts.join(", ");
}

/** A check that fails, and what it stops. */
function DownCard({ check, vpn, now }: { check: ServiceState; vpn: boolean; now: number }) {
  const lastUp = check.recent.filter((sample) => sample.up).at(-1);
  return (
    <div className="card media-down" role="alert">
      <strong>{vpn ? "The VPN is down" : `${appName(check.name)} is down`}</strong>
      <p className="small">
        {vpn && "Downloads have no network until it is back. "}
        {check.error && `${check.error}. `}
        {lastUp && `Last up ${ago(lastUp.t, now)}.`}
      </p>
    </div>
  );
}

/** How far `done` is into `total`, as a bar. */
function Progress({ label, done, total }: { label: string; done: number; total: number }) {
  const percent = total > 0 ? Math.min(100, Math.floor((done / total) * 100)) : 0;
  return (
    <span
      className="bar"
      role="progressbar"
      aria-label={label}
      aria-valuenow={percent}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <i style={{ width: `${percent}%` }} />
    </span>
  );
}

/** Something being watched: how far in, where, and whether it is converted. */
function PlayingRow({ item }: { item: Playing }) {
  const { title, device, position_secs: position, length_secs: length } = item;
  return (
    <li>
      <div className="row">
        <strong className="grow">{title}</strong>
        {position !== null && length !== null && (
          <span className="muted small end">
            {clock(position)} of {clock(length)}
          </span>
        )}
      </div>
      {position !== null && length !== null && (
        <Progress label={title} done={position} total={length} />
      )}
      <div className="row small">
        <span className="muted grow">
          {[device, item.paused ? "paused" : null].filter(Boolean).join(", ")}
        </span>
        {item.transcoding && (
          <span className="converting">
            Transcoding{item.height === null ? "" : ` to ${item.height}p`}
          </span>
        )}
      </div>
    </li>
  );
}

/** A download: how far along it is, or what it waits for. */
function DownloadRow({ download }: { download: Download }) {
  const { title, stage, size: total, done, eta_secs: eta } = download;
  const finished = stage === "importing" || stage === "blocked";
  const says =
    stage === "downloading" ? (eta === null ? "Downloading" : timeLeft(eta)) : STAGES[stage];
  const tone =
    stage === "importing" ? "good" : stage === "blocked" || stage === "failed" ? "warn" : "";
  if (finished) {
    return (
      <li className="row">
        <strong className="grow">{title}</strong>
        <span className={`small ${tone}`}>{says}</span>
      </li>
    );
  }
  return (
    <li className={stage === "downloading" ? "" : "idle"}>
      <div className="row">
        <strong className="grow">{title}</strong>
        {total > 0 && <span className="end">{Math.floor((done / total) * 100)}%</span>}
      </div>
      <Progress label={title} done={done} total={total} />
      <div className="row small muted">
        <span className="grow">{total > 0 && `${size(done)} of ${size(total)}`}</span>
        <span className={tone}>{says}</span>
      </div>
    </li>
  );
}

/** The drive's free space, and what takes the rest. */
function DriveSpace({ drive }: { drive: Drive }) {
  const known = (drive.films ?? 0) + (drive.series ?? 0);
  const parts = [
    { name: "Films", kind: "films", bytes: drive.films },
    { name: "Series", kind: "series", bytes: drive.series },
    { name: "Other", kind: "other", bytes: Math.max(0, drive.used - known) },
  ].flatMap(({ name, kind, bytes }) => (bytes === null ? [] : [{ name, kind, bytes }]));
  return (
    <>
      <div className="row">
        <strong className="free grow">{size(drive.total - drive.used)} free</strong>
        <span className="muted small">of {size(drive.total)}</span>
      </div>
      <div className="drive" aria-hidden="true">
        {parts.map(({ kind, bytes }) => (
          <i key={kind} className={kind} style={{ width: `${(bytes / drive.total) * 100}%` }} />
        ))}
      </div>
      <ul className="drive-keys">
        {parts.map(({ name, kind, bytes }) => (
          <li key={kind}>
            <i className={`swatch ${kind}`} aria-hidden="true" />
            {name} {size(bytes)}
          </li>
        ))}
      </ul>
    </>
  );
}
