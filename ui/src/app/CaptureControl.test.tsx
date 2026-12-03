// Folio Capture's control against a fake core: off by default, a code only once it is on,
// and the paired count and revoke follow what the core says.
import { expect, test } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { CaptureBadge, CaptureControl } from "./CaptureControl.tsx";
import { captureFrom } from "../data/capture.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";

function fake() {
  const state = { enabled: false, paired: 0, listening: false, port: 47615 };
  const sent: CommandEnvelope[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); if (cmd.command_type === "capture.revoke_all") state.paired = 0; return {}; },
    query: (async (name: string) => {
      if (name === "capture.status") return { ...state };
      throw new Error(name);
    }) as CoreTransport["query"],
    captureSetEnabled: async (on) => { state.enabled = on; state.listening = on; return { enabled: on }; },
    capturePairingCode: async () => { state.paired = 1; return { code: "482913", expires_in_ms: 300000 }; },
  };
  return { t, state, sent };
}

test("off by default; turning it on offers a code; pairing shows; revoke ends it", async () => {
  const { t, sent } = fake();
  const api = captureFrom(t)!;
  const { container } = render(<CaptureControl api={api} />);
  const sw = await screen.findByRole("switch", { name: /receive pages/i });
  expect(sw).not.toBeChecked();
  expect(screen.getByText(/cannot send anything/i)).toBeInTheDocument();
  expect(screen.queryByText(/pairing code/i)).toBeNull();

  await userEvent.click(sw);
  await waitFor(() => expect(sw).toBeChecked());
  expect(screen.getByText(/this computer only \(127\.0\.0\.1:47615\)/)).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: /show pairing code/i }));
  expect(await screen.findByText("482913")).toBeInTheDocument();
  expect(screen.getByText(/1 browser paired/)).toBeInTheDocument();

  await userEvent.click(screen.getByRole("button", { name: /revoke all/i }));
  await waitFor(() => expect(screen.getByText(/no browser paired/i)).toBeInTheDocument());
  expect(sent.map((c) => c.command_type)).toEqual(["capture.revoke_all"]);
  const r = await axe.run(container);
  expect(r.violations).toEqual([]);
});

test("the network badge appears only while the receiver listens", async () => {
  const { t, state } = fake();
  state.enabled = true;
  state.listening = true;
  render(<CaptureBadge api={captureFrom(t)!} />);
  expect(await screen.findByText(/capture on · this computer only/i)).toBeInTheDocument();
});

test("a transport without Folio Capture offers no control", () => {
  expect(captureFrom({ execute: async () => ({}), query: (async () => null) as CoreTransport["query"] })).toBeNull();
});

test("Show in Folio from the extension reaches the window only where the shell offers it", () => {
  const { t } = fake();
  expect(captureFrom(t)!.onShow).toBeUndefined();
  let deliver: ((s: { source_id: string; asset_id: string }) => void) | null = null;
  const stop = Object.assign(() => { deliver = null; }, { ready: Promise.resolve() });
  const withShow: CoreTransport = { ...t, onCaptureShow: (cb) => { deliver = cb; return stop; } };
  const seen: string[] = [];
  const sub = captureFrom(withShow)!.onShow!((s) => seen.push(`${s.source_id} ${s.asset_id}`));
  deliver!({ source_id: "src_1", asset_id: "ast_1" });
  expect(seen).toEqual(["src_1 ast_1"]);
  sub();
  expect(deliver).toBeNull();
});

test("another program on the port: said plainly, and no pairing code is offered (audit O7)", async () => {
  const { t, state } = fake();
  Object.assign(state, { enabled: true, listening: false, port_taken: true });
  render(<CaptureControl api={captureFrom(t)!} />);
  expect(await screen.findByText(/another program on this computer is already using/i)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /show pairing code/i })).toBeNull();
});
