// The ribbon (ADR-0062): a tab list whose tabs follow the arrow keys; each tab's tools are a
// toolbar with one Tab stop and arrow keys; KeyTips (Alt, then letters) run a tool; Ctrl+F1 and
// a double-click fold it; review mode leaves out the tools that change the paper; a menu (▾)
// opens with the arrow keys and Esc gives the focus back.
import { afterEach, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Bold, Italic, Underline, Search, Quote, Printer } from "lucide-react";
import { Ribbon, allKeyPaths, keyPath, visibleTabs, type RibbonTab } from "./Ribbon.tsx";
import { assignKeyTips, matchKeyTip } from "./keytips.ts";
import { resetQat } from "./QuickAccess.tsx";
import type { Command } from "../commands.ts";

afterEach(() => { resetQat(); });

function setup(review = false) {
  const ran: string[] = [];
  const cmd = (id: string, label: string, icon: NonNullable<Command["icon"]>, edits = false): Command => ({ id, label, group: "Test", icon, edits, run: () => { ran.push(id); } });
  const commands = [cmd("bold", "Bold", Bold, true), cmd("italic", "Italic", Italic, true), cmd("underline", "Underline", Underline, true),
    cmd("find", "Find in paper", Search), cmd("cite", "Cite a claim or evidence", Quote, true), cmd("print", "Print layout", Printer)];
  const tabs: RibbonTab[] = [
    { id: "home", label: "Home", tip: "H", groups: [
      { id: "font", label: "Font", items: [{ cmd: "bold" }, { cmd: "italic" }, { cmd: "underline" }] },
      { id: "editing", label: "Editing", items: [{ cmd: "find", short: "Find", row: true }] },
    ] },
    { id: "insert", label: "Insert", tip: "N", groups: [{ id: "text", label: "Text", items: [{ cmd: "cite", short: "Cite", big: true },
      { menu: "where", label: "Where", short: "Where", icon: Printer, edits: true, entries: () => [{ label: "Here", run: () => ran.push("here") }, { label: "There", run: () => ran.push("there") }] }] }] },
    { id: "view", label: "View", tip: "W", groups: [{ id: "views", label: "Views", items: [{ cmd: "print", short: "Print Layout", big: true }] }] },
  ];
  const onFile = vi.fn();
  const view = render(<main><Ribbon tabs={tabs} commands={commands} review={review} onFile={onFile} /></main>);
  return { ran, onFile, tabs, commands, ...view };
}

describe("the ribbon", () => {
  test("tabs follow the arrow keys; Down enters the tools; the toolbar is one Tab stop with arrow keys", async () => {
    const user = userEvent.setup();
    setup();
    const home = screen.getByRole("tab", { name: "Home" });
    expect(home).toHaveAttribute("aria-selected", "true");
    home.focus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Insert" })).toHaveFocus();
    expect(screen.getByRole("tab", { name: "Insert" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowLeft}");
    expect(home).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    const bar = screen.getByRole("toolbar", { name: "Home tools" });
    await waitFor(() => expect(within(bar).getByRole("button", { name: "Bold" })).toHaveFocus());
    // One Tab stop: every other tool is out of the Tab order.
    const stops = within(bar).getAllByRole("button").filter((b) => b.tabIndex === 0);
    expect(stops).toHaveLength(1);
    await user.keyboard("{ArrowRight}");
    expect(within(bar).getByRole("button", { name: "Italic" })).toHaveFocus();
    await user.keyboard("{End}");
    expect(within(bar).getByRole("button", { name: "Find in paper" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(within(bar).getByRole("button", { name: "Bold" })).toHaveFocus();
  });

  test("every tool has a name, and a tooltip with its shortcut path", () => {
    setup();
    const bold = screen.getByRole("button", { name: "Bold" });
    expect(bold.getAttribute("data-tip")).toMatch(/^Bold · Alt, H, B$/);
    expect(screen.getByRole("tab", { name: "Insert" })).toHaveAttribute("aria-keyshortcuts", "Alt+N");
  });

  test("KeyTips: Alt shows letters on the tabs, a letter opens the tab, the next runs its tool; Esc steps back", async () => {
    const { ran } = setup();
    act(() => { fireEvent.keyDown(window, { key: "Alt", code: "AltLeft" }); fireEvent.keyUp(window, { key: "Alt", code: "AltLeft" }); });
    const tips = document.querySelectorAll(".fo-rb-tabrow .fo-keytip");
    expect([...tips].map((t) => t.textContent)).toEqual(expect.arrayContaining(["F", "H", "N", "W"]));
    act(() => { fireEvent.keyDown(window, { key: "n", code: "KeyN" }); });
    expect(screen.getByRole("tab", { name: "Insert" })).toHaveAttribute("aria-selected", "true");
    const cite = document.querySelector('[data-kt] .fo-keytip')?.textContent;
    expect(cite).toBe("C");
    act(() => { fireEvent.keyDown(window, { key: "Escape", code: "Escape" }); });
    expect(document.querySelectorAll(".fo-rb-tabrow .fo-keytip").length).toBeGreaterThan(0);
    act(() => { fireEvent.keyDown(window, { key: "n", code: "KeyN" }); fireEvent.keyDown(window, { key: "c", code: "KeyC" }); });
    expect(ran).toEqual(["cite"]);
    expect(document.querySelectorAll(".fo-keytip").length).toBe(0);
    // Alt+letter opens a tab straight away, with its tools' letters.
    act(() => { fireEvent.keyDown(window, { key: "w", code: "KeyW", altKey: true }); });
    expect(screen.getByRole("tab", { name: "View" })).toHaveAttribute("aria-selected", "true");
    act(() => { fireEvent.keyDown(window, { key: "p", code: "KeyP" }); });
    expect(ran).toEqual(["cite", "print"]);
  });

  test("Alt then F opens the File page", () => {
    const { onFile } = setup();
    act(() => { fireEvent.keyDown(window, { key: "Alt", code: "AltLeft" }); fireEvent.keyUp(window, { key: "Alt", code: "AltLeft" }); });
    act(() => { fireEvent.keyDown(window, { key: "f", code: "KeyF" }); });
    expect(onFile).toHaveBeenCalled();
  });

  test("folds to the tabs with Ctrl+F1 or a double-click, and a tab then opens over the page", async () => {
    const user = userEvent.setup();
    setup();
    expect(screen.getByRole("toolbar", { name: "Home tools" })).toBeInTheDocument();
    act(() => { fireEvent.keyDown(window, { key: "F1", ctrlKey: true }); });
    expect(screen.queryByRole("toolbar")).toBeNull();
    await user.click(screen.getByRole("tab", { name: "Insert" }));
    expect(screen.getByRole("toolbar", { name: "Insert tools" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.dblClick(screen.getByRole("tab", { name: "Insert" }));
    expect(screen.getByRole("toolbar", { name: "Insert tools" })).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("folio.ribbon.v1")!)).toEqual({ collapsed: false });
  });

  test("a ▾ menu opens with its first entry focused, arrows move, Enter runs, Esc gives the focus back", async () => {
    const user = userEvent.setup();
    const { ran } = setup();
    await user.click(screen.getByRole("tab", { name: "Insert" }));
    const where = screen.getByRole("button", { name: "Where" });
    await user.click(where);
    const menu = screen.getByRole("menu", { name: "Where" });
    await waitFor(() => expect(within(menu).getByRole("menuitem", { name: "Here" })).toHaveFocus());
    await user.keyboard("{ArrowDown}");
    expect(within(menu).getByRole("menuitem", { name: "There" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(where).toHaveFocus();
    await user.click(where);
    await user.click(screen.getByRole("menuitem", { name: "There" }));
    expect(ran).toEqual(["there"]);
  });

  test("review mode: tools that change the paper are left out, and tabs with nothing left go", () => {
    setup(true);
    expect(screen.queryByRole("tab", { name: "Insert" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Bold" }), document.body.innerHTML.slice(0, 1500)).toBeNull();
    expect(screen.getByRole("button", { name: "Find in paper" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "View" })).toBeInTheDocument();
  });

  test("the Help list of key paths agrees with what the ribbon shows", () => {
    const { tabs, commands } = setup();
    const paths = allKeyPaths(visibleTabs(tabs, commands, false), commands);
    expect(paths.find((t) => t.tab === "Home")!.tools.find((x) => x.label === "Bold")!.path).toBe("Alt, H, B");
    expect(keyPath("N", "C1")).toBe("Alt, N, C, 1");
  });
});

describe("KeyTip codes", () => {
  test("first free initial, then any free letter, then a letter and a digit", () => {
    expect(assignKeyTips(["Bold", "Bullets", "Borders", "Bb"])).toEqual(["B", "U", "O", "B1"]);
    expect(assignKeyTips(["A", "A", "A"], ["A"])).toEqual(["A1", "A2", "A3"]);
    expect(matchKeyTip("a", ["A1", "A2"])).toEqual({ wait: true });
    expect(matchKeyTip("a2", ["A1", "A2"])).toEqual({ hit: "A2" });
    expect(matchKeyTip("q", ["A1"])).toEqual({ miss: true });
  });
});
