import {
  type CSSProperties,
  createContext,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";

/** Counts the pulls to refresh: a fetch that lists it in its effect's dependencies runs again on each. */
export const RefreshContext = createContext(0);

/** How far, in px, the spinner has to be pulled to refresh on release. */
const THRESHOLD = 72;
/** The furthest the spinner goes, in px, however far the finger does. */
const MAX = 110;
/** How long the spinner turns at least, in ms, so a quick answer still shows. */
const MIN_SPIN_MS = 500;

/** Props of {@link PullToRefresh}. */
interface PullToRefreshProps {
  /** Fetches everything again; the spinner turns until it settles. */
  onRefresh: () => Promise<unknown>;
  children: ReactNode;
}

/** Where a touch started, and whether it was found to pull the page down. */
interface Start {
  x: number;
  y: number;
  pulling: boolean | null;
}

/**
 * Pull down from the top of the page to refresh, as phone apps do: a spinner
 * follows the finger, and past a point, letting go refreshes. A sideways
 * swipe or a scroll is left alone.
 */
export function PullToRefresh({ onRefresh, children }: PullToRefreshProps) {
  const [pull, setPull] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const start = useRef<Start | null>(null);
  // The latest values, for the listeners added once.
  const latest = useRef({ pull, refreshing, onRefresh });
  latest.current = { pull, refreshing, onRefresh };

  useEffect(() => {
    const onStart = (event: TouchEvent) => {
      const touch = event.touches[0];
      const atTop = (document.scrollingElement?.scrollTop ?? 0) <= 0;
      start.current =
        touch && event.touches.length === 1 && atTop && !latest.current.refreshing
          ? { x: touch.clientX, y: touch.clientY, pulling: null }
          : null;
    };
    const onMove = (event: TouchEvent) => {
      const from = start.current;
      const touch = event.touches[0];
      if (from === null || touch === undefined) {
        return;
      }
      const dx = touch.clientX - from.x;
      const dy = touch.clientY - from.y;
      if (from.pulling === null && (Math.abs(dx) > 10 || Math.abs(dy) > 10)) {
        from.pulling = dy > 0 && dy > Math.abs(dx);
      }
      if (from.pulling) {
        // The further it goes, the harder it pulls.
        setPull(Math.min(MAX, dy * 0.5));
      }
    };
    const onEnd = () => {
      const pulled = start.current?.pulling ? latest.current.pull : 0;
      start.current = null;
      setPull(0);
      if (pulled >= THRESHOLD) {
        setRefreshing(true);
        const spun = new Promise((resolve) => setTimeout(resolve, MIN_SPIN_MS));
        Promise.allSettled([latest.current.onRefresh(), spun]).then(() => setRefreshing(false));
      }
    };
    document.addEventListener("touchstart", onStart, { passive: true });
    document.addEventListener("touchmove", onMove, { passive: true });
    document.addEventListener("touchend", onEnd);
    document.addEventListener("touchcancel", onEnd);
    return () => {
      document.removeEventListener("touchstart", onStart);
      document.removeEventListener("touchmove", onMove);
      document.removeEventListener("touchend", onEnd);
      document.removeEventListener("touchcancel", onEnd);
    };
  }, []);

  const shown = refreshing ? THRESHOLD : pull;
  const ready = pull >= THRESHOLD;
  const spinner: CSSProperties = {
    transform: `translateY(${shown}px) rotate(${refreshing ? 0 : (pull / THRESHOLD) * 270}deg)`,
    opacity: refreshing ? 1 : Math.min(1, pull / THRESHOLD),
  };
  const classes = [
    "pull",
    refreshing ? "refreshing" : "",
    pull > 0 ? "dragging" : "",
    ready ? "ready" : "",
  ];

  return (
    <>
      <div className={classes.filter(Boolean).join(" ")} style={spinner} aria-hidden="true">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M20 12a8 8 0 1 1-2.34-5.66M20 4v4h-4" />
        </svg>
      </div>
      <span className="sr-only" aria-live="polite">
        {refreshing ? "Refreshing…" : ""}
      </span>
      {children}
    </>
  );
}
