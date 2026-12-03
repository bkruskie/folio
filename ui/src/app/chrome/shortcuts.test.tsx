// Keyboard shortcuts the student chooses (ADR-0062): recorded from a key press, a clash asks first,
// window keys are refused, and the choice applies to the commands.
import { afterEach, describe, expect, test } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ShortcutsEditor, resetCustomKeys, shortcutOf, withCustomKeys, KEYS_KEY } from "./shortcuts.tsx";
import type { Command } from "../commands.ts";

afterEach(() => resetCustomKeys());
const cmds: Command[] = [
  { id: "a", label: "Bold", group: "Paper", shortcut: "Mod+B", run: () => {} },
  { id: "b", label: "Writing check", group: "Paper", run: () => {} },
];

describe("keyboard shortcuts", () => {
  test("a key press reads as Mod+…; lone modifiers do not", () => {
    expect(shortcutOf({ key: "k", ctrlKey: true, metaKey: false, shiftKey: true, altKey: false }, false)).toBe("Mod+Shift+K");
    expect(shortcutOf({ key: "Shift", ctrlKey: false, metaKey: false, shiftKey: true, altKey: false }, false)).toBeNull();
    expect(withCustomKeys(cmds, { b: "F7" }).find((c) => c.id === "b")).toMatchObject({ shortcut: "F7", global: true });
    expect(withCustomKeys(cmds, { a: null }).find((c) => c.id === "a")!.shortcut).toBeUndefined();
  });

  test("record new keys; a clash asks Replace or Cancel; window keys are refused", async () => {
    const user = userEvent.setup();
    render(<ShortcutsEditor commands={cmds} />);
    await user.click(screen.getByRole("button", { name: "Change the keys for Writing check" }));
    const rec = screen.getByRole("textbox", { name: /Press the new keys for Writing check/ });
    fireEvent.keyDown(rec, { key: "b", ctrlKey: true });
    expect(screen.getByRole("alertdialog", { name: "Keys already used" })).toHaveTextContent("“Bold”");
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(JSON.parse(localStorage.getItem(KEYS_KEY)!)).toEqual({ a: null, b: "Mod+B" });
    await user.click(screen.getByRole("button", { name: "Change the keys for Bold" }));
    fireEvent.keyDown(screen.getByRole("textbox", { name: /Press the new keys for Bold/ }), { key: "c", ctrlKey: true });
    expect(screen.getByRole("status")).toHaveTextContent("kept for the window");
    await user.click(screen.getByRole("button", { name: "Reset all" }));
    expect(JSON.parse(localStorage.getItem(KEYS_KEY)!)).toEqual({});
  });
});
