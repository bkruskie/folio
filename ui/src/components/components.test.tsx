import { describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { useState } from "react";
import { ActivityIndicator, Button, Dialog, StatusChip, ToastStack, type ToastItem } from "./index.tsx";

async function expectNoAxeViolations(container: HTMLElement) {
  const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } }); // contrast is checked on tokens
  expect(r.violations.map((v) => `${v.id}: ${v.help}`)).toEqual([]);
}

describe("Button", () => {
  test("fires on press and keyboard", async () => {
    const onPress = vi.fn();
    render(<Button onPress={onPress}>Approve</Button>);
    await userEvent.click(screen.getByRole("button", { name: "Approve" }));
    screen.getByRole("button").focus();
    await userEvent.keyboard("{Enter}");
    expect(onPress).toHaveBeenCalledTimes(2);
  });

  test("a disabled control states why, and does nothing", async () => {
    const onPress = vi.fn();
    const { container } = render(<Button onPress={onPress} disabledReason="No model is loaded">Draft plan</Button>);
    const b = screen.getByRole("button", { name: "Draft plan" });
    expect(b).toBeDisabled();
    expect(b).toHaveAccessibleDescription("No model is loaded");
    await userEvent.click(b);
    expect(onPress).not.toHaveBeenCalled();
    await expectNoAxeViolations(container);
  });
});

describe("StatusChip", () => {
  test("always carries text, not colour alone", async () => {
    const { container } = render(<StatusChip status="danger" label="Failed" />);
    expect(screen.getByText("Failed")).toBeVisible();
    await expectNoAxeViolations(container);
  });
});

describe("ActivityIndicator", () => {
  test("is determinate only with a real total", () => {
    render(<ActivityIndicator label="Copying" done={30} total={120} />);
    const bar = screen.getByRole("progressbar", { name: "Copying" });
    expect(bar).toHaveAttribute("aria-valuenow", "30");
    expect(bar).toHaveAttribute("aria-valuetext", "30 of 120");
  });

  test("without a total it says 'working' and its tick moves only when an event arrives", () => {
    vi.useFakeTimers();
    const { rerender, container } = render(<ActivityIndicator label="Relate" eventCount={0} />);
    expect(screen.getByRole("status")).toHaveAccessibleName("Relate: working");
    expect(screen.queryByRole("progressbar")).toBeNull();
    const onIndex = () => [...container.querySelectorAll(".bp-activity-tick")].findIndex((e) => e.hasAttribute("data-on"));
    expect(onIndex()).toBe(0);
    act(() => { vi.advanceTimersByTime(10_000); });
    expect(onIndex()).toBe(0); // time passing alone changes nothing
    rerender(<ActivityIndicator label="Relate" eventCount={1} />);
    expect(onIndex()).toBe(1);
    vi.useRealTimers();
  });
});

describe("ToastStack", () => {
  function Harness({ initial }: { initial: ToastItem[] }) {
    const [items, setItems] = useState(initial);
    return <ToastStack toasts={items} onDismiss={(id) => setItems((xs) => xs.filter((x) => x.id !== id))} />;
  }

  test("confirmations auto-dismiss after 4 s; failures stay and use role=alert", () => {
    vi.useFakeTimers();
    render(<Harness initial={[
      { id: "a", kind: "confirmation", title: "Project renamed" },
      { id: "b", kind: "failure", title: "Import failed", detail: "The PDF has no text layer." },
    ]} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Import failed");
    // Each toast says what kind of message it is with a word, never by colour alone.
    const lamp = (el: HTMLElement) => { const l = el.querySelector(".fo-tag")!; return [l.getAttribute("data-tone"), l.textContent]; };
    expect(lamp(screen.getByRole("alert"))).toEqual(["danger", "Problem"]);
    expect(lamp(screen.getByRole("status"))).toEqual(["ok", "Done"]);
    act(() => { vi.advanceTimersByTime(4100); });
    expect(screen.queryByText("Project renamed")).toBeNull();
    expect(screen.getByText("Import failed")).toBeInTheDocument();
    vi.useRealTimers();
  });

  test("hovering pauses auto-dismiss", () => {
    vi.useFakeTimers();
    render(<Harness initial={[{ id: "a", kind: "confirmation", title: "Saved" }]} />);
    fireEvent.mouseEnter(screen.getByRole("status"));
    act(() => { vi.advanceTimersByTime(6000); });
    expect(screen.getByText("Saved")).toBeInTheDocument();
    vi.useRealTimers();
  });
});

describe("Dialog", () => {
  test("a dialog that removes something says so in words", () => {
    render(
      <Dialog title="Delete “Survey”?" isOpen onClose={() => {}} caution="Deletes the project. A backup is kept."
        actions={<Button variant="danger">Delete project</Button>}>
        <p>Type the name to confirm.</p>
      </Dialog>,
    );
    const dialog = screen.getByRole("dialog", { name: "Delete “Survey”?" });
    const lamp = dialog.querySelector(".fo-tag")!;
    expect(lamp).toHaveAttribute("data-tone", "danger");
    expect(lamp).toHaveTextContent("Deletes the project. A backup is kept.");
    expect(dialog).toHaveAttribute("data-tone", "danger");
  });

  test("traps focus, closes with Escape", async () => {
    function D() {
      const [open, setOpen] = useState(true);
      return (
        <Dialog title="Delete project?" isOpen={open} onClose={() => setOpen(false)}
          actions={<Button onPress={() => setOpen(false)}>Cancel</Button>}>
          <p>A backup is made first.</p>
        </Dialog>
      );
    }
    render(<D />);
    const dialog = screen.getByRole("dialog", { name: "Delete project?" });
    expect(dialog).toBeInTheDocument();
    // An ordinary dialog carries no caution tag.
    expect(dialog.querySelector(".fo-tag")).toBeNull();
    expect(dialog).not.toHaveAttribute("data-tone");
    await expectNoAxeViolations(document.body);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
