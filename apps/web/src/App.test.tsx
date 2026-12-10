import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { App } from "./App";

afterEach(() => {
  vi.unstubAllGlobals();
});

test("shows the project name as the heading", () => {
  // The server never answers: only the page shell is under test here.
  vi.stubGlobal("fetch", vi.fn().mockReturnValue(new Promise(() => {})));
  render(<App />);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Monitor");
  expect(screen.getByRole("status").textContent).toBe("Loading…");
});

test("asks the native app for the server's address first", () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  render(<App />);
  expect(screen.getByRole("status").textContent).toBe(
    "Enter the server's address to see your networks.",
  );
  expect(fetch).not.toHaveBeenCalled();
});

/** The tab that is picked. */
function picked(): string | null {
  return screen.getByRole("tab", { selected: true }).textContent;
}

test("moves between pages with the tabs", () => {
  vi.stubGlobal("fetch", vi.fn().mockReturnValue(new Promise(() => {})));
  render(<App />);
  expect(picked()).toBe("Networks");
  fireEvent.click(screen.getByRole("tab", { name: "Resources" }));
  expect(picked()).toBe("Resources");
  expect(location.hash).toBe("#resources");
  fireEvent.click(screen.getByRole("tab", { name: "Networks" }));
  expect(picked()).toBe("Networks");
});

test("moves between pages with a swipe, not a scroll", () => {
  vi.stubGlobal("fetch", vi.fn().mockReturnValue(new Promise(() => {})));
  render(<App />);
  const pager = screen.getByRole("tabpanel").parentElement?.parentElement;
  if (!pager) throw new Error("no pager");
  const touch = { pointerId: 1, pointerType: "touch" };

  // Up the page: a scroll.
  fireEvent.pointerDown(pager, { ...touch, clientX: 200, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 190, clientY: 100 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 190, clientY: 100 });
  expect(picked()).toBe("Networks");

  // To the left: the next page.
  fireEvent.pointerDown(pager, { ...touch, clientX: 300, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 200, clientY: 305 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 150, clientY: 305 });
  expect(picked()).toBe("Resources");

  // Back to the right.
  fireEvent.pointerDown(pager, { ...touch, clientX: 100, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 200, clientY: 300 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 250, clientY: 300 });
  expect(picked()).toBe("Networks");
});
