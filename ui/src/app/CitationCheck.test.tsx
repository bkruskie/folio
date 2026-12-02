// The citation check against a fake core: six marks per citation with their meaning in words,
// findings with fixes, the reference preview in italics with missing fields, and only the
// student's own decision sent for relevance (with a reason when it does not support).
import { describe, expect, test } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { CitationCheck } from "./CitationCheck.tsx";
import { citationsFrom } from "../data/citations.ts";
import type { CitationCheck as Check } from "../contracts/CitationCheck";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { StepStatus } from "../contracts/StepStatus";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const NAMES = ["Source identified", "Metadata verified", "Evidence extracted", "Evidence associated with a claim", "Relevance reviewed", "Formatting validated"];

function steps(statuses: StepStatus[]) {
  return statuses.map((status, i) => ({ step: i + 1, name: NAMES[i]!, status, yours: i === 4, detail: `detail ${i + 1}` }));
}

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  const asked: { name: string; args: unknown }[] = [];
  let decided = false;
  const check = (): Check => ({
    style: "apa7",
    units: [{
      claim_id: "clm_1", claim_text: "Design decides blame.", evidence_id: "evd_1", evidence_text: "The engineer who sets…",
      source_id: "src_1", in_text: "(Lindqvist, 2024, p. 3)", origin: "claim",
      steps: steps(["done", "attention", "done", "done", decided ? "done" : "waiting", "done"]),
      relevance: decided ? "supports" : null, relevance_suggested: "supports",
    }],
    findings: [{ kind: "never_cited", severity: "attention", message: "“Unused work” is in the registry but never cited.", fix: "Cite it where you use it.", record_id: "src_2" }],
    fully_checked: decided ? 1 : 0,
    waiting_for_you: decided ? 0 : 1,
  });
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); decided = true; return {}; },
    query: (async (name: string, args: unknown) => {
      asked.push({ name, args });
      switch (name) {
        case "citations.check": return check();
        case "references.list": return [{
          source_id: "src_1", number: null, listed: true, in_text: "(Lindqvist, 2024)", missing: ["volume"],
          text: "Lindqvist, A. (2024). Designing responsibility. Journal of Strategic Studies.",
          runs: [{ text: "Lindqvist, A. (2024). Designing responsibility. ", italic: false }, { text: "Journal of Strategic Studies", italic: true }, { text: ".", italic: false }],
        }];
        case "citations.report": return { text: "# Citation check" };
        default: throw new Error(name);
      }
    }) as CoreTransport["query"],
  };
  return { t, sent, asked };
}

describe("Citation check", () => {
  test("shows six steps in words, findings with fixes, and the reference preview", async () => {
    const { t } = fakeCore();
    const { container } = render(<CitationCheck api={citationsFrom(t)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    await screen.findByText("Design decides blame.");
    const marks = screen.getByRole("list", { name: "Six steps" });
    expect(within(marks).getAllByRole("listitem")).toHaveLength(6);
    expect(within(marks).getByText("Step 2, Metadata verified: Needs attention.")).toBeTruthy();
    expect(within(marks).getByText("Step 5, Relevance reviewed: Waiting.")).toBeTruthy();
    expect(screen.getByText("(Lindqvist, 2024, p. 3)")).toBeTruthy();
    expect(screen.getByText(/never cited/)).toBeTruthy();
    expect(screen.getByText("Fix: Cite it where you use it.")).toBeTruthy();
    expect(screen.getByText(/Only you decide/)).toBeTruthy();
    const italic = screen.getByText("Journal of Strategic Studies");
    expect(italic.tagName).toBe("EM");
    expect(screen.getByText(/Missing: volume/)).toBeTruthy();
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("the student's decision is sent as a command; a no needs a reason", async () => {
    const { t, sent } = fakeCore();
    render(<CitationCheck api={citationsFrom(t)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    await screen.findByText("Design decides blame.");
    await userEvent.click(screen.getByRole("button", { name: "It does not" }));
    expect((screen.getByRole("button", { name: "Record" }) as HTMLButtonElement).disabled).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await userEvent.click(screen.getByRole("button", { name: "It supports it" }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.command_type).toBe("citation.relevance.decide");
    expect(sent[0]!.project_id).toBe(PID);
    expect(sent[0]!.payload).toEqual({ claim_id: "clm_1", evidence_id: "evd_1", relevance: "supports" });
    await waitFor(() => expect(screen.queryByRole("button", { name: "It supports it" })).toBeNull());
    expect(screen.getByText(/1 fully checked/)).toBeTruthy();
  });

  test("changing the style asks the core again in that style", async () => {
    const { t, asked } = fakeCore();
    render(<CitationCheck api={citationsFrom(t)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    await screen.findByText("Design decides blame.");
    await userEvent.selectOptions(screen.getByLabelText("Style"), "mla9");
    await waitFor(() => expect(asked.some((a) => a.name === "citations.check" && (a.args as { style: string }).style === "mla9")).toBe(true));
    expect(asked.some((a) => a.name === "references.list" && (a.args as { style: string }).style === "mla9")).toBe(true);
  });

  test("exports the project's paper without being told which one, and says what was saved", async () => {
    const { t } = fakeCore();
    const exported: [string, string][] = [];
    let tell: ((r: { ok: true; file_name: string; bytes: number; format: string } | { ok: false; summary: string }) => void) | null = null;
    const query = t.query;
    const desk: CoreTransport = {
      ...t,
      query: (async (name: string, args: unknown) => name === "documents.list" ? [
        { id: "doc_old", name: "Old draft", status: "archived", revision: 1, words: 10, created_at: 1, updated_at: 5 },
        { id: "doc_now", name: "Paper", status: "active", revision: 4, words: 94, created_at: 2, updated_at: 9 },
      ] : (query as (n: string, a: unknown) => Promise<unknown>)(name, args)) as CoreTransport["query"],
      exportDocumentDialog: async (id, f) => { exported.push([id, f]); },
      onDocumentExported: (cb) => { tell = cb; return Object.assign(() => { tell = null; }, { ready: Promise.resolve() }); },
    };
    render(<CitationCheck api={citationsFrom(desk)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    await userEvent.click(await screen.findByRole("button", { name: "Export PDF" }));
    expect(exported).toEqual([["doc_now", "pdf"]]);
    await userEvent.click(screen.getByRole("button", { name: "Export instructor report (PDF)" }));
    expect(exported).toEqual([["doc_now", "pdf"], ["doc_now", "instructor"]]);
    expect(screen.queryByLabelText("Paper")).toBeNull(); // one active paper: nothing to choose
    tell!({ ok: true, file_name: "Paper.pdf", bytes: 48213, format: "pdf" });
    expect(await screen.findByText(/Saved Paper\.pdf \(48,213 bytes\)/)).toBeTruthy();
    tell!({ ok: false, summary: "The file could not be saved there. Nothing was changed." });
    expect(await screen.findByText(/not exported: The file could not be saved there/)).toBeTruthy();
  });
});
