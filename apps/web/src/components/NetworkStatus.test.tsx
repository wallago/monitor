import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { type History, loadHistory } from "../history";
import type { NetworkState } from "../network";
import { NetworkStatus } from "./NetworkStatus";

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

/** Answers `/api/network` with `body` and `/api/history` with `history`. */
function serve(body: NetworkState, history: History = {}) {
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string) =>
      Promise.resolve(new Response(JSON.stringify(url.endsWith("api/history") ? history : body))),
    ),
  );
}

const now = Math.floor(Date.now() / 1000);

const state: NetworkState = {
  personal: {
    interface: "wg0",
    up: true,
    error: null,
    peers: [
      {
        name: "squid",
        public_key: "key-squid",
        endpoint: "1.2.3.4:51820",
        allowed_ips: ["10.100.0.2/32"],
        last_handshake: now - 30,
        connected: true,
      },
      {
        name: "sponge",
        public_key: "key-sponge",
        endpoint: null,
        allowed_ips: ["10.100.0.3/32"],
        last_handshake: null,
        connected: false,
      },
    ],
  },
  external: { up: false, error: "`headscale` failed: permission denied", nodes: [] },
};

test("lists each network and its devices", async () => {
  serve(state);
  render(<NetworkStatus />);

  const personal = await screen.findByRole("region", { name: "Personal network (wg0)" });
  expect(within(personal).getByText("1 of 2 online")).toBeDefined();
  const squid = within(personal).getByRole("button", { name: /squid/ });
  expect(squid.textContent).toContain("online");
  expect(squid.textContent).toContain("100%");
  const sponge = within(personal).getByRole("button", { name: /sponge/ });
  expect(sponge.textContent).toContain("offline");
  expect(sponge.textContent).toContain("0%");

  const external = screen.getByRole("region", { name: "External network (Headscale)" });
  expect(within(external).getByText("Down: `headscale` failed: permission denied")).toBeDefined();
});

test("shows the picked device's state and history", async () => {
  serve(state);
  render(<NetworkStatus />);

  fireEvent.click(await screen.findByRole("button", { name: /squid/ }));
  const detail = screen.getByRole("article", { name: "squid" });
  expect(within(detail).getByText("Up")).toBeDefined();
  expect(within(detail).getByText("Online")).toBeDefined();
  expect(within(detail).getByText("just now")).toBeDefined();
  expect(within(detail).getByRole("img", { name: "Last 1 checks: 1 up, 0 down" })).toBeDefined();

  fireEvent.click(within(detail).getByRole("button", { name: "‹ Devices" }));
  expect(screen.queryByRole("article")).toBeNull();
});

test("keeps each device's checks on this device", async () => {
  serve(state);
  render(<NetworkStatus />);
  await screen.findByRole("region", { name: "Personal network (wg0)" });
  await waitFor(() => expect(loadHistory()["personal:sponge"]?.[0]?.up).toBe(false));
});

test("shows the checks the server made while the app was closed", async () => {
  serve(state, {
    "personal:squid": [
      { t: now - 120, up: false, age: 400 },
      { t: now - 60, up: true, age: 10 },
    ],
  });
  render(<NetworkStatus />);

  fireEvent.click(await screen.findByRole("button", { name: /squid/ }));
  const detail = screen.getByRole("article", { name: "squid" });
  await waitFor(() =>
    expect(within(detail).getByRole("img", { name: "Last 3 checks: 2 up, 1 down" })).toBeDefined(),
  );
});

test("says when the server can't be reached", async () => {
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));
  render(<NetworkStatus />);
  expect((await screen.findByRole("status")).textContent).toBe("Server unreachable: offline");
});
