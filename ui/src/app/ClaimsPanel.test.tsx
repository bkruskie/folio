// The claims panel: links said in words with their direction, the assistant's links to accept or
// reject (with a reason), a claim's kind set or a suggested kind accepted, and withdrawing.
import { describe, expect, test } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { ClaimsPanel, linkSentence } from "./ClaimsPanel.tsx";
import { researchFrom } from "../data/research.ts";
import type { ClaimView } from "../contracts/ClaimView";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { EvidenceView } from "../contracts/EvidenceView";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const A = "clm_01a232ba910774afa1d223b5757c9aaa";
const B = "clm_01a232ba910774afa1d223b5757c9bbb";
const E = "evd_01a232ba910774afa1d223b5757c9eee";
const L = "rel_01a232ba910774afa1d223b5757c9111";

const standing = { evidence: 0, found_word_for_word: 0, sources: 0, contested: false, unanswered_challenges: 0, tentative: false, gaps: [] };
const claim = (id: string, text: string, extra: Partial<ClaimView> = {}): ClaimView => ({
  id, text, kind: "argument", kind_basis: "declared", suggested_kind: null, withdrawn: false, links: [], withdrawn_links: [], standing, revision: 4, created_at: 0, ...extra,
});
const ev: EvidenceView = {
  id: E, kind: "statistic", text: "62 of 80 automated responses ran before an analyst saw an alert", asset_id: "ast_1", source_id: null,
  locator: { line_start: 9, line_end: 9, char_start: 0, char_end: 10, page: 1 }, quote_check: "found", note: null,
  author: { type: "student" }, state: "accepted", reason: null, revision: 1, created_at: 0,
};

function setup(claims: ClaimView[]) {
  const sent: CommandEnvelope[] = [];
  const t: CoreTransport = { execute: async (cmd) => { sent.push(cmd); return {}; }, query: (async () => []) as CoreTransport["query"] };
  const user = userEvent.setup();
  const r = render(<ClaimsPanel claims={claims} evidence={[ev]} api={researchFrom(t)} projectId={PID} onCreate={async () => true} />);
  return { sent, user, ...r };
}

describe("Claims panel", () => {
  test("a link is said in words with its direction", () => {
    const a = claim(A, "Responsibility is fixed when thresholds are set.");
    const b = claim(B, "Thresholds cannot anticipate every adversary.");
    expect(linkSentence(a, "challenges", { type: "claim", id: B }, [a, b], [ev]))
      .toBe("“Thresholds cannot anticipate every adversary.” challenges “Responsibility is fixed when thresholds are set.”");
    expect(linkSentence(a, "rests_on", { type: "evidence", id: E }, [a, b], [ev]))
      .toBe("“Responsibility is fixed when thresholds are set.” rests on “62 of 80 automated responses ran before an analyst saw an a…” (Page 1)");
  });

  test("link a claim to another claim, stating which way it bears", async () => {
    const a = claim(A, "Responsibility is fixed when thresholds are set.");
    const b = claim(B, "Thresholds cannot anticipate every adversary.");
    const { sent, user, container } = setup([a, b]);
    const item = document.getElementById(`fo-claim-${A}`)!;
    await user.click(within(item).getByRole("button", { name: "Link…" }));
    const form = within(item).getByRole("form", { name: "Link this claim" });
    await user.selectOptions(within(form).getByLabelText("What bears on it"), `claim:${B}`);
    await user.selectOptions(within(form).getByLabelText("How it bears on this claim"), "challenges");
    expect(within(form).getByText(/Reads:/)).toHaveTextContent("Reads: “Thresholds cannot anticipate every adversary.” challenges “Responsibility is fixed when thresholds are set.”");
    await user.click(within(form).getByRole("button", { name: "Add link" }));
    const c = sent.find((x) => x.command_type === "claim.link")!;
    expect(c.payload).toEqual({ relation: "challenges", to: { type: "claim", id: B } });
    expect(c.target).toEqual({ record_id: A, expected_revision: 4 });
    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("a link is withdrawn with a reason, or changed (withdraw + new), from the ⋯ menu", async () => {
    const a = claim(A, "Speed removes the human from the loop.", {
      links: [{ id: L, relation: "supports", target: { type: "evidence", id: E }, basis: "declared", suggested_by: null, state: "accepted", reason: null, created_at: 0 }],
      withdrawn_links: [{
        link: { id: "rel_old", relation: "challenges", target: { type: "evidence", id: E }, basis: "declared", suggested_by: null, state: "accepted", reason: null, created_at: 0 },
        withdraw_reason: "I misread the figure.", withdrawn_at: 0, replaced_by: null,
      }],
    });
    const { sent, user, container } = setup([a]);
    const item = document.getElementById(`fo-claim-${A}`)!;
    expect(within(item).getByText(/1 link withdrawn \(kept in the record\)/)).toBeInTheDocument();
    expect(within(item).getByRole("list", { name: "Withdrawn links" })).toHaveTextContent("I misread the figure.");
    await user.click(within(item).getByRole("button", { name: "More for this link" }));
    await user.click(screen.getByRole("button", { name: "Change how it bears…" }));
    const form = within(item).getByRole("form", { name: "Change how it bears" });
    await user.selectOptions(within(form).getByLabelText("How it bears on this claim now"), "qualifies");
    expect(within(form).getByRole("button", { name: "Change link" })).toBeDisabled();
    await user.type(within(form).getByLabelText("Why (kept in the record)"), "It only holds for set thresholds.");
    await user.click(within(form).getByRole("button", { name: "Change link" }));
    const w = sent.find((x) => x.command_type === "claim.withdraw_link")!;
    expect(w.payload).toEqual({ reason: "It only holds for set thresholds.", replace_with: "qualifies" });
    expect(w.target).toEqual({ record_id: L, expected_revision: null });
    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("the assistant's link is accepted, or rejected only with a reason", async () => {
    const a = claim(A, "Speed removes the human from the loop.", {
      links: [{ id: L, relation: "supports", target: { type: "evidence", id: E }, basis: "suggested", suggested_by: "ais_1", state: "proposed", reason: "It counts responses before review.", created_at: 0 }],
    });
    const { sent, user } = setup([a]);
    const links = screen.getByRole("list", { name: "Links" });
    expect(within(links).getByText(/supports “Speed removes the human/)).toBeInTheDocument();
    expect(within(links).getByText(/counts for nothing until you accept it/)).toBeInTheDocument();
    await user.click(within(links).getByRole("button", { name: /^Reject:/ }));
    expect(screen.getByRole("button", { name: "Reject link" })).toBeDisabled();
    await user.type(screen.getByLabelText("Why reject it?"), "It is about speed, not removal.");
    await user.click(screen.getByRole("button", { name: "Reject link" }));
    const r = sent.find((x) => x.command_type === "claim.decide_link")!;
    expect(r.payload).toEqual({ accept: false, reason: "It is about speed, not removal." });
    expect(r.target).toEqual({ record_id: L, expected_revision: null });
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(within(links).getByRole("button", { name: /^Accept:/ }));
    expect(sent.filter((x) => x.command_type === "claim.decide_link")[1]!.payload).toEqual({ accept: true });
  });

  test("set a claim's kind, accept a suggested kind, and withdraw a claim", async () => {
    const a = claim(A, "Attribution is getting faster.", { suggested_kind: "inference" });
    const { sent, user } = setup([a]);
    expect(screen.getByText("Assistant suggests: Inference")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Accept the suggested kind: Inference" }));
    expect(sent.at(-1)!.command_type).toBe("claim.set_kind");
    expect(sent.at(-1)!.payload).toEqual({ kind: "inference" });
    await user.click(screen.getByRole("button", { name: "Change kind" }));
    await user.selectOptions(screen.getByLabelText("What kind of statement is it?", { selector: ".fo-claim-inline select" }), "hypothesis");
    // Short option names; what the kind means is one line under the field (qa2: nothing clipped).
    const kindSelect = screen.getByLabelText("What kind of statement is it?", { selector: ".fo-claim-inline select" }) as HTMLSelectElement;
    expect([...kindSelect.options].every((o) => !o.textContent!.includes("—"))).toBe(true);
    expect(kindSelect).toHaveAccessibleDescription("Tentative; to be tested");
    await user.click(screen.getByRole("button", { name: "Set kind" }));
    expect(sent.at(-1)!.payload).toEqual({ kind: "hypothesis" });
    expect(sent.at(-1)!.target).toEqual({ record_id: A, expected_revision: 4 });
    await user.click(screen.getByRole("button", { name: "Withdraw" }));
    expect(screen.getByRole("group", { name: "Withdraw this claim" })).toHaveTextContent("It stays in the record");
    await user.click(screen.getByRole("button", { name: "Withdraw claim" }));
    expect(sent.at(-1)!.command_type).toBe("claim.withdraw");
  });

  test("withdrawn claims are kept and listed apart", () => {
    setup([claim(A, "Kept."), claim(B, "Taken back.", { withdrawn: true })]);
    expect(screen.getByText("1 withdrawn claim (kept in the record)")).toBeInTheDocument();
  });
});
