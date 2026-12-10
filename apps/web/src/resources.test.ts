import { expect, test } from "vitest";
import { energyWh, formatBytes, formatUptime, level } from "./resources";

test("formats bytes in decimal units", () => {
  expect(formatBytes(512)).toBe("512 B");
  expect(formatBytes(3_200)).toBe("3.2 kB");
  expect(formatBytes(6_500_000_000)).toBe("6.5 GB");
  expect(formatBytes(476_000_000_000)).toBe("476 GB");
  expect(formatBytes(16_000_000_000)).toBe("16 GB");
});

test("formats uptime with its two largest units", () => {
  expect(formatUptime(45)).toBe("45 s");
  expect(formatUptime(720)).toBe("12 min");
  expect(formatUptime(4 * 3600 + 600)).toBe("4 h 10 min");
  expect(formatUptime(12 * 86400 + 4 * 3600)).toBe("12 d 4 h");
});

test("grades values against two thresholds", () => {
  expect(level(50, 70, 90)).toBe("good");
  expect(level(70, 70, 90)).toBe("warn");
  expect(level(95, 70, 90)).toBe("bad");
});

test("sums power into energy", () => {
  expect(energyWh([10, null, 20], 60)).toBeCloseTo(0.5);
});
