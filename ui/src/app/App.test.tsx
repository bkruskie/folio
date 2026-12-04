// The workspace against a fake core: it shows only what the core answers, opens a project, reads
// a source page by page, and saves a selected passage by its exact character positions.
import { describe, expect, test } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { App } from "./App.tsx";
import { projectsFrom, type ProjectsApi } from "../data/projects.ts";
import { sourcesFrom } from "../data/sources.ts";
import { researchFrom } from "../data/research.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { EventDelivery } from "../contracts/EventDelivery";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { ClaimView } from "../contracts/ClaimView";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const LINE1 = "Debates over autonomous systems inherited a vocabulary.";
const LINE2 = "The engineer who sets the threshold has made the decision ✓.";
const TEXT = `${LINE1}\n${LINE2}`;

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  let open: string | null = null;
  const evidence: EvidenceView[] = [];
  const claims: ClaimView[] = [];
  const project = { id: PID, name: "Autonomous Cyber Defense", status: "active", revision: 1, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true };
  const asset = { id: AID, name: "lindqvist.pdf", media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted", extraction_error: null, segments: 2, revision: 1, created_at: 0 };
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      if (cmd.command_type === "project.open") { open = cmd.target!.record_id; return project; }
      if (cmd.command_type === "evidence.capture") {
        const p = cmd.payload as { char_start: number; char_end: number; kind: EvidenceView["kind"] };
        const e: EvidenceView = {
          id: "evd_01a232ba910774afa1d223b5757c9fff", kind: p.kind, text: Array.from(TEXT).slice(p.char_start, p.char_end).join(""),
          asset_id: AID, source_id: null, locator: { line_start: 2, line_end: 2, char_start: p.char_start, char_end: p.char_end, page: 2 },
          quote_check: "found", note: null, author: { type: "student" }, state: "accepted", reason: null, revision: 1, created_at: 0,
        };
        evidence.push(e);
        return e;
      }
      if (cmd.command_type === "claim.create") {
        const p = cmd.payload as { text: string; kind: ClaimView["kind"]; evidence: string[] };
        const c: ClaimView = {
          id: "clm_01a232ba910774afa1d223b5757c9fff", text: p.text, kind: p.kind, kind_basis: "declared", suggested_kind: null,
          withdrawn: false, links: [], withdrawn_links: [], revision: 1, created_at: 0,
          standing: { evidence: p.evidence.length, found_word_for_word: 1, sources: 1, contested: false, unanswered_challenges: 0, tentative: false, gaps: [] },
        };
        claims.push(c);
        return c;
      }
      return {};
    },
    query: (async (name: string) => {
      switch (name) {
        case "projects.list": return [project];
        case "project.current": return open;
        case "assets.list": return [asset];
        case "evidence.list": return evidence;
        case "claims.list": return claims;
        case "record.verify": return { events: 3 + evidence.length, fingerprint: "f".repeat(64), broken_at: null };
        case "sources.list": return [];
        case "source.detect": return { asset_id: AID, values: [], notes: ["This PDF's document properties name no title or author."] };
        case "reference.preview": return { runs: [], text: "", in_text: "", missing: [], required_missing: ["author"], listed: true, problem: null };
        case "asset.text": return {
          asset, text: TEXT,
          segments: [
            { seq: 0, text: LINE1, locator: { line_start: 1, line_end: 1, char_start: 0, char_end: LINE1.length, page: 1 } },
            { seq: 1, text: LINE2, locator: { line_start: 2, line_end: 2, char_start: LINE1.length + 1, char_end: TEXT.length, page: 2 } },
          ],
        };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { t, sent };
}

/** Research › Sources opens the sources panel (ADR-0062: panels open when an action needs them). */
async function showSources(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("tab", { name: "Research" }));
  await user.click(screen.getByRole("button", { name: /^Sources: manage/ }));
}

function selectIn(el: Element, from: number, to: number) {
  const node = el.firstChild!;
  const r = document.createRange();
  r.setStart(node, from);
  r.setEnd(node, to);
  const sel = window.getSelection()!;
  sel.removeAllRanges();
  sel.addRange(r);
}

describe("Folio workspace", () => {
  test("without a core it says so and shows nothing invented", () => {
    render(<App unavailable="Browser preview: the Folio core is not running here." />);
    expect(screen.getByText(/Browser preview/)).toBeInTheDocument();
    expect(screen.getByText("Offline · Local only")).toBeInTheDocument();
  });

  test("open a project, read a source by page, and save a selected passage by its exact place", async () => {
    const { t, sent } = fakeCore();
    const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
    const user = userEvent.setup();
    const { container } = render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} />);

    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    await showSources(user);
    await user.click(await screen.findByRole("button", { name: /lindqvist\.pdf/ }));
    expect(await screen.findByRole("region", { name: "Page 2" })).toBeInTheDocument();
    expect(screen.getByTestId("record")).toHaveTextContent("Record intact · 3 events");

    // Select "threshold" in passage 2 (it starts at character LINE1.length + 1).
    const para = within(screen.getByRole("region", { name: "Page 2" })).getByText(LINE2);
    const at = LINE2.indexOf("threshold");
    selectIn(para, at, at + "threshold".length);
    await user.pointer({ target: para, keys: "[MouseLeft>]" });
    await user.pointer({ target: para, keys: "[/MouseLeft]" });
    selectIn(para, at, at + "threshold".length); // the pointer may move the selection in jsdom
    para.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    const bar = await screen.findByRole("toolbar", { name: "Save the selected passage" });
    await user.click(within(bar).getByRole("button", { name: "Quote" }));

    const capture = sent.find((c) => c.command_type === "evidence.capture")!;
    expect(capture.project_id).toBe(PID);
    expect(capture.payload).toEqual({ asset_id: AID, char_start: LINE1.length + 1 + at, char_end: LINE1.length + 1 + at + 9, kind: "quote" });
    expect(await screen.findByText("“threshold”")).toBeInTheDocument();
    expect(screen.getByText("Found word for word")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Saved as quote: Page 2.");

    // A claim: the student says what kind of statement it is and what it rests on.
    await user.type(screen.getByLabelText("New claim"), "threshold");
    await user.selectOptions(screen.getByLabelText("What kind of statement is it?"), "quotation");
    await user.click(screen.getByRole("checkbox", { name: "threshold" }));
    await user.click(screen.getByRole("button", { name: "Add claim" }));
    const made = sent.find((c) => c.command_type === "claim.create")!;
    expect(made.payload).toEqual({ text: "threshold", kind: "quotation", evidence: ["evd_01a232ba910774afa1d223b5757c9fff"] });
    const claimsPanel = await screen.findByRole("region", { name: "Claims" });
    expect(await within(claimsPanel).findByText("Rests on 1 evidence from 1 source")).toBeInTheDocument();

    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("a selection that runs across two passages is not offered for saving", async () => {
    const { t } = fakeCore();
    const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
    const user = userEvent.setup();
    render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} />);
    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    await showSources(user);
    await user.click(await screen.findByRole("button", { name: /lindqvist\.pdf/ }));
    const p1 = await screen.findByText(LINE1);
    const p2 = screen.getByText(LINE2);
    const r = document.createRange();
    r.setStart(p1.firstChild!, 5);
    r.setEnd(p2.firstChild!, 5);
    window.getSelection()!.removeAllRanges();
    window.getSelection()!.addRange(r);
    p2.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    await waitFor(() => expect(screen.queryByRole("toolbar", { name: "Save the selected passage" })).toBeNull());
  });

  test("the record count in the status bar follows the paper, the assistant and Glass Screen", async () => {
    const { t } = fakeCore();
    let extra = 0;
    const listeners: ((d: EventDelivery) => void)[] = [];
    const query = t.query as (name: string, args?: unknown) => Promise<unknown>;
    t.query = (async (name: string, args?: unknown) =>
      name === "record.verify" ? { events: 3 + extra, fingerprint: "f".repeat(64), broken_at: null } : query(name, args)) as CoreTransport["query"];
    t.subscribe = (cb) => { listeners.push(cb); return Object.assign(() => {}, { ready: Promise.resolve() }); };
    const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
    const user = userEvent.setup();
    render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} />);
    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    await waitFor(() => expect(screen.getByTestId("record")).toHaveTextContent("Record intact · 3 events"));
    let seq = 0;
    const emit = (event_type: string) => act(() => {
      seq += 1;
      for (const l of listeners) l({ stream: PID, sequence: seq, event: { event_type } as EventDelivery["event"] });
    });
    for (const [type, total] of [["document.saved", 4], ["ai.suggestion.accepted", 5], ["figure.read_suggested", 6]] as const) {
      extra = total - 3;
      await emit(type);
      await waitFor(() => expect(screen.getByTestId("record")).toHaveTextContent(`Record intact · ${total} events`));
    }
  });

  test("a file's source details open above its reader, from the Sources list", async () => {
    const { t } = fakeCore();
    const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
    const user = userEvent.setup();
    render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} />);
    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    await showSources(user);
    const details = await screen.findByRole("button", { name: "Source details", description: "lindqvist.pdf" });
    await user.click(details);
    const panel = await screen.findByRole("region", { name: "Source details" });
    expect(await within(panel).findByText(/No source details yet/)).toBeInTheDocument();
    expect(within(panel).getByText("This PDF's document properties name no title or author.")).toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "Page 2" })).toBeInTheDocument();
    await user.click(within(panel).getByRole("button", { name: "Close source details" }));
    expect(screen.queryByRole("region", { name: "Source details" })).toBeNull();
  });
});
