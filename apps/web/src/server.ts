/** Where the server's address is kept on this device. */
const KEY = "monitor.server";

/** What reading and saving the address needs of `localStorage`. */
export type ServerStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/**
 * Whether the page runs in the Tauri app, which serves its own files: there,
 * a relative `api/` path doesn't reach the server, so it needs an address.
 */
export function inNativeApp(): boolean {
  return "__TAURI_INTERNALS__" in globalThis;
}

/** The server address saved on this device, or "" to use the page's own origin. */
export function savedServer(storage: ServerStorage = localStorage): string {
  return storage.getItem(KEY) ?? "";
}

/** Saves the server address, or forgets it when `address` is blank. */
export function saveServer(address: string, storage: ServerStorage = localStorage): string {
  const trimmed = address.trim();
  if (trimmed === "") {
    storage.removeItem(KEY);
  } else {
    storage.setItem(KEY, trimmed);
  }
  return trimmed;
}
