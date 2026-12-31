import react from "@vitejs/plugin-react";
import { loadEnv } from "vite";
import { defineConfig } from "vitest/config";
import { serviceWorker } from "./vite-sw.ts";

/** The server's API, reached through Vite in `vite` and `vite preview`. */
const api = { "/api": "http://localhost:3000" };

// `cargo tauri android dev` sets it to the address a phone reaches this
// machine at; unset, the server stays on localhost.
const { TAURI_DEV_HOST: host } = loadEnv("development", ".", "TAURI_");

export default defineConfig({
  plugins: [react(), serviceWorker()],
  server: {
    proxy: api,
    // The port of `devUrl` in `src-tauri/tauri.conf.json`.
    port: 5173,
    strictPort: true,
    host: host || false,
    // Live reload on the phone: its own socket on the address above.
    hmr: host ? { protocol: "ws", host, port: 1421 } : true,
    // Cargo writes there while the app builds.
    watch: { ignored: ["**/src-tauri/**"] },
  },
  preview: { proxy: api },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/setup-tests.ts"],
  },
});
