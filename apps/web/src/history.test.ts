import { expect, test } from "vitest";
import {
  formatUptime,
  type History,
  KEEP_SECONDS,
  loadHistory,
  merge,
  parseServerHistory,
  record,
  SAMPLE_SECONDS,
  saveHistory,
  uptime,
} from "./history";

/** A `localStorage` stand-in. */
function memory(initial: Record<string, string> = {}) {
  const items = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => {
      items.set(key, value);
    },
  };
}

const squid = { id: "personal:squid", online: true, lastSeen: 990 };

test("keeps at most one check per device per sampling interval", () => {
  let history: History = {};
  history = record(history, [squid], 1000);
  history = record(history, [squid], 1000 + SAMPLE_SECONDS - 1);
  history = record(history, [{ ...squid, online: false }], 1000 + SAMPLE_SECONDS);
  expect(history["personal:squid"]).toEqual([
    { t: 1000, up: true, age: 10 },
    { t: 1000 + SAMPLE_SECONDS, up: false, age: 10 + SAMPLE_SECONDS },
  ]);
});

test("forgets checks older than a day, and devices with none left", () => {
  const history = record({}, [squid, { id: "external:gone", online: true, lastSeen: null }], 1000);
  const later = record(history, [squid], 1000 + KEEP_SECONDS);
  expect(later["personal:squid"]).toEqual([
    { t: 1000 + KEEP_SECONDS, up: true, age: KEEP_SECONDS + 10 },
  ]);
  expect(later["external:gone"]).toBeUndefined();
});

test("counts uptime as the share of checks online", () => {
  expect(uptime([])).toBeNull();
  const samples = [true, true, true, false].map((up, t) => ({ t, up, age: null }));
  expect(uptime(samples)).toBe(75);
  expect(formatUptime(75)).toBe("75.0%");
  expect(formatUptime(100)).toBe("100%");
  expect(formatUptime(null)).toBe("–");
});

test("saves and loads the history", () => {
  const storage = memory();
  const history: History = {
    "personal:squid": [
      { t: 1, up: true, age: 5 },
      { t: 61, up: false, age: null },
    ],
  };
  saveHistory(history, storage);
  expect(loadHistory(storage)).toEqual(history);
});

test("starts empty from a missing or broken history", () => {
  expect(loadHistory(memory())).toEqual({});
  expect(loadHistory(memory({ "monitor.history": "not json" }))).toEqual({});
  expect(loadHistory(memory({ "monitor.history": '{"a":[[1,"x",2]]}' }))).toEqual({ a: [] });
});

test("takes the server's checks, then this device's newer ones", () => {
  const local: History = {
    "personal:squid": [
      { t: 900, up: true, age: 5 },
      { t: 1100, up: false, age: 50 },
    ],
    "personal:local-only": [{ t: 1000, up: true, age: 0 }],
  };
  const server: History = {
    "personal:squid": [
      { t: 960, up: false, age: 70 },
      { t: 1020, up: true, age: 2 },
    ],
  };
  expect(merge(local, server)).toEqual({
    "personal:squid": [
      { t: 960, up: false, age: 70 },
      { t: 1020, up: true, age: 2 },
      { t: 1100, up: false, age: 50 },
    ],
    "personal:local-only": [{ t: 1000, up: true, age: 0 }],
  });
});

test("reads the server's history and skips what isn't a check", () => {
  expect(
    parseServerHistory({
      "personal:squid": [{ t: 1, up: true, age: null }, { t: "x" }, { t: 2, up: false }],
      personal: { up: true },
    }),
  ).toEqual({
    "personal:squid": [
      { t: 1, up: true, age: null },
      { t: 2, up: false, age: null },
    ],
  });
  expect(parseServerHistory(null)).toEqual({});
});
