/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  // The guide is bundled from docs/guide (ADR-0068), outside ui/.
  // Fonts are never inlined as data: URLs: the window's policy allows fonts from 'self' only, so
  // an inlined font (KaTeX_Size3 is under the 4 KB limit) was refused with a console error.
  build: { assetsInlineLimit: (file) => (/\.(woff2?|ttf|otf)$/.test(file) ? false : undefined) },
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
