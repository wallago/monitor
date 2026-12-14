import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { HostSummary, LiveState, Metrics } from "../resources";
import { Resources } from "./Resources";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** Metrics with every value unknown, then `values`. */
function metrics(values: Partial<Metrics>): Metrics {
  return {
    cpu_pct: null,
    load1: null,
    cpu_freq_mhz: null,
    cpu_temp_c: null,
    nvme_temp_c: null,
    gpu_pct: null,
    gpu_freq_mhz: null,
    package_w: null,
    gpu_w: null,
    mem_used: null,
    mem_total: null,
    swap_used: null,
    disk_read_bps: null,
    disk_write_bps: null,
    net_rx_bps: null,
    net_tx_bps: null,
    ...values,
  };
}

const latest = {
  t: 1_000,
  ...metrics({
    cpu_pct: 14,
    gpu_pct: 3,
    mem_used: 6_500_000_000,
    mem_total: 16_000_000_000,
    package_w: 9.2,
    cpu_temp_c: 78,
  }),
};

const state: LiveState = {
  host: "coral",
  online: true,
  last_seen: 1_000,
  uptime_secs: 12 * 86400 + 4 * 3600,
  interval_secs: 5,
  latest,
  live: [{ ...latest, t: 995 }, latest],
  mounts: [{ path: "/", used: 229_000_000_000, total: 476_000_000_000 }],
};

/** A fetch answering JSON by path: `hosts` for the list, `squid` for its state, else `body`. */
function answering(body: unknown, hosts: HostSummary[] = [], squid?: LiveState) {
  return vi.fn().mockImplementation((url: string) => {
    const answer = url.startsWith("api/resources/hosts")
      ? hosts
      : url.includes("host=squid") && squid
        ? squid
        : body;
    return Promise.resolve({ ok: true, json: () => Promise.resolve(answer) });
  });
}

/** coral, and squid off for the last two hours. */
const twoHosts: HostSummary[] = [
  {
    host: "coral",
    own: true,
    online: true,
    last_seen: 1_000,
    uptime_secs: 100,
    latest,
  },
  {
    host: "squid",
    own: false,
    online: false,
    last_seen: Date.now() / 1000 - 2 * 3600,
    uptime_secs: 50,
    latest: null,
  },
];

test("shows the machine's latest values", async () => {
  vi.stubGlobal("fetch", answering(state));
  render(<Resources />);
  expect(await screen.findByRole("heading", { name: "coral" })).toBeDefined();
  expect(screen.getAllByText("up 12 d 4 h").length).toBe(2);
  expect(screen.getAllByText("14%").length).toBeGreaterThan(0);
  expect(screen.getByText("6.5 GB / 16 GB")).toBeDefined();
  expect(screen.getByText("9.2 W")).toBeDefined();
  expect(screen.getByText("78 °C").className).toBe("warn");
  expect(screen.getByText("229 GB / 476 GB")).toBeDefined();
});

test("asks the server for the range picked", async () => {
  const fetch = answering(state);
  vi.stubGlobal("fetch", fetch);
  render(<Resources />);
  fireEvent.click(await screen.findByRole("button", { name: "24 h" }));
  expect(screen.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true");
  expect(fetch).toHaveBeenCalledWith("api/resources/history?range=24h", expect.anything());
});

test("says when the server can't be reached", async () => {
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));
  render(<Resources />);
  expect((await screen.findByRole("status")).textContent).toBe("Server unreachable: offline");
});

test("waits while off screen", () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  render(<Resources active={false} />);
  expect(fetch).not.toHaveBeenCalled();
});

test("lists every machine and shows the one picked", async () => {
  const squid: LiveState = {
    ...state,
    host: "squid",
    online: false,
    last_seen: Date.now() / 1000 - 2 * 3600,
  };
  const fetch = answering(state, twoHosts, squid);
  vi.stubGlobal("fetch", fetch);
  render(<Resources />);
  expect(await screen.findByText("1 of 2 online")).toBeDefined();
  const coral = screen.getByRole("button", { name: /coral/ });
  expect(coral.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: /squid/ }));
  expect(await screen.findByRole("heading", { name: "squid" })).toBeDefined();
  expect(screen.getByText("Offline, last seen 2 h ago")).toBeDefined();
  expect(fetch).toHaveBeenCalledWith("api/resources?host=squid", expect.anything());
  fireEvent.click(screen.getByRole("button", { name: "7 d" }));
  expect(fetch).toHaveBeenCalledWith(
    "api/resources/history?range=7d&host=squid",
    expect.anything(),
  );
});
