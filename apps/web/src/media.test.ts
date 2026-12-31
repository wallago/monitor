import { afterEach, expect, test, vi } from "vitest";
import { appName, clock, day, fetchMedia, size, timeLeft } from "./media";

afterEach(() => {
  vi.unstubAllGlobals();
});

test("sends the key, and only when there is one", async () => {
  const fetch = vi.fn((_url: string, _init?: RequestInit) => Promise.resolve(new Response("[]")));
  vi.stubGlobal("fetch", fetch);
  expect(await fetchMedia("abc", undefined, "https://monitor.lan")).toEqual({
    access: "open",
    hosts: [],
  });
  expect(fetch).toHaveBeenLastCalledWith("https://monitor.lan/api/media", {
    headers: { authorization: "Bearer abc" },
  });
  await fetchMedia("");
  expect(fetch).toHaveBeenLastCalledWith("api/media", {});
});

test.each([
  [404, "none"],
  [401, "locked"],
  [403, "closed"],
])("answers %i as %s", async (status, access) => {
  vi.stubGlobal("fetch", () => Promise.resolve(new Response(null, { status })));
  expect(await fetchMedia("abc")).toEqual({ access });
});

test("a server that fails is an error, not an empty page", async () => {
  vi.stubGlobal("fetch", () => Promise.resolve(new Response(null, { status: 502 })));
  await expect(fetchMedia("abc")).rejects.toThrow("Server answered 502");
});

test("writes sizes, times and days", () => {
  expect(size(1_900_000_000_000)).toBe("1.9 TB");
  expect(size(14_800_000_000)).toBe("15 GB");
  expect(size(999_700)).toBe("1.0 MB");
  expect(size(0)).toBe("0 B");
  expect(clock(4325)).toBe("1:12:05");
  expect(clock(130)).toBe("2:10");
  expect(timeLeft(20)).toBe("1 min left");
  expect(timeLeft(7500)).toBe("2 h 5 min left");
  expect(timeLeft(260_000)).toBe("3 d left");
  const now = new Date(2026, 11, 31, 12);
  expect(day(new Date(2026, 11, 31, 23).toISOString(), now)).toBe("Today");
  expect(day(new Date(2027, 0, 1, 1).toISOString(), now)).toBe("Tomorrow");
  expect(day(new Date(2027, 0, 3, 12).toISOString(), now)).toBe("Sun 3 Jan");
  expect(appName("qbittorrent")).toBe("qBittorrent");
  expect(appName("jellyfin")).toBe("Jellyfin");
});
