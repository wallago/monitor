import { afterEach, expect, test, vi } from "vitest";
import {
  describe as describeService,
  fetchServices,
  type HostServices,
  notUp,
  ownServices,
  type ServiceState,
  servicesOf,
} from "./services";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A service `name` in `status`. */
function service(name: string, status: ServiceState["status"]): ServiceState {
  return { name, status, recent: [], uptime: null };
}

const hosts: HostServices[] = [
  {
    host: "coral",
    own: true,
    fresh: true,
    last_seen: 1_000,
    interval_secs: 30,
    services: [service("attic", "up"), service("headscale", "down")],
  },
  { host: "Krill", own: false, fresh: false, last_seen: 10, interval_secs: 30, services: [] },
];

test("finds a host's services whatever its case, and only if it has some", () => {
  expect(servicesOf(hosts, "CORAL")?.host).toBe("coral");
  expect(servicesOf(hosts, "krill")).toBeUndefined();
  expect(ownServices(hosts)?.host).toBe("coral");
});

test("counts the services not up", () => {
  expect(hosts[0] && notUp(hosts[0])).toBe(1);
});

test("describes the unit and the probe", () => {
  expect(
    describeService({
      ...service("attic", "up"),
      unit_state: "active (running)",
      http_status: 200,
      latency_ms: 12,
    }),
  ).toBe("active (running) · HTTP 200 in 12 ms");
  expect(describeService(service("attic", "unknown"))).toBe("");
});

test("an older server without services gives an empty list", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 404 }));
  await expect(fetchServices()).resolves.toEqual([]);
});

test("asks the server it is given", async () => {
  const fetch = vi
    .fn()
    .mockResolvedValue({ ok: true, status: 200, json: () => Promise.resolve(hosts) });
  vi.stubGlobal("fetch", fetch);
  await expect(fetchServices(undefined, "https://monitor.example/")).resolves.toEqual(hosts);
  expect(fetch).toHaveBeenCalledWith("https://monitor.example/api/services", {});
});
