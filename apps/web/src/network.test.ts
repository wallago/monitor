import { afterEach, expect, test, vi } from "vitest";
import { ago, fetchNetworkState } from "./network";

afterEach(() => {
  vi.unstubAllGlobals();
});

test.each([
  [null, "never"],
  [995, "just now"],
  [700, "5 min ago"],
  [1000 - 3 * 3600, "3 h ago"],
  [1000 - 2 * 86400, "2 d ago"],
  [2000, "just now"],
])("ago(%s) at 1000 is %s", (seconds, expected) => {
  expect(ago(seconds, 1000)).toBe(expected);
});

test("fetches the state relative to the page", async () => {
  const body = { personal: { peers: [] }, external: { nodes: [] } };
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(body)));
  vi.stubGlobal("fetch", fetch);
  await expect(fetchNetworkState()).resolves.toEqual(body);
  expect(fetch).toHaveBeenCalledWith("api/network", {});
});

test("fetches the state from a saved server", async () => {
  const fetch = vi.fn().mockResolvedValue(new Response("{}"));
  vi.stubGlobal("fetch", fetch);
  await fetchNetworkState(undefined, "http://10.100.0.1:3000/");
  expect(fetch).toHaveBeenCalledWith("http://10.100.0.1:3000/api/network", {});
});

test("rejects when the server fails", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("", { status: 502 })));
  await expect(fetchNetworkState()).rejects.toThrow("Server answered 502");
});
