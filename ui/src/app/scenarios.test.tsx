// Fixes found by the use-case scenarios (docs/use-cases.md), against fake cores: the citation
// check opens in the paper's style and says when the assignment asks for another; files that were
// not imported are listed with the core's reason; closing the window saves what autosave was
// still waiting to save; a whole work can be cited with a page the student gives.
import { afterEach, describe, expect, test, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { CitationCheck } from "./CitationCheck.tsx";
import { ImportProblems, importProblems } from "./ImportProblems.tsx";
import { anythingUnsaved, beforeWindowCloses, saveEverything } from "./closeGuard.ts";
import { Autosaver } from "./paper/autosave.ts";
import { citationLabel, pageLocator } from "./paper/Paper.tsx";
import { citationsFrom } from "../data/citations.ts";
import { sourcesFrom } from "../data/sources.ts";
import { subscription, type CoreTransport } from "../data/transport.ts";
import type { TaskSummary } from "../contracts/TaskSummary";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";

describe("citation check style", () => {
  const core = (paper: string, assignment: string | null) => {
    const styles: unknown[] = [];
    const t: CoreTransport = {
      execute: async () => ({}),
      query: (async (name: string, args: { style?: string }) => {
        switch (name) {
          case "documents.list": return [{ id: DOC, name: "Essay", status: "active", revision: 3, words: 10, created_at: 0, updated_at: 0 }];
          case "document.get": return { summary: { id: DOC }, settings: { style: paper }, body: { type: "doc", content: [] } };
          case "assignment.get": return { details: { instructions: "", research_question: "", discipline: "", citation_style: assignment, formatting: "" }, revision: 1 };
          case "citations.check": styles.push(args.style); return { style: args.style, units: [], findings: [], fully_checked: 0, waiting_for_you: 0 };
          case "references.list": return [];
          default: throw new Error(name);
        }
      }) as CoreTransport["query"],
      exportDocumentDialog: async () => {},
    };
    return { t, styles };
  };

  test("opens in the paper's style, not always APA", async () => {
    const { t, styles } = core("mla9", "mla9");
    render(<CitationCheck api={citationsFrom(t)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    await waitFor(() => expect(styles).toContain("mla9"));
    expect((screen.getByLabelText("Style") as HTMLSelectElement).value).toBe("mla9");
    expect(screen.queryByTestId("style-mismatch")).toBeNull();
  });

  test("says when the assignment asks for another style", async () => {
    const { t } = core("apa7", "mla9");
    render(<CitationCheck api={citationsFrom(t)} projectId={PID} projectName="Essay" onClose={() => {}} />);
    const note = await screen.findByTestId("style-mismatch");
    expect(note).toHaveTextContent("Your assignment asks for MLA 9, but this paper is set to APA 7.");
  });
});

describe("files not imported", () => {
  const task = (id: string, label: string, state: TaskSummary["state"], error: string | null, project = PID): TaskSummary => ({
    id, project_id: project, kind: "asset.import", label, state, resource_class: "io" as TaskSummary["resource_class"],
    progress_done: null, progress_total: null, error, cancel_requested: false, revision: 1, created_at: Number(id.slice(-1)), finished_at: 1,
  });
  const tasks = [
    task("tsk_1", "Import too-big.pdf", "failed", "This file is larger than 256 MB, the import limit."),
    task("tsk_2", "Import notes.md", "succeeded", null),
    task("tsk_3", "Import not-really.pdf", "failed", "This file is named .pdf but is not a PDF."),
    task("tsk_4", "Import other.pdf", "failed", "x", "prj_other"),
  ];
  afterEach(() => localStorage.clear());

  test("only this project's failed imports, newest first, minus dismissed ones", () => {
    expect(importProblems(tasks, PID, new Set()).map((t) => t.id)).toEqual(["tsk_3", "tsk_1"]);
    expect(importProblems(tasks, PID, new Set(["tsk_3"])).map((t) => t.id)).toEqual(["tsk_1"]);
  });

  test("names each file with the core's reason, and can be dismissed", async () => {
    const t: CoreTransport = { execute: async () => ({}), query: (async () => tasks) as CoreTransport["query"], subscribe: () => subscription(() => {}) };
    render(<ImportProblems api={sourcesFrom(t)} projectId={PID} />);
    const region = await screen.findByRole("region", { name: "Files not imported" });
    expect(region).toHaveTextContent("too-big.pdf: This file is larger than 256 MB, the import limit.");
    expect(region).toHaveTextContent("not-really.pdf: This file is named .pdf but is not a PDF.");
    await userEvent.click(screen.getByRole("button", { name: "Dismiss the notice about too-big.pdf" }));
    await waitFor(() => expect(screen.getByRole("region", { name: "Files not imported" })).not.toHaveTextContent("too-big.pdf"));
    await userEvent.click(screen.getByRole("button", { name: "Dismiss the notice about not-really.pdf" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Files not imported" })).toBeNull());
  });
});

describe("closing the window", () => {
  test("saves what autosave was still waiting to save", async () => {
    const save = vi.fn(async () => {});
    const a = new Autosaver(save, () => {}, 60_000);
    a.changed();
    expect(anythingUnsaved()).toBe(true);
    expect(await beforeWindowCloses()).toBe(true);
    expect(save).toHaveBeenCalledTimes(1);
    expect(anythingUnsaved()).toBe(false);
    a.dispose();
  });

  test("keeps the window open once when the save fails, then lets it close", async () => {
    const a = new Autosaver(async () => { throw { code: "INTERNAL", summary: "Folio stopped." }; }, () => {}, 60_000);
    a.changed();
    expect(await beforeWindowCloses()).toBe(false);
    expect(await beforeWindowCloses()).toBe(true);
    a.dispose();
    expect(anythingUnsaved()).toBe(false);
  });

  test("hiding the window saves at once; a disposed paper is forgotten", async () => {
    const save = vi.fn(async () => {});
    const a = new Autosaver(save, () => {}, 60_000);
    a.changed();
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    expect(await saveEverything()).toBe(true);
    expect(save).toHaveBeenCalledTimes(1);
    a.dispose();
    expect(anythingUnsaved()).toBe(false);
  });
});

describe("citing a whole work", () => {
  test("a page typed as a number becomes the style's page locator", () => {
    expect(pageLocator("12")).toBe("p. 12");
    expect(pageLocator("12-14")).toBe("pp. 12–14");
    expect(pageLocator("p. 3")).toBe("p. 3");
    expect(pageLocator("  ")).toBeNull();
    expect(pageLocator("ch. 2")).toBe("ch. 2");
  });
  test("reads as the source and its page in the paper", () => {
    expect(citationLabel({ citationId: "c", claimId: null, evidenceIds: [], sourceIds: ["src_1"], locator: "p. 2" }, [], [])).toBe("source, p. 2");
    expect(citationLabel({ citationId: "c", claimId: null, evidenceIds: [], sourceIds: ["src_1"], locator: null }, [], [])).toBe("source");
  });
});
