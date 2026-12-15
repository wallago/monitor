import { type CSSProperties, type ReactNode, useState } from "react";
import { useSwipe } from "../swipe";

/** One page of {@link Pages}. */
export interface Page {
  /** Unique among the pages; names its tab and panel. */
  id: string;
  label: string;
  /** Draws the page; `active` says whether it is in view or being swiped into view. */
  render: (active: boolean) => ReactNode;
}

/** Props of {@link Pages}. */
interface PagesProps {
  /** Names the tab list, for screen readers. */
  label: string;
  pages: Page[];
}

/**
 * Pages side by side under a row of tabs: tap a tab or swipe to move between
 * them. The tab marker slides along, and follows a finger while it drags.
 */
export function Pages({ label, pages }: PagesProps) {
  const [index, setIndex] = useState(0);
  const swipe = useSwipe(pages.length, index, setIndex);

  // Where the pages and the tab marker stand: the page, less how far a finger drags them.
  const position = index - swipe.progress;
  const dragging = swipe.drag !== null;
  const track: CSSProperties = {
    transform: `translateX(calc(${-index * 100}% + ${swipe.drag ?? 0}px))`,
  };
  const marker: CSSProperties = {
    width: `calc((100% - 6px) / ${pages.length})`,
    transform: `translateX(${position * 100}%)`,
  };

  return (
    <>
      <div
        className="tabs"
        role="tablist"
        aria-label={label}
        style={{ gridTemplateColumns: `repeat(${pages.length}, 1fr)` }}
      >
        <span className={dragging ? "marker dragging" : "marker"} style={marker} />
        {pages.map((page, i) => (
          <button
            key={page.id}
            id={`tab-${page.id}`}
            type="button"
            role="tab"
            aria-selected={i === index}
            aria-controls={`page-${page.id}`}
            onClick={() => setIndex(i)}
          >
            {page.label}
          </button>
        ))}
      </div>
      <div className="pager" {...swipe.handlers}>
        <div className={dragging ? "track dragging" : "track"} style={track}>
          {pages.map((page, i) => {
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
                {page.render(!away || dragging)}
              </section>
            );
          })}
        </div>
      </div>
    </>
  );
}
