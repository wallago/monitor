import { render, screen } from "@testing-library/react";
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
