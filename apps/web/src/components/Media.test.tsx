import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { MediaHost } from "../media";
import type { HostServices, ServiceState } from "../services";
import { Media } from "./Media";

const now = 1_800_000_000;

const krill: MediaHost = {
  host: "krill",
  last_seen: now,
  fresh: true,
  playing: [
    {
      title: "Dune",
      device: "Living room TV",
      position_secs: 4320,
      length_secs: 9960,
      paused: false,
      transcoding: true,
      height: 1080,
    },
  ],
  downloads: [
    { title: "Severance S02E04", stage: "downloading", size: 200, done: 124, eta_secs: 720 },
    { title: "Magnet", stage: "queued", size: 0, done: 0, eta_secs: null },
    { title: "Flow", stage: "blocked", size: 200, done: 200, eta_secs: null },
  ],
  speed: 9_200_000,
  upcoming: [{ title: "The Brutalist", at: new Date(now * 1000).toISOString(), film: true }],
  requests: [{ title: "Shōgun, season 1", waiting: true }],
  drive: { path: "/data", total: 4e12, used: 2.1e12, films: 1.2e12, series: 0.8e12 },
  links: { jellyfin: "http://10.100.0.5:8096" },
  vpn: "proton-tunnel",
  checks: ["proton-natpmp"],
  errors: {},
};

/** krill's checks, the VPN's as `vpn`; `todo` isn't part of the stack. */
function services(vpn: "up" | "down"): HostServices[] {
  const check = (name: string, status: "up" | "down"): ServiceState => ({
    name,
    status,
    error: status === "down" ? "`proton-tunnel.service` is failed (failed)" : null,
    recent: [
      { t: now - 360, up: true, ms: null },
      { t: now - 330, up: status === "up", ms: null },
    ],
    uptime: 1,
  });
  return [
    {
      host: "krill",
      own: false,
      fresh: true,
      last_seen: now,
      interval_secs: 30,
      services: [
        check("jellyfin", "up"),
        check("proton-tunnel", vpn),
        check("proton-natpmp", "up"),
        check("todo", "down"),
      ],
    },
  ];
}

/** The page showing `media`. */
function show(media: MediaHost, vpn: "up" | "down" = "up") {
  render(
    <Media
      answer={{ access: "open", hosts: [media] }}
      services={services(vpn)}
      now={now}
      tried
      onKey={() => {}}
    />,
  );
}

test("shows what the stack is doing", () => {
  show(krill);
  expect(screen.getByText("3/3 services")).toBeDefined();
  const playing = screen.getByRole("region", { name: "Playing now" });
  expect(playing.textContent).toContain("1:12:00 of 2:46:00");
  expect(playing.textContent).toContain("Transcoding to 1080p");
  const downloads = screen.getByRole("region", { name: "Downloads" });
  expect(downloads.textContent).toContain("9.2 MB/s, VPN up");
  expect(downloads.textContent).toContain("62%");
  expect(downloads.textContent).toContain("12 min left");
  expect(downloads.textContent).toContain("Waiting to start");
  expect(downloads.textContent).toContain("Needs a manual import");
  const drive = screen.getByRole("region", { name: "Drive" });
  expect(drive.textContent).toContain("1.9 TB free");
  expect(drive.textContent).toContain("Other 100 GB");
  expect(screen.getByRole("region", { name: "Coming up" }).textContent).toContain("Today");
  expect(screen.getByRole("region", { name: "Requests" }).textContent).toContain("To approve");
  expect(screen.getByRole("link", { name: "Jellyfin" }).getAttribute("href")).toBe(
    "http://10.100.0.5:8096",
  );
  expect(screen.queryByRole("alert")).toBeNull();
});

test("says what a dead VPN stops", () => {
  show(krill, "down");
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("The VPN is down");
  expect(alert.textContent).toContain("Downloads have no network until it is back.");
  expect(alert.textContent).toContain("Last up 6 min ago.");
  expect(screen.getByText("VPN down")).toBeDefined();
  expect(screen.getByText("2/3 services")).toBeDefined();
});

test("names the app that didn't answer, and hides the ones not configured", () => {
  show({
    ...krill,
    playing: null,
    requests: null,
    drive: null,
    errors: { jellyfin: "refused the API key", drive: "/data isn't mounted" },
  });
  const playing = screen.getByRole("region", { name: "Playing now" });
  expect(within(playing).getByText("Jellyfin refused the API key.")).toBeDefined();
  expect(screen.getByText("/data isn't mounted.")).toBeDefined();
  expect(screen.queryByRole("region", { name: "Requests" })).toBeNull();
});

test("says when nothing is going on, and when the report is old", () => {
  show({ ...krill, playing: [], downloads: [], fresh: false, last_seen: now - 7200 });
  expect(screen.getByText("Nothing is playing.")).toBeDefined();
  expect(screen.getByText("Nothing is downloading.")).toBeDefined();
  expect(screen.getByRole("status").textContent).toContain("No report from krill since 2 h ago");
});

test("asks for the key, and says when it is wrong", () => {
  const onKey = vi.fn();
  const page = (tried: boolean) => (
    <Media answer={{ access: "locked" }} services={[]} now={now} tried={tried} onKey={onKey} />
  );
  const { rerender } = render(page(false));
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.change(screen.getByLabelText("Access key"), { target: { value: " abc " } });
  fireEvent.click(screen.getByRole("button", { name: "Show media" }));
  expect(onKey).toHaveBeenCalledWith("abc");
  rerender(page(true));
  expect(screen.getByRole("alert").textContent).toBe("The server refused this key.");
});
