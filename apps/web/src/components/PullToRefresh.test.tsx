import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { PullToRefresh } from "./PullToRefresh";

afterEach(() => {
  vi.useRealTimers();
});

/** A finger going from (x, y) to (x + dx, y + dy), then lifted. */
function drag(x: number, y: number, dx: number, dy: number) {
  fireEvent.touchStart(document, { touches: [{ clientX: x, clientY: y }] });
  for (let step = 1; step <= 4; step += 1) {
    fireEvent.touchMove(document, {
      touches: [{ clientX: x + (dx * step) / 4, clientY: y + (dy * step) / 4 }],
    });
  }
  fireEvent.touchEnd(document, { touches: [] });
}

test("refreshes on a long pull down from the top", async () => {
  const onRefresh = vi.fn().mockResolvedValue(undefined);
  render(
    <PullToRefresh onRefresh={onRefresh}>
      <p>page</p>
    </PullToRefresh>,
  );
  drag(200, 100, 0, 200);
  expect(onRefresh).toHaveBeenCalledTimes(1);
  expect(screen.getByText("Refreshing…")).toBeDefined();
  await waitFor(() => expect(screen.queryByText("Refreshing…")).toBeNull());
});

test("leaves a short pull, a scroll up and a sideways swipe alone", () => {
  const onRefresh = vi.fn().mockResolvedValue(undefined);
  render(
    <PullToRefresh onRefresh={onRefresh}>
      <p>page</p>
    </PullToRefresh>,
  );
  drag(200, 100, 0, 60);
  drag(200, 400, 0, -250);
  drag(300, 200, -200, 40);
  expect(onRefresh).not.toHaveBeenCalled();
});
