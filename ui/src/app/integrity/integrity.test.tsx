// Checkpoints for instructors and checking a submitted file (audit 2026-12, O3/O4), against a
// fake core: the fingerprint is shown large and copyable with what it is for, making one goes
// through `record.checkpoint`, review mode lists but cannot make, and a submitted file is said
// to match a recorded export (which paper, when, which format) or not.
import { expect, test, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { CheckpointDialog } from "./CheckpointDialog.tsx";
import { SubmittedFileCheck } from "./SubmittedFileCheck.tsx";
import { ReviewBanner } from "../ReviewBanner.tsx";
import { grouped, integrityFrom, type SubmittedResult } from "../../data/integrity.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { CoreTransport } from "../../data/transport.ts";

const FP = "9f2c4be07a1d5e3386c1f0a2b4d6e8f00112233445566778899aabbccddeeff0";

function fake() {
  const sent: CommandEnvelope[] = [];
  const list: unknown[] = [];
  let deliver: ((r: SubmittedResult) => void) | null = null;
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      const made = { fingerprint: FP, events: 41, note: (cmd.payload as { note?: string }).note ?? null };
      list.push({ at: Date.UTC(2026, 11, 3, 10), fingerprint: FP, events: 41, note: made.note, still_in_record: true });
      return made;
    },
    query: (async (name: string) => {
      if (name === "record.checkpoints") return list;
      throw new Error(name);
    }) as CoreTransport["query"],
    checkSubmittedFileDialog: vi.fn(async () => {}),
    onSubmittedChecked: (cb) => { deliver = cb; return Object.assign(() => { deliver = null; }, { ready: Promise.resolve() }); },
  };
  return { t, sent, deliver: (r: SubmittedResult) => deliver!(r) };
}

test("a checkpoint is made through the core and its fingerprint is shown large, grouped and copyable", async () => {
  const { t, sent } = fake();
  const writeText = vi.fn(async () => {});
  Object.assign(navigator, { clipboard: { writeText } });
  render(<CheckpointDialog api={integrityFrom(t)} projectId="prj_1" onClose={() => {}} />);
  expect(screen.getByText(/later they can check the project still continues from it/i)).toBeInTheDocument();
  await userEvent.type(screen.getByLabelText(/where it goes/i), "draft 1");
  await userEvent.click(screen.getByRole("button", { name: /make a checkpoint/i }));
  const fp = await screen.findByLabelText("Record fingerprint");
  expect(fp).toHaveTextContent(grouped(FP));
  expect(grouped(FP).split(" ")).toHaveLength(16);
  expect(screen.getByText(/hand this to your instructor;/i)).toBeInTheDocument();
  expect(sent).toHaveLength(1);
  expect(sent[0]!.command_type).toBe("record.checkpoint");
  expect(sent[0]!.project_id).toBe("prj_1");
  expect(sent[0]!.payload).toEqual({ note: "draft 1" });
  await userEvent.click(screen.getByRole("button", { name: /copy fingerprint/i }));
  expect(writeText).toHaveBeenCalledWith(FP);
  const listed = await screen.findByRole("region", { name: /checkpoints made in this project/i });
  expect(within(listed).getByText(/draft 1/)).toBeInTheDocument();
  const r = await axe.run(document.body);
  expect(r.violations).toEqual([]);
});

test("in review mode checkpoints are listed but none can be made", async () => {
  const { t } = fake();
  await t.execute({ payload: {} } as CommandEnvelope);
  render(<CheckpointDialog api={integrityFrom(t)} projectId="prj_1" onClose={() => {}} readOnly />);
  expect(await screen.findByText(/no checkpoint can be made here/i)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /make a checkpoint/i })).toBeNull();
  expect(await screen.findByText(/event 41/)).toBeInTheDocument();
});

test("a submitted file is matched to its recorded export, or said not to match", async () => {
  const { t, deliver } = fake();
  const api = integrityFrom(t);
  render(<SubmittedFileCheck api={api} />);
  await userEvent.click(screen.getByRole("button", { name: /check a submitted file/i }));
  expect(t.checkSubmittedFileDialog).toHaveBeenCalled();
  deliver({ ok: true, check: { file_name: "Essay.docx", bytes: 9, sha256: "ab".repeat(32), exports_recorded: 3,
    matches: [{ at: Date.UTC(2026, 11, 1, 9), document_id: "doc_1", paper: "Who Decides?", format: "docx", file_name: "Essay.docx", revision: 12, words: 2100, before_any_break: true }] } });
  const said = await screen.findByRole("status");
  expect(said).toHaveTextContent(/Essay\.docx is exactly an export this project recorded/);
  expect(said).toHaveTextContent(/“Who Decides\?”, Word \(\.docx\)/);
  expect(said).toHaveTextContent(/version 12, 2,100 words/);
  deliver({ ok: true, check: { file_name: "Essay (2).docx", bytes: 9, sha256: "cd".repeat(32), exports_recorded: 3, matches: [] } });
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent(/does not match any of the 3 exports/));
});

test("the review banner offers the submitted-file check and the recorded checkpoints", async () => {
  const { t } = fake();
  const show = vi.fn();
  const research = { verifyRecord: async () => ({ events: 42, fingerprint: FP, broken_at: null }) };
  render(<ReviewBanner research={research as never} integrity={integrityFrom(t)} onShowCheckpoints={show} onOpenNormally={() => {}} onClose={() => {}} />);
  expect(screen.getByRole("button", { name: /check a submitted file/i })).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: /checkpoints recorded in this project/i }));
  expect(show).toHaveBeenCalled();
});
