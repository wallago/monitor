import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { LiveState, Metrics } from "../resources";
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

/** A fetch answering `body` as JSON. */
function answering(body: unknown) {
  return vi.fn().mockResolvedValue({ ok: true, json: () => Promise.resolve(body) });
}

test("shows the machine's latest values", async () => {
  vi.stubGlobal("fetch", answering(state));
  render(<Resources />);
  expect(await screen.findByText("up 12 d 4 h")).toBeDefined();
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

test("shows the host it is given", async () => {
  const squid: LiveState = {
    ...state,
    host: "squid",
    online: false,
    last_seen: Date.now() / 1000 - 2 * 3600,
  };
  const fetch = answering(squid);
  vi.stubGlobal("fetch", fetch);
  render(<Resources host="squid" />);
  expect(await screen.findByText("Offline, last seen 2 h ago")).toBeDefined();
  expect(screen.queryByRole("heading", { name: "squid" })).toBeNull();
  expect(fetch).toHaveBeenCalledWith("api/resources?host=squid", expect.anything());
  fireEvent.click(screen.getByRole("button", { name: "7 d" }));
  expect(fetch).toHaveBeenCalledWith(
    "api/resources/history?range=7d&host=squid",
    expect.anything(),
  );
});

test("overview displays server receive and send rates in bytes per second", async () => {
  vi.stubGlobal(
    "fetch",
    answering({ ...state, latest: { ...latest, net_rx_bps: 2500000, net_tx_bps: 8000 } }),
  );
  render(<Resources summary="network" />);
  expect(await screen.findByText("2.5 MB/s")).toBeDefined();
  expect(screen.getByText("8 kB/s")).toBeDefined();
  expect(screen.queryByText("CPU and GPU")).toBeNull();
});

test("media prioritizes /data and lets the user inspect another mount", async () => {
  vi.stubGlobal(
    "fetch",
    answering({
      ...state,
      mounts: [...state.mounts, { path: "/data", used: 2.1e12, total: 4e12 }],
    }),
  );
  render(<Resources summary="media" />);
  expect(await screen.findByText("1.9 TB free")).toBeDefined();
  expect(screen.getByText("2.1 TB used")).toBeDefined();
  fireEvent.change(screen.getByLabelText("Drive path"), { target: { value: "/" } });
  expect(screen.getByText("247 GB free")).toBeDefined();
});
test("media hides stale drive capacity", async () => {
  vi.stubGlobal("fetch", answering({ ...state, online: false }));
  render(<Resources summary="media" />);
  expect(await screen.findByText("Drive status unavailable")).toBeDefined();
  expect(screen.queryByText("247 GB free")).toBeNull();
});
