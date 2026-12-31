import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { type History, loadHistory } from "../history";
import type { NetworkState } from "../network";
import type { HostSummary, LiveState } from "../resources";
import type { HostServices } from "../services";
import { NetworkStatus } from "./NetworkStatus";

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

/**
 * Answers `/api/network` with `body`, `/api/history` with `history`,
 * `/api/resources/hosts` with `hosts`, a machine's resources with `live`,
 * and `/api/services` with `services`.
 */
function serve(
  body: NetworkState,
  history: History = {},
  hosts: HostSummary[] = [],
  live?: LiveState,
  services: HostServices[] = [],
) {
  const fetch = vi.fn((url: string) => {
    const answer = url.endsWith("api/history")
      ? history
      : url.endsWith("api/services")
        ? services
        : url.endsWith("api/resources/hosts")
          ? hosts
          : url.startsWith("api/resources")
            ? live
            : body;
    return Promise.resolve(new Response(JSON.stringify(answer)));
  });
  vi.stubGlobal("fetch", fetch);
  return fetch;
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

  expect(screen.queryByRole("region", { name: "External network (Headscale)" })).toBeNull();
});

test("lists the network picked in the sidebar, and remembers it", async () => {
  serve(state);
  const { unmount } = render(<NetworkStatus />);
  const sidebar = await screen.findByRole("navigation", { name: "Networks" });
  expect(within(sidebar).getByRole("button", { name: /Personal network/ })).toHaveProperty(
    "ariaCurrent",
    "true",
  );
  fireEvent.click(within(sidebar).getByRole("button", { name: /External network/ }));
  const external = screen.getByRole("region", { name: "External network (Headscale)" });
  expect(within(external).getByText("Down: `headscale` failed: permission denied")).toBeDefined();
  expect(screen.queryByRole("region", { name: "Personal network (wg0)" })).toBeNull();

  unmount();
  render(<NetworkStatus />);
  expect(await screen.findByRole("region", { name: "External network (Headscale)" })).toBeDefined();
});

test("folds the sidebar into a rail", async () => {
  serve(state);
  render(<NetworkStatus />);
  const fold = await screen.findByRole("button", { name: "Fold the networks" });
  expect(fold.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(fold);
  const unfold = screen.getByRole("button", { name: "Unfold the networks" });
  expect(unfold.getAttribute("aria-expanded")).toBe("false");
  expect(screen.getByRole("button", { name: /Personal network/ }).textContent).toContain("wg0");
  expect(localStorage.getItem("monitor.sidebar")).toBe("folded");
});

/** squid's agent, reporting to the server on coral. */
const hosts: HostSummary[] = [
  { host: "coral", own: true, online: true, last_seen: now, uptime_secs: 100, latest: null },
  { host: "Squid", own: false, online: true, last_seen: now, uptime_secs: 100, latest: null },
];

const squidLive: LiveState = {
  host: "Squid",
  online: true,
  last_seen: now,
  uptime_secs: 3 * 3600,
  interval_secs: 5,
  latest: null,
  live: [],
  mounts: [],
};

test("tags the devices whose resources are recorded", async () => {
  serve(state, {}, hosts);
  render(<NetworkStatus />);
  const squid = await screen.findByRole("button", { name: /squid/ });
  await waitFor(() => expect(within(squid).getByText("stats")).toBeDefined());
  const sponge = screen.getByRole("button", { name: /sponge/ });
  expect(within(sponge).queryByText("stats")).toBeNull();
});

test("shows a recorded device's resources a swipe away", async () => {
  const fetch = serve(state, {}, hosts, squidLive);
  render(<NetworkStatus />);
  const squid = await screen.findByRole("button", { name: /squid/ });
  await waitFor(() => expect(within(squid).getByText("stats")).toBeDefined());
  fireEvent.click(squid);
  const detail = screen.getByRole("article", { name: "squid" });
  expect(within(detail).getByRole("tab", { name: "Status", selected: true })).toBeDefined();
  expect(fetch).not.toHaveBeenCalledWith("api/resources?host=Squid", expect.anything());

  const pager = within(detail).getAllByRole("tabpanel", { hidden: true })[0]?.parentElement
    ?.parentElement;
  if (!pager) throw new Error("no pager");
  const touch = { pointerId: 1, pointerType: "touch" };
  fireEvent.pointerDown(pager, { ...touch, clientX: 300, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 200, clientY: 305 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 150, clientY: 305 });

  expect(within(detail).getByRole("tab", { name: "Resources", selected: true })).toBeDefined();
  expect(await within(detail).findByText("up 3 h 0 min")).toBeDefined();
  expect(fetch).toHaveBeenCalledWith("api/resources?host=Squid", expect.anything());
});

test("shows the server's own resources from its ping card", async () => {
  serve(state, {}, hosts, { ...squidLive, host: "coral" });
  render(<NetworkStatus />);
  fireEvent.click(await screen.findByRole("button", { name: /Server ping/ }));
  const detail = screen.getByRole("article", { name: "Server" });
  expect(await within(detail).findByRole("heading", { name: "coral" })).toBeDefined();
  // The name sits above the views, not in the tabs' row.
  const heading = within(detail).getByRole("heading", { name: "coral" });
  expect(heading.parentElement).toBe(detail);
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

test("fetches everything again on a pull to refresh", async () => {
  const fetch = serve(state, {}, hosts);
  render(<NetworkStatus />);
  await screen.findByRole("region", { name: "Personal network (wg0)" });
  const before = fetch.mock.calls.filter(([url]) => url === "api/network").length;
  fireEvent.touchStart(document, { touches: [{ clientX: 200, clientY: 100 }] });
  fireEvent.touchMove(document, { touches: [{ clientX: 200, clientY: 200 }] });
  fireEvent.touchMove(document, { touches: [{ clientX: 200, clientY: 300 }] });
  fireEvent.touchEnd(document, { touches: [] });
  await waitFor(() =>
    expect(fetch.mock.calls.filter(([url]) => url === "api/network").length).toBe(before + 1),
  );
  expect(fetch.mock.calls.filter(([url]) => url === "api/resources/hosts").length).toBe(2);
});

test("says when the server can't be reached", async () => {
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));
  render(<NetworkStatus />);
  expect((await screen.findByRole("status")).textContent).toBe("Server unreachable: offline");
});

test("shows a device's services and tags its card", async () => {
  const services: HostServices[] = [
    {
      host: "squid",
      own: false,
      fresh: true,
      last_seen: now,
      interval_secs: 30,
      services: [
        {
          name: "docker",
          status: "up",
          t: now,
          unit: "docker.service",
          unit_state: "active (running)",
          recent: [{ t: now, up: true, ms: null }],
          uptime: 1,
        },
        {
          name: "syncthing",
          status: "down",
          t: now,
          unit: "syncthing.service",
          unit_state: "failed (failed)",
          error: "`syncthing.service` is failed (failed)",
          recent: [{ t: now, up: false, ms: null }],
          uptime: 0,
        },
      ],
    },
  ];
  serve(state, {}, [], undefined, services);
  render(<NetworkStatus />);

  const squid = await screen.findByRole("button", { name: /squid/ });
  await waitFor(() => expect(squid.textContent).toContain("1/2 services"));
  fireEvent.click(squid);
  fireEvent.click(screen.getByRole("tab", { name: "Services" }));
  expect(screen.getByText("`syncthing.service` is failed (failed)")).toBeDefined();
});

test("tags the server ping card with the server's own services", async () => {
  const services: HostServices[] = [
    {
      host: "coral",
      own: true,
      fresh: true,
      last_seen: now,
      interval_secs: 30,
      services: [
        { name: "attic", status: "up", recent: [], uptime: 1 },
        { name: "nginx", status: "down", recent: [], uptime: 0 },
      ],
    },
  ];
  serve(state, {}, [], undefined, services);
  render(<NetworkStatus />);

  const card = await screen.findByRole("button", { name: /Server ping/ });
  await waitFor(() => expect(card.textContent).toContain("1/2 services"));
});

test("mobile navigation filters devices, opens details and remembers the network", async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: true,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
  serve(state, {}, hosts, { ...squidLive, host: "coral" });
  render(<NetworkStatus settings={<p>Server address</p>} />);
  expect(await screen.findByText("Network usage · coral")).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Devices" }));
  fireEvent.click(screen.getByRole("button", { name: "Offline" }));
  expect(screen.queryByRole("button", { name: /squid/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /sponge/ }));
  expect(screen.getByRole("article", { name: "sponge" })).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByText("Server address")).toBeDefined();
  fireEvent.change(screen.getByRole("combobox", { name: "Network" }), {
    target: { value: "external" },
  });
  expect(localStorage.getItem("monitor.network")).toBe("external");
  expect(screen.getByText(/permission denied/)).toBeDefined();
});

test("Media filters checks on the active network and requests the chosen host's traffic", async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: true,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
  const base: HostServices = {
    host: "coral",
    own: true,
    fresh: true,
    last_seen: now,
    interval_secs: 30,
    services: [
      { name: "Jellyfin", status: "up", recent: [], uptime: 1 },
      { name: "Atuin", status: "up", recent: [], uptime: 1 },
    ],
  };
  const fetch = serve(state, {}, hosts, squidLive, [
    base,
    {
      ...base,
      own: false,
      host: "Squid",
      fresh: false,
      services: [
        { name: "Downloads", unit: "qbittorrent-nox.service", status: "up", recent: [], uptime: 1 },
      ],
    },
  ]);
  render(<NetworkStatus />);
  fireEvent.click(await screen.findByRole("button", { name: "Media" }));
  const app = await screen.findByText("Jellyfin");
  expect(screen.getByRole("heading", { name: "Apps" })).toBeDefined();
  fireEvent.click(app);
  expect(app.closest("details")?.open).toBe(true);
  expect(await screen.findByText("No mounts reported.")).toBeDefined();
  expect(screen.queryByText("Atuin")).toBeNull();
  fireEvent.change(screen.getByLabelText("Media host"), { target: { value: "Squid" } });
  expect(screen.getByText("No report")).toBeDefined();
  expect(fetch).toHaveBeenCalledWith("api/resources?host=Squid", expect.anything());
  fireEvent.change(screen.getByLabelText("Network"), { target: { value: "external" } });
  expect(screen.queryByText("Downloads")).toBeNull();
  expect(screen.getByText("Jellyfin")).toBeDefined();
});
