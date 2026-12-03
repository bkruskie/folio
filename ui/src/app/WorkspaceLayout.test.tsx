// Theme, writing mode and side panels: the saved theme is applied and changed through the core;
// writing mode hides the side panels and Esc leaves it; panels collapse and resize, and their sizes
// survive a restart (and a broken storage).
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { App } from "./App.tsx";
import { AppearanceMenu } from "./AppearanceMenu.tsx";
import { applyTheme, resolvedTheme, startAppearance, stopAppearance } from "./appearance.ts";
import { PANEL_KEY, resetLayout } from "./layout.ts";
import { resetPins } from "./chrome/panels.ts";
import { projectsFrom, type ProjectsApi } from "../data/projects.ts";
import { subscription, type CoreTransport } from "../data/transport.ts";
import type { SettingsSource } from "../data/settings.ts";
import type { AppearanceSettings } from "../contracts/AppearanceSettings";
import type { SetAppearance } from "../contracts/SetAppearance";
import { motion } from "../motion/manager.ts";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const layoutCss = readFileSync(join(process.cwd(), "src/app/layout.css"), "utf8");

const html = () => document.documentElement;
let style: HTMLStyleElement;

beforeEach(() => {
  // jsdom computes `display` from real style sheets, so the layout rules are checked as written.
  style = document.createElement("style");
  style.textContent = layoutCss;
  document.head.appendChild(style);
  resetLayout();
  resetPins();
});
afterEach(() => {
  style.remove();
  stopAppearance();
  resetLayout();
  html().removeAttribute("data-theme");
  vi.restoreAllMocks();
});

function fakeSettings(start: AppearanceSettings) {
  let saved = start;
  const saves: { next: SetAppearance; rev: number }[] = [];
  let changed: (() => void) | null = null;
  let refuse = false;
  const source: SettingsSource = {
    kind: "core",
    load: async () => saved,
    save: async (next, rev) => {
      saves.push({ next, rev });
      if (refuse || rev !== saved.revision) throw { code: "CONFLICT_REVISION", summary: "Saved elsewhere first.", correlation_id: "x" };
      saved = { ...next, revision: saved.revision + 1 };
      return saved;
    },
    watch: (cb) => { changed = cb; return subscription(() => { changed = null; }); },
  };
  return {
    source, saves,
    refuse: () => { refuse = true; },
    /** Another window saved a new value. */
    elsewhere: (theme: AppearanceSettings["theme"]) => { saved = { ...saved, theme, revision: saved.revision + 1 }; changed?.(); },
  };
}

function fakeCore(): CoreTransport {
  const project = { id: "prj_01a232ba910774afa1d223b5757c9fff", name: "Autonomous Cyber Defense", status: "active", revision: 1, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true };
  let open: string | null = null;
  return {
    execute: async (cmd) => { if (cmd.command_type === "project.open") { open = cmd.target!.record_id; return project; } return {}; },
    query: (async (name: string) => {
      switch (name) {
        case "projects.list": return [project];
        case "project.current": return open;
        case "assets.list": case "evidence.list": case "claims.list": return [];
        case "record.verify": return { events: 3, fingerprint: "f".repeat(64), broken_at: null };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
}

async function openWorkspace() {
  const projects = projectsFrom(fakeCore()) as { kind: "core" } & ProjectsApi;
  const user = userEvent.setup();
  const view = render(<App projects={projects} />);
  const name = await screen.findByRole("button", { name: "Autonomous Cyber Defense" }).catch(() => null);
  if (name && !name.closest("header")) await user.click(name);
  await waitFor(() => { if (!screen.queryByRole("tab", { name: "Research" })) throw new Error(`tabs: ${screen.queryAllByRole("tab").map((t) => t.textContent).join(",")} / ${document.body.textContent?.slice(0, 300)}`); });
  return { user, ...view };
}

async function noSeriousAxe(el: Element) {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
}

describe("theme", () => {
  test("the saved theme is applied, changed through the core, and follows other windows", async () => {
    const s = fakeSettings({ theme: "dark", motion: "reduced", revision: 4 });
    const setMotion = vi.spyOn(motion, "setPreference");
    await act(() => startAppearance(s.source));
    expect(html()).toHaveAttribute("data-theme", "dark");
    expect(setMotion).toHaveBeenCalledWith("reduced");

    const user = userEvent.setup();
    const { container } = render(<AppearanceMenu />);
    const select = screen.getByLabelText("Theme");
    expect(select).toHaveValue("dark");

    await user.selectOptions(select, "light");
    expect(s.saves.at(-1)).toEqual({ next: { theme: "light", motion: "reduced" }, rev: 4 });
    await waitFor(() => expect(html()).toHaveAttribute("data-theme", "light"));

    // "Match system": no attribute, so the OS preference decides through CSS.
    await user.selectOptions(select, "system");
    await waitFor(() => expect(html()).not.toHaveAttribute("data-theme"));
    expect(select).toHaveValue("system");

    await act(async () => { s.elsewhere("dark"); await Promise.resolve(); });
    await waitFor(() => expect(html()).toHaveAttribute("data-theme", "dark"));
    expect(screen.getByLabelText("Theme")).toHaveValue("dark");
    await noSeriousAxe(container);
  });

  test("a refused save says so and keeps what the core has", async () => {
    const s = fakeSettings({ theme: "light", motion: "system", revision: 1 });
    await act(() => startAppearance(s.source));
    const user = userEvent.setup();
    render(<AppearanceMenu />);
    s.refuse();
    await user.selectOptions(screen.getByLabelText("Theme"), "dark");
    expect(await screen.findByRole("alert")).toHaveTextContent("The theme was not saved: Saved elsewhere first.");
    expect(html()).toHaveAttribute("data-theme", "light");
    expect(screen.getByLabelText("Theme")).toHaveValue("light");
  });

  test("with no core nothing pretends to save and the window follows the OS", async () => {
    await act(() => startAppearance(undefined));
    const { container } = render(<AppearanceMenu />);
    expect(container).toBeEmptyDOMElement();
    expect(html()).not.toHaveAttribute("data-theme");
    applyTheme("dark");
    expect(html()).toHaveAttribute("data-theme", "dark");
    expect(resolvedTheme("light")).toBe("light");
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q === "(prefers-color-scheme: dark)" }));
    expect(resolvedTheme("system")).toBe("dark");
    vi.unstubAllGlobals();
  });
});

describe("writing mode", () => {
  test("hides everything but the paper; Esc leaves it", async () => {
    const { user, container } = await openWorkspace();
    const center = screen.getByRole("main");
    await user.click(screen.getByRole("tab", { name: "View" }));
    await user.click(screen.getByRole("button", { name: /^Writing mode/ }));
    expect(html()).toHaveAttribute("data-writing", "on");
    expect(center).toBeVisible();
    const leave = screen.getByRole("button", { name: "Leave writing mode" });
    expect(leave).toHaveAttribute("aria-pressed", "true");
    await noSeriousAxe(container);

    await user.keyboard("{Escape}");
    expect(html()).not.toHaveAttribute("data-writing");
    expect(screen.queryByRole("button", { name: "Leave writing mode" })).toBeNull();
  });

  test("is not remembered across a restart", async () => {
    const { user, unmount } = await openWorkspace();
    await user.click(screen.getByRole("tab", { name: "View" }));
    await user.click(screen.getByRole("button", { name: /^Writing mode/ }));
    unmount();
    expect(html()).not.toHaveAttribute("data-writing");
  });
});

describe("side panels on demand (ADR-0062)", () => {
  const openSources = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(screen.getByRole("tab", { name: "Research" }));
    await user.click(screen.getByRole("button", { name: /^Sources: manage/ }));
    return screen.getByRole("navigation", { name: "Sources" });
  };

  test("the paper comes first: no side panel until an action opens one; Esc closes it and focus goes back", async () => {
    const { user, container } = await openWorkspace();
    expect(screen.queryByRole("navigation", { name: "Sources" })).toBeNull();
    expect(screen.queryByRole("complementary")).toBeNull();
    const nav = await openSources(user);
    expect(nav).toBeVisible();
    await noSeriousAxe(container);
    // Opened from the ribbon, the panel has the focus; Esc closes it and focus goes back where it
    // was (the ribbon's tools keep the focus where it is when clicked, here the Research tab).
    await waitFor(() => expect(nav.contains(document.activeElement)).toBe(true));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("navigation", { name: "Sources" })).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Research" })));
  });

  test("a panel closes for the next window unless it is pinned", async () => {
    const { user, unmount } = await openWorkspace();
    await openSources(user);
    unmount();
    resetLayout(); resetPins();
    const again = await openWorkspace();
    expect(screen.queryByRole("navigation", { name: "Sources" })).toBeNull();
    await openSources(again.user);
    await again.user.click(screen.getByRole("button", { name: "Keep the sources panel open" }));
    expect(screen.getByRole("button", { name: "Keep the sources panel open" })).toHaveAttribute("aria-pressed", "true");
    again.unmount();
    resetLayout(); resetPins();
    await openWorkspace();
    expect(screen.getByRole("navigation", { name: "Sources" })).toBeInTheDocument();
  });

  test("resize with the keyboard or by dragging, within limits, and remember the width", async () => {
    const { user } = await openWorkspace();
    await openSources(user);
    const grip = screen.getByRole("separator", { name: "Resize the project panel" });
    expect(grip).toHaveAttribute("aria-valuenow", "256");
    grip.focus();
    await user.keyboard("{ArrowRight}");
    expect(grip).toHaveAttribute("aria-valuenow", "272");
    expect(html().style.getPropertyValue("--fo-left-w")).toBe("272px");
    await user.keyboard("{End}");
    expect(grip).toHaveAttribute("aria-valuenow", "480");
    await user.keyboard("{ArrowRight}");
    expect(grip).toHaveAttribute("aria-valuenow", "480");
    expect(JSON.parse(localStorage.getItem(PANEL_KEY)!)).toMatchObject({ left: { width: 480 } });
  });

  test("broken or unavailable storage falls back to the defaults", async () => {
    localStorage.setItem(PANEL_KEY, "{not json");
    resetLayout();
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("quota"); });
    const { user } = await openWorkspace();
    await openSources(user);
    const grip = screen.getByRole("separator", { name: "Resize the project panel" });
    expect(grip).toHaveAttribute("aria-valuenow", "256");
    grip.focus();
    await user.keyboard("{ArrowLeft}");
    expect(grip).toHaveAttribute("aria-valuenow", "240");
  });
});
