import { afterEach, expect, test, vi } from "vitest";
import { inNativeApp, savedServer, saveServer } from "./server";

afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

test("uses the page's origin until an address is saved", () => {
  expect(savedServer()).toBe("");
});

test("keeps a saved address, trimmed", () => {
  expect(saveServer("  http://10.100.0.1:3000 ")).toBe("http://10.100.0.1:3000");
  expect(savedServer()).toBe("http://10.100.0.1:3000");
});

test("forgets the address when it is cleared", () => {
  saveServer("http://10.100.0.1:3000");
  saveServer(" ");
  expect(savedServer()).toBe("");
});

test("knows when it runs in the Tauri app", () => {
  expect(inNativeApp()).toBe(false);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  expect(inNativeApp()).toBe(true);
});
