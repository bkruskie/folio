// The "⋯" menu opens where it can be seen: leftwards by default, rightwards when the button sits
// near the left edge of a panel that clips its content.
import { afterEach, expect, test } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { MoreMenu } from "./MoreMenu.tsx";

afterEach(cleanup);

const rect = (left: number, right: number) => ({ left, right, top: 0, bottom: 20, width: right - left, height: 20, x: left, y: 0, toJSON: () => ({}) }) as DOMRect;

function inPanel(panelLeft: number, buttonRight: number) {
  render(<div data-testid="panel" style={{ overflowY: "auto" }}><p><MoreMenu label="More for this link" items={[{ label: "Withdraw this link…", onSelect: () => {} }]} /></p></div>);
  screen.getByTestId("panel").getBoundingClientRect = () => rect(panelLeft, panelLeft + 340);
  (document.querySelector(".fo-more") as HTMLElement).getBoundingClientRect = () => rect(buttonRight - 24, buttonRight);
  fireEvent.click(screen.getByRole("button", { name: "More for this link" }));
  return screen.getByRole("group", { name: "More for this link" });
}

test("near the panel's left edge the menu opens rightwards, inside the panel", () => {
  expect(inPanel(1115, 1195).className).toContain("fo-more-list-right");
});

test("with room on the left it opens leftwards, as before", () => {
  expect(inPanel(1115, 1420).className).not.toContain("fo-more-list-right");
});
