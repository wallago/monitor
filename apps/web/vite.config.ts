import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { serviceWorker } from "./vite-sw.ts";

/** The server's API, reached through Vite in `vite` and `vite preview`. */
const api = { "/api": "http://localhost:3000" };

export default defineConfig({
  plugins: [react(), serviceWorker()],
  server: { proxy: api },
  preview: { proxy: api },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/setup-tests.ts"],
  },
});
