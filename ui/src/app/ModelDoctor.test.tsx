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
