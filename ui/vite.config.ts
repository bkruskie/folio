/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  // The guide is bundled from docs/guide (ADR-0066), outside ui/.
  server: { port: 5173, strictPort: true, fs: { allow: [".."] } },
  test: {
    environment: "jsdom",
    setupFiles: ["src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    exclude: ["src/data/eventClient.test.ts"],
    // jsdom + axe on shared CI runners (Intel macOS especially) can take longer than 5 s.
    testTimeout: 20000,
  },
});
