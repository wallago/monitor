import { type CSSProperties, useEffect, useState } from "react";
import { NetworkStatus } from "./components/NetworkStatus";
import { Resources } from "./components/Resources";
import { ServerSetting } from "./components/ServerSetting";
import { inNativeApp, savedServer, saveServer } from "./server";
import { useSwipe } from "./swipe";

/** The pages, in the order they sit side by side; `id` is their URL hash. */
const PAGES = [
  { id: "networks", label: "Networks" },
  { id: "resources", label: "Resources" },
] as const;

/** The page the URL's hash names, else the first. */
function pageFromHash(): number {
  const index = PAGES.findIndex((page) => `#${page.id}` === globalThis.location?.hash);
  return Math.max(0, index);
}

/**
 * The app: a header with a tab per page, the pages side by side (tap a tab or
 * swipe to move between them), and where the server is.
 */
export function App() {
  const [server, setServer] = useState(savedServer);
  const [index, setIndex] = useState(pageFromHash);
  // The native app has no server of its own: it shows the status once it knows one.
  const needsAddress = inNativeApp() && server === "";

  const go = (next: number) => {
    setIndex(next);
    const page = PAGES[next];
    if (page) {
      history.replaceState(null, "", `#${page.id}`);
    }
  };
  const swipe = useSwipe(PAGES.length, index, go);

  useEffect(() => {
    const follow = () => setIndex(pageFromHash());
    addEventListener("hashchange", follow);
    return () => removeEventListener("hashchange", follow);
  }, []);

  // Where the pages and the tab marker stand: the page, less how far a finger drags them.
  const position = index - swipe.progress;
  const dragging = swipe.drag !== null;
  const track: CSSProperties = {
    transform: `translateX(calc(${-index * 100}% + ${swipe.drag ?? 0}px))`,
  };
  const marker: CSSProperties = { transform: `translateX(${position * 100}%)` };

  return (
    <>
      <header>
        <h1>Monitor</h1>
        <div className="tabs" role="tablist" aria-label="Pages">
          <span className={dragging ? "marker dragging" : "marker"} style={marker} />
          {PAGES.map((page, i) => (
            <button
              key={page.id}
              id={`tab-${page.id}`}
              type="button"
              role="tab"
              aria-selected={i === index}
              aria-controls={`page-${page.id}`}
              onClick={() => go(i)}
            >
              {page.label}
            </button>
          ))}
        </div>
      </header>
      <main>
        {needsAddress ? (
          <p role="status" className="empty">
            Enter the server's address to see your networks.
          </p>
        ) : (
          <div className="pager" {...swipe.handlers}>
            <div className={dragging ? "track dragging" : "track"} style={track}>
              {PAGES.map((page, i) => {
                // A page off screen stays drawn, so a swipe shows it, but out of reach.
                const away = i !== index;
                return (
                  <section
                    key={page.id}
                    id={`page-${page.id}`}
                    role="tabpanel"
                    aria-labelledby={`tab-${page.id}`}
                    aria-hidden={away}
                    inert={away}
                    className={away ? "page away" : "page"}
                  >
                    {page.id === "networks" ? (
                      <NetworkStatus server={server} />
                    ) : (
                      <Resources server={server} active={!away || dragging} />
                    )}
                  </section>
                );
              })}
            </div>
          </div>
        )}
        <ServerSetting
          server={server}
          open={needsAddress}
          onSave={(address) => setServer(saveServer(address))}
        />
      </main>
    </>
  );
}
