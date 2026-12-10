import { type PointerEvent, useRef, useState } from "react";

/** How far a finger moves before it counts as a swipe or a scroll, in px. */
const SLOP = 10;
/** A quicker swipe than this, in ms, turns the page however short it is. */
const FLICK_MS = 300;
/** ...as long as it covers at least this, in px. */
const FLICK_PX = 30;
/** Share of the width a slow swipe has to cover to turn the page. */
const TURN = 0.2;

/** Where a touch started, and which way it was found to go. */
interface Touch {
  id: number;
  x: number;
  y: number;
  time: number;
  width: number;
  axis: "x" | "y" | null;
}

/** What {@link useSwipe} gives the pager. */
export interface Swipe {
  /** How far the pages are dragged, in px, or null when no finger holds them. */
  drag: number | null;
  /** How far the pages are dragged, as a share of their width. */
  progress: number;
  /** Handlers for the element the pages slide in. */
  handlers: {
    onPointerDown: (event: PointerEvent<HTMLElement>) => void;
    onPointerMove: (event: PointerEvent<HTMLElement>) => void;
    onPointerUp: (event: PointerEvent<HTMLElement>) => void;
    onPointerCancel: () => void;
  };
}

/**
 * Lets a finger drag `count` side-by-side pages: they follow it, and on
 * release turn to the next or previous one, or spring back after a short,
 * slow swipe. A vertical move is left to the page's scroll, and a touch that
 * starts on a chart is left to the chart.
 */
export function useSwipe(count: number, index: number, onChange: (index: number) => void): Swipe {
  const [drag, setDrag] = useState<number | null>(null);
  const [width, setWidth] = useState(0);
  const touch = useRef<Touch | null>(null);

  const onPointerDown = (event: PointerEvent<HTMLElement>) => {
    const target = event.target instanceof Element ? event.target : null;
    if (event.pointerType === "mouse" || target?.closest(".chart svg, input, textarea")) {
      return;
    }
    const measured = event.currentTarget.getBoundingClientRect().width;
    setWidth(measured);
    touch.current = {
      id: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      time: event.timeStamp,
      width: measured,
      axis: null,
    };
  };

  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    const start = touch.current;
    if (start === null || start.id !== event.pointerId) {
      return;
    }
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    if (start.axis === null) {
      if (Math.abs(dx) > SLOP && Math.abs(dx) > Math.abs(dy)) {
        start.axis = "x";
        event.currentTarget.setPointerCapture?.(event.pointerId);
      } else if (Math.abs(dy) > SLOP) {
        start.axis = "y";
      }
    }
    if (start.axis === "x") {
      // Past the first or last page, the pages give way slowly.
      const beyond = (index === 0 && dx > 0) || (index === count - 1 && dx < 0);
      setDrag(beyond ? dx / 3 : dx);
    }
  };

  const end = (event: PointerEvent<HTMLElement>) => {
    const start = touch.current;
    touch.current = null;
    if (start === null || start.id !== event.pointerId || start.axis !== "x") {
      return;
    }
    const dx = event.clientX - start.x;
    const flick = event.timeStamp - start.time < FLICK_MS && Math.abs(dx) > FLICK_PX;
    const far = Math.abs(dx) > (start.width > 0 ? start.width * TURN : FLICK_PX * 2);
    setDrag(null);
    if (flick || far) {
      const next = Math.min(count - 1, Math.max(0, index + (dx < 0 ? 1 : -1)));
      if (next !== index) {
        onChange(next);
      }
    }
  };

  return {
    drag,
    progress: drag === null || width === 0 ? 0 : drag / width,
    handlers: {
      onPointerDown,
      onPointerMove,
      onPointerUp: end,
      // The browser took the touch over, to scroll: the pages spring back.
      onPointerCancel: () => {
        touch.current = null;
        setDrag(null);
      },
    },
  };
}
