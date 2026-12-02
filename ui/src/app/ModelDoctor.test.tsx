// Model readiness: each registered model can be checked; the report says what will and will not
// work, and each check's state in words (never only by colour).
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import axe from "axe-core";
import { ModelDoctor } from "./ModelDoctor.tsx";
import type { AssistantApi } from "../data/assistant.ts";
import type { ModelListing } from "../contracts/ModelListing";
import type { DoctorReport } from "../data/transport.ts";

afterEach(cleanup);

const listing = { model: { id: "mdl_1", name: "folio-tiny-test" }, appearance: { display_name: null } } as unknown as ModelListing;
const report: DoctorReport = {
  summary: "Ready for writing help, Learning and Review in the assistant.",
  works: ["Writing help, Learning and Review in the assistant."],
  wont: ["Glass Screen: no vision projector is paired."],
  checks: [
    { id: "header", status: "ok", title: "Model header", detail: "A GGUF version 3 file." },
    { id: "projector", status: "warn", title: "Vision projector", detail: "None is paired with this model." },
    { id: "context", status: "unknown", title: "Context: not stated", detail: "The file does not say." },
  ],
};

test("a registered model's readiness is shown in words, with what will and will not work", async () => {
  const doctor = vi.fn(async () => report);
  const api = { doctor } as unknown as AssistantApi;
  const { container } = render(<ModelDoctor api={api} models={[listing]} />);
  fireEvent.click(screen.getByRole("button", { name: "Check readiness: folio-tiny-test" }));
  const out = await screen.findByRole("status", { name: "Readiness: folio-tiny-test" });
  expect(doctor).toHaveBeenCalledWith("mdl_1");
  expect(out.textContent).toContain("Ready for writing help");
  expect(out.textContent).toContain("Will not work");
  expect(out.textContent).toContain("Glass Screen: no vision projector is paired.");
  expect(screen.getByText("Worth knowing")).toBeTruthy();
  expect(screen.getByText("Not stated")).toBeTruthy();
  const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.map((v) => v.id)).toEqual([]);
});

test("no registered models: nothing is shown", () => {
  const { container } = render(<ModelDoctor api={{} as AssistantApi} models={[]} />);
  expect(container.textContent).toBe("");
});

test("the Models panel can add a model file, and a newly registered model appears without reopening it", async () => {
  const { ModelsPanel } = await import("./ModelsPanel.tsx");
  let changed: () => void = () => {};
  let models: ModelListing[] = [];
  const addModel = vi.fn(async () => { models = [listing]; changed(); });
  const api = {
    roles: async () => ({ roles: { writing: null, reasoning: null, vision: null, embeddings: null }, revision: 1 }),
    models: async () => models,
    watch: (cb: () => void) => { changed = cb; return Object.assign(() => {}, { ready: Promise.resolve() }); },
    addModel,
  } as unknown as AssistantApi;
  render(<ModelsPanel api={api} onClose={() => {}} />);
  expect(screen.queryByRole("button", { name: /Check readiness/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add a model…" }));
  expect(addModel).toHaveBeenCalled();
  await screen.findByRole("button", { name: "Check readiness: folio-tiny-test" });
});

test("without the desktop picker the Models panel offers no Add button", async () => {
  const { ModelsPanel } = await import("./ModelsPanel.tsx");
  const api = {
    roles: async () => ({ roles: { writing: null, reasoning: null, vision: null, embeddings: null }, revision: 1 }),
    models: async () => [],
    watch: () => Object.assign(() => {}, { ready: Promise.resolve() }),
  } as unknown as AssistantApi;
  render(<ModelsPanel api={api} onClose={() => {}} />);
  await screen.findByText("Connections");
  expect(screen.queryByRole("button", { name: "Add a model…" })).toBeNull();
});
