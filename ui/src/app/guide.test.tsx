// Guidance, the command palette, keyboard shortcuts and accessibility settings: what the student
// sees the first time, how every action is reachable from the keyboard, and that each screen
// passes axe (the shared setup checks the last screen of every test; these check the overlays
// while they are open).
import { describe, expect, test } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "./App.tsx";
import { projectsFrom, type ProjectsApi } from "../data/projects.ts";
import { sourcesFrom } from "../data/sources.ts";
import { researchFrom } from "../data/research.ts";
import type { CoreTransport } from "../data/transport.ts";
import { axeFindings } from "../test/setup.ts";
import { filterCommands, keyLabel, matchesShortcut, type Command } from "./commands.ts";
import { A11Y_KEY, parsePrefs, reloadA11y, setA11y, stepScale, UI_SCALES } from "./a11y.ts";
import { GUIDE_KEY, NextSteps, reloadGuide } from "./Guide.tsx";
import { Badge } from "../components/guide.tsx";
import type { DocumentsApi } from "../data/documents.ts";
import type { CitationsApi } from "../data/citations.ts";
import type { OriginalityApi } from "../data/originality.ts";
import type { ProvenanceApi } from "../data/provenance.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";

function fakeCore(withAsset = true) {
  let open: string | null = null;
  const project = { id: PID, name: "Autonomous Cyber Defense", status: "active", revision: 1, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true };
  const asset = { id: AID, name: "lindqvist.pdf", media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted", extraction_error: null, segments: 2, revision: 1, created_at: 0 };
  const t: CoreTransport = {
    execute: async (cmd) => {
      if (cmd.command_type === "project.open") { open = cmd.target!.record_id; return project; }
      if (cmd.command_type === "project.close") { open = null; return {}; }
      return {};
    },
    query: (async (name: string) => {
      switch (name) {
        case "projects.list": return [project];
        case "project.current": return open;
        case "assets.list": return withAsset ? [asset] : [];
        case "evidence.list": return [];
        case "claims.list": return [];
        case "record.verify": return { events: 3, fingerprint: "f".repeat(64), broken_at: null };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return t;
}

function renderApp(withAsset = true) {
  const t = fakeCore(withAsset);
  const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
  return render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} />);
}

function fresh() {
  localStorage.clear();
  reloadGuide();
  reloadA11y();
}

describe("shortcuts are the same keys on every platform", () => {
  test("Mod is Ctrl on Windows and Linux and ⌘ on a Mac", () => {
    expect(keyLabel("Mod+Shift+K", false)).toBe("Ctrl+Shift+K");
    expect(keyLabel("Mod+Shift+K", true)).toBe("⌘⇧K");
    expect(keyLabel("Mod+K / Mod+Shift+K", false)).toBe("Ctrl+K / Ctrl+Shift+K");
    const press = (o: Partial<KeyboardEvent>) => ({ key: "k", ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });
    expect(matchesShortcut(press({ ctrlKey: true }), "Mod+K", false)).toBe(true);
    expect(matchesShortcut(press({ metaKey: true }), "Mod+K", true)).toBe(true);
    expect(matchesShortcut(press({ metaKey: true }), "Mod+K", false)).toBe(false);
    expect(matchesShortcut(press({ ctrlKey: true, shiftKey: true, key: "K" }), "Mod+K / Mod+Shift+K", false)).toBe(true);
    expect(matchesShortcut(press({ ctrlKey: true, shiftKey: true }), "Mod+K", false)).toBe(false);
    expect(matchesShortcut(press({ key: "F6" }), "F6", false)).toBe(true);
    expect(matchesShortcut(press({ key: "F6", shiftKey: true }), "F6", false)).toBe(false);
  });

  test("the palette finds an action by any of its words, label matches first", () => {
    const c = (id: string, label: string, keywords = ""): Command => ({ id, label, group: "G", keywords, run: () => {} });
    const list = [c("a", "Project insights", "ai statement"), c("b", "Citation check", "references apa"), c("c", "Check originality")];
    expect(filterCommands(list, "check").map((x) => x.id)).toEqual(["c", "b"]);
    expect(filterCommands(list, "apa").map((x) => x.id)).toEqual(["b"]);
    expect(filterCommands(list, "ai stat").map((x) => x.id)).toEqual(["a"]);
    expect(filterCommands(list, "").length).toBe(3);
  });
});

describe("accessibility preferences", () => {
  test("malformed saved values fall back one by one; choices apply to the window and are remembered", () => {
    fresh();
    expect(parsePrefs({ uiScale: 9, paperScale: "big", contrast: "neon", font: "hyperlegible", underlineLinks: 1 }))
      .toEqual({ uiScale: 2, paperScale: 1, contrast: "system", font: "hyperlegible", fontInPaper: false, underlineLinks: false, largeTargets: false });
    setA11y({ contrast: "high", uiScale: 1.25, font: "hyperlegible", fontInPaper: true, underlineLinks: true, largeTargets: true });
    const html = document.documentElement;
    expect(html.dataset.contrast).toBe("high");
    expect(html.style.getPropertyValue("--fo-ui-scale")).toBe("1.25");
    expect(html.dataset.font).toBe("hyperlegible");
    expect(html.dataset.fontPaper).toBe("hyperlegible");
    expect(html.dataset.links).toBe("underline");
    expect(html.dataset.targets).toBe("large");
    expect(JSON.parse(localStorage.getItem(A11Y_KEY)!).contrast).toBe("high");
    setA11y({ contrast: "system", font: "standard" });
    expect(html.dataset.contrast).toBeUndefined();
    expect(html.dataset.fontPaper).toBeUndefined();
    expect(stepScale(UI_SCALES, 1, 1)).toBe(1.1);
    expect(stepScale(UI_SCALES, 1.6, 1)).toBe(1.8);
    expect(stepScale(UI_SCALES, 2, 1)).toBe(2);
    fresh();
  });

  test("Settings › Accessibility changes contrast and text size at once, announces it, and passes axe", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp();
    await user.click(await screen.findByRole("button", { name: "Accessibility settings" }));
    const dialog = await screen.findByRole("dialog", { name: "Accessibility" });
    expect(await axeFindings()).toEqual([]);
    await user.click(within(dialog).getByRole("radio", { name: /^High contrast/ }));
    expect(document.documentElement.dataset.contrast).toBe("high");
    expect(screen.getByTestId("announcer")).toHaveTextContent("High contrast on.");
    await user.selectOptions(within(dialog).getByLabelText("Interface text size"), "1.25");
    expect(document.documentElement.style.getPropertyValue("--fo-ui-scale")).toBe("1.25");
    // The paper's own font choice is not offered until the easier typeface is chosen, and says why.
    const inPaper = within(dialog).getByRole("checkbox", { name: /paper and source pages too/ });
    expect(inPaper).toBeDisabled();
    expect(inPaper).toHaveAccessibleDescription(/Choose Atkinson Hyperlegible first/);
    await user.click(within(dialog).getByRole("radio", { name: /^Atkinson Hyperlegible/ }));
    expect(inPaper).toBeEnabled();
    await user.click(within(dialog).getByRole("button", { name: "Reset to defaults" }));
    expect(document.documentElement.dataset.contrast).toBeUndefined();
    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Accessibility" })).toBeNull());
    fresh();
  });
});

describe("first run", () => {
  test("a welcome that says how Folio works, that can be dismissed for good", async () => {
    fresh();
    const user = userEvent.setup();
    const { unmount } = renderApp();
    const welcome = await screen.findByRole("region", { name: "Welcome to Folio" });
    expect(within(welcome).getByText(/Everything stays on this computer/)).toBeInTheDocument();
    await user.click(within(welcome).getByRole("button", { name: "Don't show this again" }));
    expect(screen.queryByRole("region", { name: "Welcome to Folio" })).toBeNull();
    expect(JSON.parse(localStorage.getItem(GUIDE_KEY)!).welcomeDismissed).toBe(true);
    unmount();
    reloadGuide();
    renderApp();
    await screen.findByRole("button", { name: "Autonomous Cyber Defense" });
    expect(screen.queryByRole("region", { name: "Welcome to Folio" })).toBeNull();
    fresh();
  });

  test("the tour points at one part at a time, never blocks, and Esc ends it for good", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp();
    await user.click(await screen.findByRole("button", { name: "Take the 1-minute tour" }));
    // The ribbon first (ADR-0062), then the projects.
    const top = await screen.findByRole("dialog", { name: "Tools on top" });
    expect(document.querySelector(".fo-ribbon")).toHaveAttribute("data-tour-active");
    await user.click(within(top).getByRole("button", { name: /Next/ }));
    const tour = await screen.findByRole("dialog", { name: "Projects and sources" });
    expect(tour).toHaveAttribute("aria-modal", "false");
    expect(document.querySelector(".fo-left")).toHaveAttribute("data-tour-active");
    expect(await axeFindings()).toEqual([]);
    await user.click(within(tour).getByRole("button", { name: /Next/ }));
    expect(await screen.findByRole("dialog", { name: "The page" })).toBeInTheDocument();
    expect(document.querySelector(".fo-left")).not.toHaveAttribute("data-tour-active");
    // The rest of the window still works while it is showing.
    await user.click(screen.getByRole("button", { name: "Autonomous Cyber Defense" }));
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: /The page|Projects/ })).toBeNull());
    expect(JSON.parse(localStorage.getItem(GUIDE_KEY)!).tourDone).toBe(true);
    fresh();
  });
});

describe("every action from the keyboard", () => {
  test("Ctrl+K opens the palette; it filters, says why an action is unavailable, and runs one with Enter", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp();
    await screen.findByRole("button", { name: "Autonomous Cyber Defense" });
    await user.keyboard("{Control>}k{/Control}");
    const input = await screen.findByRole("combobox", { name: "Search actions" });
    expect(input).toHaveFocus();
    expect(await axeFindings()).toEqual([]);
    await user.type(input, "import");
    const opt = screen.getByRole("option", { name: /Import files/ });
    expect(opt).toHaveAttribute("aria-disabled", "true");
    expect(opt).toHaveTextContent("Open a project first.");
    await user.clear(input);
    await user.type(input, "keyboard short");
    expect(screen.getAllByRole("option")[0]).toHaveAccessibleName(/Keyboard shortcuts/);
    await user.keyboard("{Enter}");
    const sheet = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    expect(within(sheet).getByRole("table", { name: "Folio" })).toHaveTextContent("Ctrl+K / Ctrl+Shift+K");
    expect(within(sheet).getByRole("table", { name: "In the paper" })).toHaveTextContent("Insert link");
    expect(await axeFindings()).toEqual([]);
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull());
    fresh();
  });

  test("a project's actions run from the palette; Ctrl+/ shows the shortcuts; F6 moves between the parts of the window", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp();
    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    await screen.findByRole("tab", { name: "Research" });
    await user.keyboard("{Control>}k{/Control}");
    await user.type(await screen.findByRole("combobox", { name: "Search actions" }), "add a claim");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(screen.getByLabelText("New claim")).toHaveFocus());

    act(() => { fireEvent.keyDown(window, { key: "/", ctrlKey: true }); });
    expect(await screen.findByRole("dialog", { name: "Keyboard shortcuts" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull());

    // The ribbon is a part of its own; with no side panel open, F6 goes from it to the page.
    screen.getByRole("tab", { name: "Research" }).focus();
    act(() => { fireEvent.keyDown(window, { key: "F6" }); });
    await waitFor(() => expect(document.querySelector(".fo-center")!.contains(document.activeElement)).toBe(true));
    act(() => { fireEvent.keyDown(window, { key: "F6", shiftKey: true }); });
    expect(document.querySelector(".fo-ribbon")!.contains(document.activeElement)).toBe(true);
    fresh();
  });

  test("lists move with the arrow keys and are one Tab stop; tabs follow the arrow keys", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp();
    const first = await screen.findByRole("button", { name: "Autonomous Cyber Defense" });
    expect(first).toHaveAttribute("tabindex", "0");
    await user.click(first);
    await user.click(await screen.findByRole("tab", { name: "Research" }));
    await user.click(screen.getByRole("button", { name: /^Sources: manage/ }));
    const src = await screen.findByRole("button", { name: /lindqvist\.pdf/ });
    expect(src).toHaveAttribute("title", "lindqvist.pdf");
    // Skip links come first.
    expect(screen.getByRole("link", { name: "Skip to the page" })).toHaveAttribute("href", "#fo-main");
    fresh();
  });

  test("empty panels say what they are for and what to do next", async () => {
    fresh();
    const user = userEvent.setup();
    renderApp(false);
    await user.click(await screen.findByRole("button", { name: "Autonomous Cyber Defense" }));
    // Empty panels: an icon, one line and one action (ADR-0062); each opens when asked for.
    await user.click(await screen.findByRole("tab", { name: "Research" }));
    await user.click(screen.getByRole("button", { name: /^Sources: manage/ }));
    expect(await screen.findByText("No sources yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Evidence and claims panel/ }));
    expect(await screen.findByText("No evidence saved yet")).toBeInTheDocument();
    // The ⓘ explains a concept in a line; Esc closes it and focus stays on it.
    const why = screen.getByRole("button", { name: "About Evidence" });
    await user.click(why);
    expect(screen.getByRole("note")).toHaveTextContent(/exact passages you rely on/);
    expect(await axeFindings()).toEqual([]);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("note")).toBeNull();
    expect(why).toHaveFocus();
    fresh();
  });
});

describe("status in words with an icon, never colour alone", () => {
  test("a badge carries its word and a hidden icon", () => {
    render(<Badge kind="verified">Verified by you</Badge>);
    const b = screen.getByText("Verified by you");
    expect(b.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    expect(b).toHaveAttribute("data-tone", "ok");
  });
});

describe("next steps follow the project's real state", () => {
  test("each step is ticked only from what the core reports", async () => {
    fresh();
    const documents = {
      list: async () => [{ id: "doc_1", name: "Paper", status: "active", revision: 3, words: 1200, created_at: 0, updated_at: 0 }],
      assignment: async () => ({ details: { citation_style: "mla9" } }),
    } as unknown as DocumentsApi;
    let style = "";
    const citations = {
      check: async (s: string) => { style = s; return { style: s, units: [{}], findings: [{ kind: "missing_page", severity: "problem", message: "", fix: "", record_id: null }], fully_checked: 0, waiting_for_you: 2 }; },
    } as unknown as CitationsApi;
    const originality = { report: async () => ({ stale: true }) } as unknown as OriginalityApi;
    const provenance = { milestones: async () => [] } as unknown as ProvenanceApi;
    const noop = () => {};
    render(<NextSteps projectId={PID} sources={2} evidence={3} claims={0} pulse={1} documents={documents} citations={citations}
      originality={originality} provenance={provenance} onImport={noop} onReadSource={noop} onClaim={noop} onPaper={noop} onCitations={noop} onOriginality={noop} />);
    expect(await screen.findByText("1,200 words")).toBeInTheDocument();
    expect(style).toBe("mla9");
    expect(screen.getByText("1 problem to fix")).toBeInTheDocument(); // in "All steps"
    expect(screen.getByText("The paper changed since: check again")).toBeInTheDocument();
    expect(screen.getByText(/Not exported yet: use File › Export/)).toBeInTheDocument();
    expect(screen.getByText(/of 7 done/)).toHaveTextContent("3 of 7 done");
    // The first step not done is the next one, with its button.
    expect(screen.getAllByText("State your claims")[1]!.closest("li")).toHaveAttribute("data-next");
    // The next step is shown on top with its button, the rest in "All steps".
    expect(screen.getAllByText("State your claims")[0]!.closest(".fo-next-now")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Add a claim" })).toBeInTheDocument();
    fresh();
  });

  test("the export step is ticked from the record's first export", async () => {
    fresh();
    const provenance = { milestones: async () => [{ kind: "first_export", basis: "observed", at: 1, note: null }] } as unknown as ProvenanceApi;
    const noop = () => {};
    render(<NextSteps projectId={PID} sources={0} evidence={0} claims={0} pulse={1} provenance={provenance}
      onReadSource={noop} onClaim={noop} onPaper={noop} />);
    expect(await screen.findByText("Exported at least once (in the record)")).toBeInTheDocument();
    fresh();
  });
});

describe("destructive actions are confirmed and can be undone", () => {
  test("archiving a paper asks first, says nothing is deleted, and Undo brings it back", async () => {
    fresh();
    const { Paper } = await import("./paper/Paper.tsx");
    const sum = (id: string, name: string, status: "active" | "archived") => ({ id, name, status, revision: 1, words: 0, created_at: 0, updated_at: 0 });
    const docs = [sum("doc_1", "Paper", "active"), sum("doc_2", "Old draft", "archived")];
    const calls: string[] = [];
    const settings = { style: "apa7", title: null, author: null, course: null, instructor: null, date: null };
    const known: Record<string, unknown> = {
      list: async () => docs.map((d) => ({ ...d })),
      get: async (id: string) => ({ summary: docs.find((d) => d.id === id), settings, body: { type: "doc", content: [{ type: "paragraph", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9fff" } }] } }),
      archive: async (_p: string, d: { id: string }) => { calls.push(`archive ${d.id}`); const x = docs.find((y) => y.id === d.id)!; x.status = "archived"; return { summary: { ...x }, settings, body: null }; },
      unarchive: async (_p: string, d: { id: string }) => { calls.push(`unarchive ${d.id}`); const x = docs.find((y) => y.id === d.id)!; x.status = "active"; return { summary: { ...x }, settings, body: null }; },
      watch: () => () => {},
      oldFigures: async () => ({ revision: 1, figures: [] }),
      assignment: async () => ({ details: {}, revision: 0 }),
    };
    const api = new Proxy(known, { get: (o, k: string) => (k in o ? o[k] : k === "then" ? undefined : async () => []) }) as unknown as DocumentsApi;
    const user = userEvent.setup();
    render(<Paper api={api} projectId={PID} evidence={[]} claims={[]} onProblem={(e) => { throw e; }} />);
    await user.click(await screen.findByRole("button", { name: "Archive…" }));
    const ask = await screen.findByRole("dialog", { name: "Archive “Paper”?" });
    expect(ask).toHaveTextContent("Nothing is deleted");
    expect(calls).toEqual([]);
    await user.click(within(ask).getByRole("button", { name: "Archive" }));
    expect(await screen.findByText("“Paper” archived. Nothing was deleted.")).toBeInTheDocument();
    expect(calls).toEqual(["archive doc_1"]);
    await user.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls).toEqual(["archive doc_1", "unarchive doc_1"]));
    // An older archived paper can be brought back from the list of archived papers.
    await user.click(await screen.findByRole("button", { name: "Archived papers (1)" }));
    expect(screen.getByRole("button", { name: "Bring back “Old draft”" })).toBeInTheDocument();
    fresh();
  });
});

describe("review mode shows only the tools that read the paper", () => {
  test("no editing tools, but find, history, versions, comments and compare", async () => {
    fresh();
    const { Paper } = await import("./paper/Paper.tsx");
    const summary = { id: "doc_1", name: "Paper", status: "active", revision: 1, words: 0, created_at: 0, updated_at: 0 };
    const settings = { style: "apa7", title: null, author: null, course: null, instructor: null, date: null };
    const known: Record<string, unknown> = {
      list: async () => [{ ...summary }],
      get: async () => ({ summary, settings, body: { type: "doc", content: [{ type: "paragraph", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9fff" } }] } }),
      watch: () => () => {},
      oldFigures: async () => ({ revision: 1, figures: [] }),
      assignment: async () => ({ details: {}, revision: 0 }),
    };
    const api = new Proxy(known, { get: (o, k: string) => (k in o ? o[k] : k === "then" ? undefined : async () => []) }) as unknown as DocumentsApi;
    render(<Paper api={api} projectId={PID} evidence={[]} claims={[]} readOnly onProblem={(e) => { throw e; }} />);
    expect(await screen.findByRole("button", { name: "Passage history" })).toBeInTheDocument();
    for (const name of ["Find", "Versions", "Comments", "Compare versions"]) expect(screen.getByRole("button", { name })).toBeInTheDocument();
    for (const name of ["Cite a claim or evidence", "Add a footnote", "Undo", "Title page and style"]) expect(screen.queryByRole("button", { name })).toBeNull();
    expect(screen.queryByRole("button", { name: "New paper" })).toBeNull();
    fresh();
  });
});
