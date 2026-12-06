// The chrome's tooltip layer (ADR-0065) hides a button's tooltip while its menu or gallery is open,
// so the tip never covers the first tiles (ADR-0076): on opening by mouse or keyboard, and while it
// stays open; it comes back on hover once the menu is closed.
import { afterEach, expect, test } from "vitest";
import { act, render } from "@testing-library/react";
import { TipLayer } from "./TipLayer.tsx";

afterEach(() => { document.body.replaceChildren(); });

function setup() {
  const head = document.createElement("div");
  head.className = "fo-head";
  const btn = document.createElement("button");
  btn.setAttribute("data-tip", "Equation · Alt, N, E");
  btn.setAttribute("aria-expanded", "false");
  head.append(btn);
  document.body.append(head);
  const view = render(<TipLayer />);
  const tip = () => view.container.querySelector(".fo-tiplayer")?.textContent ?? null;
  const hover = () => act(() => { btn.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); });
  return { btn, tip, hover };
}

test("a button's tooltip goes when its menu opens and stays away while it is open", async () => {
  const { btn, tip, hover } = setup();
  hover();
  expect(tip()).toBe("Equation · Alt, N, E");
  // The gallery opens (by keyboard: no pointerdown), and the tip goes at once.
  await act(async () => { btn.setAttribute("aria-expanded", "true"); await Promise.resolve(); });
  expect(tip()).toBeNull();
  // Moving over the button again while the gallery is open shows nothing.
  act(() => { document.body.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); });
  hover();
  expect(tip()).toBeNull();
  // Closed again: the tooltip is back on hover.
  btn.setAttribute("aria-expanded", "false");
  act(() => { document.body.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); });
  hover();
  expect(tip()).toBe("Equation · Alt, N, E");
});
