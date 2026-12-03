import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { NetworkState } from "../network";
import { NetworkStatus } from "./NetworkStatus";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** Answers every fetch with `body`. */
function serve(body: NetworkState) {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify(body))));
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

test("shows each network and its devices", async () => {
  serve(state);
  render(<NetworkStatus />);

  const personal = await screen.findByRole("region", { name: "Personal network (wg0)" });
  expect(within(personal).getByText("1 of 2 online")).toBeDefined();
  expect(within(personal).getByText("squid").parentElement?.textContent).toContain("online");
  expect(within(personal).getByText("sponge").parentElement?.textContent).toContain(
    "last seen never",
  );

  const external = screen.getByRole("region", { name: "External network (Headscale)" });
  expect(within(external).getByText("Down: `headscale` failed: permission denied")).toBeDefined();
});

test("says when the server can't be reached", async () => {
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));
  render(<NetworkStatus />);
  expect((await screen.findByRole("status")).textContent).toBe("Server unreachable: offline");
});
