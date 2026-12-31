/** What the sidebar calls the media page when it is picked. */
export const MEDIA = "media";

/** A network as the sidebar lists it. */
export interface NetworkEntry {
  id: string;
  /** "Personal network". */
  name: string;
  /** What it runs on: "wg0", "Headscale". */
  short: string;
  /** What the folded sidebar shows, a few letters at most: "wg0", "HS". */
  rail: string;
  up: boolean;
  online: number;
  total: number;
}

/** The media page as the sidebar lists it. */
export interface MediaEntry {
  /** The machine it runs on, or "" while it isn't known. */
  host: string;
  /** Its checks: how many are up, of how many; none while they aren't known. */
  up: number;
  total: number;
}

/** Props of {@link NetworkSidebar}. */
interface NetworkSidebarProps {
  networks: NetworkEntry[];
  /** The media page, if an agent reports a media stack. */
  media?: MediaEntry | undefined;
  /** A network's id, or {@link MEDIA}. */
  selected: string;
  onSelect: (id: string) => void;
  /** Unfolded: names and counts. Folded: a narrow rail of short names. */
  open: boolean;
  onToggle: () => void;
}

/** The networks, to pick the one whose devices are listed, and the media page; folds into a narrow rail. */
export function NetworkSidebar({
  networks,
  media,
  selected,
  onSelect,
  open,
  onToggle,
}: NetworkSidebarProps) {
  return (
    <nav className={open ? "sidebar open" : "sidebar"} aria-label="Networks">
      <button
        type="button"
        className="fold"
        aria-expanded={open}
        aria-label={open ? "Fold the networks" : "Unfold the networks"}
        onClick={onToggle}
      >
        <svg className="chevron" viewBox="0 0 16 16" aria-hidden="true">
          <path d="M10 3 5 8l5 5" />
        </svg>
        {open && <span>Networks</span>}
      </button>
      <ul>
        {networks.map((network) => (
          <li key={network.id}>
            <button
              type="button"
              className={network.id === selected ? "network selected" : "network"}
              aria-current={network.id === selected ? "true" : undefined}
              title={open ? undefined : `${network.name} (${network.short})`}
              onClick={() => onSelect(network.id)}
            >
              <span className={network.up ? "dot up" : "dot down"} aria-hidden="true" />
              {open ? (
                <span className="grow">
                  <span className="network-name">{network.name}</span>
                  <span className="network-short">{network.short}</span>
                </span>
              ) : (
                <span className="network-short" aria-hidden="true">
                  {network.rail}
                </span>
              )}
              {open && network.up && (
                <span className="count">
                  {network.online}/{network.total}
                </span>
              )}
              {!open && <span className="sr-only">{`${network.name} (${network.short})`}</span>}
            </button>
          </li>
        ))}
      </ul>
      {media && (
        <div className="media-entry">
          <button
            type="button"
            className={selected === MEDIA ? "network selected" : "network"}
            aria-current={selected === MEDIA ? "true" : undefined}
            onClick={() => onSelect(MEDIA)}
          >
            <span
              className={`dot ${media.total === 0 ? "" : media.up < media.total ? "down" : "up"}`}
              aria-hidden="true"
            />
            {open ? (
              <span className="grow">
                <span className="network-name">Media</span>
                <span className="network-short">{media.host}</span>
              </span>
            ) : (
              <span className="network-short">Media</span>
            )}
            {open && media.total > 0 && (
              <span className="count">
                {media.up}/{media.total}
              </span>
            )}
          </button>
        </div>
      )}
    </nav>
  );
}
