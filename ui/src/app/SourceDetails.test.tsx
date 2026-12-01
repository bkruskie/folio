// Source details against a fake core: what the file says is offered, never filled in; fields say
// where they came from and whether they are checked; missing details are listed in words; the
// reference is previewed as typed; saving and checking send exactly the student's choices.
import { describe, expect, test } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { SourceDetails, cleanFields, sameAsDetected, EMPTY_FIELDS } from "./SourceDetails.tsx";
import { researchFrom } from "../data/research.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { SourceView } from "../contracts/SourceView";
import type { SourceFields } from "../contracts/SourceFields";
import type { AssetSummary } from "../contracts/AssetSummary";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const SID = "src_01a232ba910774afa1d223b5757c9fff";
const asset = { id: AID, name: "lindqvist-2024.pdf", media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted", extraction_error: null, segments: 2, revision: 1, created_at: 0 } as unknown as AssetSummary;

const REQUIRED = ["authors", "issued", "title", "container_title", "volume"] as const;
const LABEL: Record<string, string> = { authors: "author", issued: "publication date", title: "title", container_title: "journal, book or site name", volume: "volume" };

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  const previews: SourceFields[] = [];
  let source: SourceView | null = null;
  const view = (fields: SourceFields, states: SourceView["field_states"], revision: number): SourceView => ({
    id: SID, kind: "journal_article", fields, field_states: states, asset_id: AID, revision, created_at: 0, updated_at: 0,
    missing: REQUIRED.filter((f) => f === "authors" ? !fields.authors.length : !fields[f]).map((f) => LABEL[f]!),
    unverified: states.filter((s) => !s.verified).map((s) => s.field),
  });
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      const p = cmd.payload as { fields: SourceFields; from_file?: string[]; verified?: boolean };
      if (cmd.command_type === "source.create" || cmd.command_type === "source.update") {
        const states = (Object.keys(p.fields) as (keyof SourceFields)[])
          .filter((k) => k === "authors" ? p.fields.authors.length : p.fields[k])
          .map((k) => ({ field: k, origin: p.from_file?.includes(k) ? "file" as const : "typed" as const, verified: false }));
        source = view(p.fields, states, (source?.revision ?? 0) + 1);
        return source;
      }
      if (cmd.command_type === "source.verify" && source) {
        const f = (cmd.payload as { fields: string[] }).fields;
        source = view(source.fields, source.field_states.map((s) => f.includes(s.field) ? { ...s, verified: !!p.verified } : s), source.revision + 1);
        return source;
      }
      return {};
    },
    query: (async (name: string, args: { fields?: SourceFields; kind?: string }) => {
      switch (name) {
        case "sources.list": return source ? [source] : [];
        case "source.detect": return {
          asset_id: AID, notes: [],
          values: [
            { field: "title", value: "Designing Responsibility", authors: [], found_in: "the file's document properties" },
            { field: "authors", value: "A. Lindqvist", authors: [{ family: "Lindqvist", given: "A." }], found_in: "the file's document properties" },
          ],
        };
        case "reference.preview": {
          const f = args.fields!;
          previews.push(f);
          const missing = REQUIRED.filter((k) => k === "authors" ? !f.authors.length : !f[k]).map((k) => LABEL[k]!);
          if (f.issued && !/^\d{4}/.test(f.issued)) return { runs: [], text: "", in_text: "", missing: [], required_missing: missing, listed: true, problem: "Write the publication date as YYYY, YYYY-MM or YYYY-MM-DD." };
          const who = f.authors[0] ? `${f.authors[0].family}, ${f.authors[0].given ?? ""}` : "";
          return {
            runs: [{ text: `${who} (${f.issued ?? "n.d."}). ${f.title ?? ""}. `, italic: false }, { text: f.container_title ?? "", italic: true }],
            text: "", in_text: `(${f.authors[0]?.family ?? "Untitled"}, ${f.issued ?? "n.d."})`, missing, required_missing: missing, listed: true, problem: null,
          };
        }
        default: throw new Error(name);
      }
    }) as CoreTransport["query"],
  };
  return { t, sent, previews };
}

describe("Source details", () => {
  test("detected values are suggestions; using them, typing the rest, saving and verifying", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    const { container } = render(<SourceDetails api={researchFrom(t)} projectId={PID} asset={asset} onClose={() => {}} />);
    expect(await screen.findByText(/No source details yet/)).toBeInTheDocument();
    const found = screen.getByRole("group", { name: "Found in the file" });
    expect(within(found).getByText(/read as Lindqvist, A\./)).toBeInTheDocument();
    // Nothing is filled in by itself.
    expect(screen.getByLabelText("Title")).toHaveValue("");
    const missing = await screen.findByRole("note", { name: "Missing details" });
    expect(missing).toHaveTextContent("A reference to a journal article needs: author, publication date, title, journal, book or site name, volume.");

    await user.click(within(found).getByRole("button", { name: "Use the title found in the file" }));
    await user.click(within(found).getByRole("button", { name: "Use the authors found in the file" }));
    expect(screen.getByLabelText("Title")).toHaveValue("Designing Responsibility");
    expect(screen.getByLabelText("Family name or organisation (1)")).toHaveValue("Lindqvist");
    await user.type(screen.getByLabelText("Publication date"), "2024");
    await user.type(screen.getByLabelText("Journal"), "Journal of Illustrative Cyber Ethics");
    await user.type(screen.getByLabelText("Volume"), "3");
    await waitFor(() => expect(screen.getByTestId("reference-preview")).toHaveTextContent("Lindqvist, A. (2024). Designing Responsibility. Journal of Illustrative Cyber Ethics"));
    expect(screen.getByTestId("reference-preview").querySelector("em")).toHaveTextContent("Journal of Illustrative Cyber Ethics");
    await waitFor(() => expect(screen.queryByRole("note", { name: "Missing details" })).toBeNull());

    await user.click(screen.getByRole("button", { name: "Save source details" }));
    const made = sent.find((c) => c.command_type === "source.create")!;
    expect(made.payload).toEqual({
      kind: "journal_article", asset_id: AID, from_file: ["title", "authors"],
      fields: { ...EMPTY_FIELDS, title: "Designing Responsibility", authors: [{ family: "Lindqvist", given: "A." }], issued: "2024", container_title: "Journal of Illustrative Cyber Ethics", volume: "3" },
    });
    // Each field says where it came from and that it is not checked yet.
    const titleRow = (await screen.findByLabelText("Title")).closest(".fo-sd-row") as HTMLElement;
    expect(within(titleRow).getByText("From the file")).toBeInTheDocument();
    expect(within(titleRow).getByText("Not verified")).toBeInTheDocument();
    const dateRow = screen.getByLabelText("Publication date").closest(".fo-sd-row") as HTMLElement;
    expect(within(dateRow).getByText("Typed by you")).toBeInTheDocument();

    await user.click(within(titleRow).getByRole("button", { name: "Mark title verified" }));
    const v = sent.find((c) => c.command_type === "source.verify")!;
    expect(v.payload).toEqual({ fields: ["title"], verified: true });
    expect(v.target).toEqual({ record_id: SID, expected_revision: 1 });
    expect(await within(titleRow).findByText("Verified by you")).toBeInTheDocument();

    // Changing a value makes it the student's, unsaved, and it can no longer be verified as is.
    await user.clear(screen.getByLabelText("Title"));
    await user.type(screen.getByLabelText("Title"), "Designing responsibility");
    expect(within(titleRow).getByText("Typed by you · not saved yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    const up = sent.find((c) => c.command_type === "source.update")!;
    // Unchanged fields keep their origin and check in the core; only the new title is sent as typed.
    expect((up.payload as { from_file?: string[] }).from_file).toBeUndefined();
    expect((up.payload as { fields: SourceFields }).fields.title).toBe("Designing responsibility");
    expect(up.target).toEqual({ record_id: SID, expected_revision: 2 });

    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((x) => x.impact === "serious" || x.impact === "critical")).toEqual([]);
  });

  test("a value the core would refuse is said in words and nothing is previewed", async () => {
    const { t } = fakeCore();
    const user = userEvent.setup();
    render(<SourceDetails api={researchFrom(t)} projectId={PID} asset={asset} onClose={() => {}} />);
    await user.type(await screen.findByLabelText("Publication date"), "last spring");
    expect(await screen.findByText("Write the publication date as YYYY, YYYY-MM or YYYY-MM-DD.")).toBeInTheDocument();
    expect(screen.queryByTestId("reference-preview")).toBeNull();
  });

  test("the fields offered follow the kind, and a typed value is never hidden", async () => {
    const { t } = fakeCore();
    const user = userEvent.setup();
    render(<SourceDetails api={researchFrom(t)} projectId={PID} asset={asset} onClose={() => {}} />);
    await user.type(await screen.findByLabelText("Volume"), "3");
    await user.selectOptions(screen.getByLabelText("What kind of work is it?"), "web_page");
    expect(screen.getByLabelText("Website name")).toBeInTheDocument();
    expect(screen.getByLabelText("Date retrieved")).toBeInTheDocument();
    expect(screen.getByLabelText("Volume")).toHaveValue("3");
    expect(screen.queryByLabelText("ISBN")).toBeNull();
  });

  test("helpers: cleaning and matching what the file gives", () => {
    const f = cleanFields({ ...EMPTY_FIELDS, title: "  A  ", authors: [{ family: " ", given: "" }, { family: "Hale", given: " M. " }] });
    expect(f.title).toBe("A");
    expect(f.authors).toEqual([{ family: "Hale", given: "M." }]);
    const v = { field: "authors", value: "M. Hale", authors: [{ family: "Hale", given: "M." }], found_in: "x" };
    expect(sameAsDetected(f, v)).toBe(true);
    expect(sameAsDetected({ ...f, authors: [{ family: "Hale", given: "Morgan" }] }, v)).toBe(false);
  });
});
