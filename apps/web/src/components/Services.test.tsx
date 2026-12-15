import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import type { HostServices } from "../services";
import { Services } from "./Services";

const coral: HostServices = {
  host: "coral",
  own: true,
  fresh: true,
  last_seen: 1_000,
  interval_secs: 30,
  services: [
    {
      name: "attic",
      status: "up",
      t: 1_000,
      unit: "atticd.service",
      unit_state: "active (running)",
      url: "http://127.0.0.1:5504/",
      http_status: 200,
      latency_ms: 12,
      error: null,
      recent: [
        { t: 970, up: false, ms: null },
        { t: 1_000, up: true, ms: 12 },
      ],
      uptime: 0.5,
    },
    {
      name: "headscale",
      status: "down",
      t: 1_000,
      unit: "headscale.service",
      unit_state: "failed (failed)",
      error: "`headscale.service` is failed (failed)",
      recent: [{ t: 1_000, up: false, ms: null }],
      uptime: 0,
    },
  ],
};

test("shows each service's state, what was seen and its last checks", () => {
  render(<Services host={coral} now={1_010} />);
  expect(screen.getByText("attic")).toBeDefined();
  expect(screen.getByText("Up")).toBeDefined();
  expect(
    screen.getByText(
      "active (running) · HTTP 200 in 12 ms · 50.0% up over 24 h · checked every 30 s",
    ),
  ).toBeDefined();
  expect(screen.getByRole("img", { name: "Last 2 checks: 1 up, 1 down" })).toBeDefined();
});

test("says why a service is down", () => {
  render(<Services host={coral} now={1_010} />);
  expect(screen.getByText("Down")).toBeDefined();
  expect(screen.getByText("`headscale.service` is failed (failed)")).toBeDefined();
});

test("warns when the host stopped reporting", () => {
  const quiet: HostServices = {
    ...coral,
    fresh: false,
    services: coral.services.map((service) => ({ ...service, status: "stale" })),
  };
  render(<Services host={quiet} now={1_000 + 7200} />);
  expect(screen.getByRole("status").textContent).toContain("No checks from coral since 2 h ago");
  expect(screen.getAllByText("No report")).toHaveLength(2);
});
