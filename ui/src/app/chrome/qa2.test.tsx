// QA wave 17 (2): File › Options organised like Word's, "Back", the status bar's page on screen,
// the one-line empty paper.
import { describe, expect, test, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Backstage } from "./Backstage.tsx";
import { LanguageSettings } from "../LanguageSettings.tsx";
import { viewportPage } from "../paper/pagination.ts";
import type { DocumentsApi } from "../../data/documents.ts";

const base = {
  open: true, onClose: () => {}, project: null, projects: [], onOpenProject: () => {}, onNewProject: () => {},
  onA11y: () => {}, onKeys: () => {}, onPalette: () => {}, onTour: () => {},
};

describe("File › Options as Word's", () => {
  test("sections on the left (General, Language, Accessibility, Proofing, Shortcuts); ↑ ↓ move; each shows its own settings", async () => {
    const user = userEvent.setup();
    const a11y = vi.fn();
    const proof = vi.fn();
    const close = vi.fn();
    render(<Backstage {...base} onClose={close} onA11y={a11y} initial="settings" theme={<span>THEME</span>} keys={<p>SHORTCUT TABLE</p>}
      language={<LanguageSettings selectId="fo-options-language" heading={false} />} proofing={{ run: proof }} />);
    const list = screen.getByRole("tablist", { name: "Options sections" });
    const tabs = within(list).getAllByRole("tab");
    expect(tabs.map((x) => x.textContent)).toEqual(["General", "Language", "Accessibility", "Proofing", "Shortcuts"]);
    expect(screen.getByText("THEME")).toBeInTheDocument();
    expect(screen.queryByText("SHORTCUT TABLE")).toBeNull();
    // Keyboard: ↓ moves to Language, which holds the interface language.
    await new Promise((r) => setTimeout(r, 10)); // the page puts focus on its own tab first
    tabs[0]!.focus();
    await user.keyboard("{ArrowDown}");
    expect(within(list).getByRole("tab", { name: "Language" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByLabelText("Interface language")).toHaveAttribute("id", "fo-options-language");
    await user.click(within(list).getByRole("tab", { name: "Shortcuts" }));
    expect(screen.getByText("SHORTCUT TABLE")).toBeInTheDocument();
    await user.click(within(list).getByRole("tab", { name: "Accessibility" }));
    await user.click(screen.getByRole("button", { name: /Accessibility settings/ }));
    expect(a11y).toHaveBeenCalled();
    expect(close).toHaveBeenCalled();
  });

  test("Proofing opens the writing check's settings, or says why it cannot", async () => {
    const user = userEvent.setup();
    const proof = vi.fn();
    const { unmount } = render(<Backstage {...base} initial="settings" initialOption="proofing" proofing={{ run: proof }} />);
    await user.click(screen.getByRole("button", { name: /Writing check settings/ }));
    expect(proof).toHaveBeenCalled();
    unmount();
    render(<Backstage {...base} initial="settings" initialOption="proofing" proofing={{ run: proof, unavailable: "Open a paper first." }} />);
    expect(screen.getByText("Open a paper first.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Writing check settings/ })).toBeNull();
  });

  test("the way out is Word's ← Back", () => {
    render(<Backstage {...base} />);
    expect(screen.getByRole("button", { name: "Back" })).toBeInTheDocument();
    expect(screen.queryByText(/Back to the paper/)).toBeNull();
  });
});

describe("status bar page", () => {
  test("the page under the middle of the paper's scrolling area, not the cursor's", () => {
    const scroller = document.createElement("div");
    scroller.style.overflowY = "auto";
    const dom = document.createElement("div");
    scroller.append(dom);
    document.body.append(scroller);
    const rect = (top: number) => ({ top, bottom: top + 1, left: 0, right: 0, width: 0, height: 1, x: 0, y: top, toJSON: () => ({}) }) as DOMRect;
    scroller.getBoundingClientRect = () => ({ ...rect(100), bottom: 900, height: 800 }) as DOMRect;
    const lines = [1000, 2000, 3000].map(() => { const l = document.createElement("div"); l.className = "fo-pageline"; dom.append(l); return l; });
    const at = (offset: number) => lines.forEach((l, i) => { l.getBoundingClientRect = () => rect((i + 1) * 1000 - offset); });
    at(0);
    expect(viewportPage(dom)).toBe(1); // middle at 500: no boundary above it
    at(600);
    expect(viewportPage(dom)).toBe(2); // first boundary at 400
    at(2700);
    expect(viewportPage(dom)).toBe(4);
    scroller.remove();
  });
});

describe("empty paper", () => {
  test("icon, one line and one button", async () => {
    const { Paper } = await import("../paper/Paper.tsx");
    const known: Record<string, unknown> = { list: async () => [], watch: () => () => {}, assignment: async () => ({ details: {}, revision: 0 }) };
    const api = new Proxy(known, { get: (o, k: string) => (k in o ? o[k] : k === "then" ? undefined : async () => []) }) as unknown as DocumentsApi;
    render(<Paper api={api} projectId="prj_01a232ba910774afa1d223b5757c9fff" evidence={[]} claims={[]} onProblem={(e) => { throw e; }} />);
    const button = await screen.findByRole("button", { name: "Start a paper" });
    const box = button.closest(".fo-emptystate")!;
    expect(box.querySelector(".fo-emptystate-title")!.textContent).toBe("Write here; Folio saves every version.");
    expect(box.querySelector(".fo-emptystate-text")).toBeNull();
    expect(box.querySelectorAll("button")).toHaveLength(1);
  });
});
