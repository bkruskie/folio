import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  // Each test starts as a fresh window: no layout or per-project state from a previous test.
  try { localStorage.clear(); } catch { /* unavailable */ }
});
