// The Reference panel against a fake core: look-ups show meanings with their source and licence,
// online services are refused while strict isolation is on, entries are kept as sources, packs are
// listed with licence and fingerprint, and a synonym is applied only by a click, recorded as a
// thesaurus change, and never inside a quotation. The panels pass axe.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import axe from "axe-core";
import { paperExtensions } from "../paper/Paper.tsx";
import { pendingOrigins } from "../paper/extensions.ts";
import type { DictionaryLookup } from "../../contracts/DictionaryLookup";
import type { PacksOverview } from "../../contracts/PacksOverview";
import type { PackView } from "../../contracts/PackView";
import type { ReferenceWork } from "../../contracts/ReferenceWork";
import type { ThesaurusResult } from "../../contracts/ThesaurusResult";
import { requestLookup, type ReferenceApi } from "../../data/reference.ts";
import { ReferencePanel } from "./ReferencePanel.tsx";
import { PacksScreen } from "./PacksScreen.tsx";
import { SynonymsPanel, applySynonym, selectedWord } from "./Synonyms.tsx";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });

const S1 = "seg_01a232ba910774afa1d223b5757c9f01";
const S2 = "seg_01a232ba910774afa1d223b5757c9f02";
const S3 = "seg_01a232ba910774afa1d223b5757c9f03";

const WORK: ReferenceWork = {
  id: "wordnet-3.1", kind: "dictionary", name: "WordNet", edition: "3.1", publisher: "Princeton University", issued: "2011",
  licence: "WordNet 3.1 licence (permissive; notice kept)", licence_url: null, attribution: "WordNet 3.1 © 2006 Princeton University.", url: null,
};

const DOG: DictionaryLookup = {
  query: "dogs", spelling: null, did_you_mean: [], work: WORK,
  entries: [{ lemma: "dog", class: "noun", form_of: "plural of “dog”", inflections: [{ label: "plural", form: "dogs" }],
    senses: [{ id: "wn31:1", number: 1, definition: "a member of the genus Canis", examples: ["the dog barked all night"], category: "animal",
      labels: [{ kind: "usage", text: "colloquialism" }], synonyms: ["domestic dog"], antonyms: [], broader: ["canine"], narrower: [], similar: [], related: [] }] }],
};

const PACK: PackView = {
  id: "wiktionary-en", kind: "dictionary", name: "Wiktionary (en), extracted by kaikki.org", version: "2026-11-20", language: "en",
  licence: "CC BY-SA 4.0 and GFDL", licence_url: null, attribution: "Wiktionary contributors", publisher: "Wikimedia Foundation",
  source_url: null, data_date: "2026-11-20", entries: 4, fingerprint: "9d89abc", file_name: "wiktionary-en.folio-dict", size_bytes: 20480,
  installed_at: 1, spelling: false, problem: null,
};

function overview(strict: boolean): PacksOverview {
  return {
    installed: [PACK], strict_isolation: strict, built_in: WORK,
    sources: [{ id: "kaikki", kind: "dictionary", name: "Wiktionary (English)", description: "Definitions with slang labels.", licence: "CC BY-SA 4.0", page_url: "https://kaikki.org/dictionary/English/", steps: ["Download it."] }],
    online: [{ id: "urban_dictionary", name: "Urban Dictionary", kind: "slang", caution: "Crowd-sourced, informal and contested.", how: "Opens in your web browser." }],
  };
}

type Fake = { [K in keyof ReferenceApi]-?: ReturnType<typeof vi.fn> } & ReferenceApi;
function fakeApi(strict = true): Fake {
  return {
    define: vi.fn(async () => DOG),
    thesaurus: vi.fn(),
    packs: vi.fn(async () => overview(strict)),
    wordnetLicence: vi.fn(async () => "WordNet Release 3.0 licence text"),
    lookupInPack: vi.fn(async () => ({ pack: PACK, query: "dogs", url: null, entries: [{ word: "dogs", pos: "noun", etymology: null, forms: [], pronunciations: [],
      senses: [{ glosses: ["Feet (sample)."], labels: ["slang"], examples: [] }] }] })),
    searchArticles: vi.fn(),
    article: vi.fn(),
    openOnline: vi.fn(async () => ({ url: "https://www.urbandictionary.com/define.php?term=dogs" })),
    removePack: vi.fn(async () => ({})),
    setSpelling: vi.fn(async () => ({})),
    keep: vi.fn(async () => ({ source: {} as never, asset_id: "ast_1" })),
  } as unknown as Fake;
}

async function noAxeViolations(el: HTMLElement) {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
  expect(r.violations.map((v) => v.id)).toEqual([]);
}

describe("Reference panel", () => {
  test("a look-up shows meanings, forms, labels, the pack's slang label and every source's licence", async () => {
    const api = fakeApi();
    const { container } = render(<ReferencePanel api={api} projectId="prj_1" />);
    fireEvent.change(screen.getByLabelText("Look up", { selector: "input" }), { target: { value: "dogs" } });
    fireEvent.click(screen.getByRole("button", { name: "Look up" }));
    await screen.findByText("a member of the genus Canis");
    expect(screen.getByText(/is the plural of/)).toBeInTheDocument();
    expect(screen.getByText("colloquialism")).toBeInTheDocument();
    expect(screen.getByText("slang")).toBeInTheDocument();
    expect(screen.getByText(/WordNet 3.1 © 2006/)).toBeInTheDocument();
    expect(screen.getByText(/CC BY-SA 4.0 and GFDL/)).toBeInTheDocument();
    // A synonym is a link to look it up.
    fireEvent.click(screen.getByRole("button", { name: "Synonyms: domestic dog. Look it up" }));
    await waitFor(() => expect(api.define).toHaveBeenLastCalledWith("domestic dog"));
    await noAxeViolations(container);
  });

  test("online services are refused while strict isolation is on, and opened in the browser when allowed", async () => {
    const strict = fakeApi(true);
    const { unmount } = render(<ReferencePanel api={strict} projectId="prj_1" initial="rizz" />);
    const btn = await screen.findByRole("button", { name: /Open “rizz” in Urban Dictionary/ });
    expect(btn).toBeDisabled();
    expect(screen.getByText(/Crowd-sourced, informal and contested/)).toBeInTheDocument();
    unmount();
    const open = fakeApi(false);
    render(<ReferencePanel api={open} projectId="prj_1" initial="rizz" />);
    fireEvent.click(await screen.findByRole("button", { name: /Open “rizz” in Urban Dictionary/ }));
    await waitFor(() => expect(open.openOnline).toHaveBeenCalledWith("urban_dictionary", "rizz"));
    expect(await screen.findByText(/Folio Capture/)).toBeInTheDocument();
  });

  test("an entry is kept as a source, and a look-up asked for elsewhere is shown", async () => {
    const api = fakeApi();
    render(<ReferencePanel api={api} projectId="prj_1" />);
    act(() => requestLookup({ term: "dogs", from: "source" }));
    await screen.findByText("a member of the genus Canis");
    fireEvent.click(screen.getAllByRole("button", { name: /Keep as a source/ })[0]!);
    await waitFor(() => expect(api.keep).toHaveBeenCalledWith({ type: "dictionary", word: "dogs" }));
    expect(await screen.findByText(/is now a source in this project/)).toBeInTheDocument();
  });
});

const ENC: PackView = { ...PACK, id: "zim-wikipedia-en", kind: "encyclopedia", name: "Wikipedia (test)", licence: "CC BY-SA 4.0",
  attribution: "Wikipedia: content by Wikipedia", fingerprint: "0707:abc", file_name: "wikipedia_en.zim" };

function article(title: string, path: string, paragraphs: string[], links: { paragraph: number; start: number; end: number; path: string }[] = []) {
  return { pack: ENC, title, path, redirected_from: null, snapshot_date: "2026-11-01", revision: null, url: null, truncated: false,
    sections: [{ heading: null, level: 0, paragraphs, links, images: [] }] };
}

describe("Encyclopedia in the Reference panel", () => {
  test("titles and articles that use the words are listed apart, and links inside an article open other articles", async () => {
    const api = fakeApi();
    api.packs = vi.fn(async () => ({ ...overview(true), installed: [ENC] }));
    api.searchArticles = vi.fn(async () => ({ pack: ENC, query: "flint", hits: [], more: false }));
    api.searchArticleText = vi.fn(async () => ({ pack: ENC, query: "flint", more: false, coverage: "Titles: all 2 articles. Words: the opening of every article.",
      hits: [{ title: "Albany, Georgia", path: "Albany,_Georgia", snippet: "Albany is a city on the \u0002Flint\u0003 River." }] }));
    const ray = article("Ray Charles", "Ray_Charles", ["An American singer born in Albany."], [{ paragraph: 0, start: 27, end: 33, path: "Albany,_Georgia" }]);
    const albany = article("Albany, Georgia", "Albany,_Georgia", ["Albany is a city on the Flint River."]);
    api.article = vi.fn(async (_p: string, path: string) => (path === "Ray_Charles" ? ray : albany));
    const { container } = render(<ReferencePanel api={api} projectId="prj_1" initial="flint" />);
    expect(await screen.findByText("Articles that use these words")).toBeInTheDocument();
    expect(screen.getByText("Flint").tagName).toBe("MARK");
    expect(screen.getByText(/Folio's own index/)).toBeInTheDocument();
    await noAxeViolations(container);
    // Open an article, follow a link in it, and come back.
    api.searchArticles = vi.fn(async () => ({ pack: ENC, query: "ray", hits: [{ title: "Ray Charles", path: "Ray_Charles" }], more: false }));
    fireEvent.change(screen.getByLabelText("Look up", { selector: "input" }), { target: { value: "ray" } });
    fireEvent.click(screen.getByRole("button", { name: "Look up" }));
    fireEvent.click(await screen.findByRole("button", { name: "Ray Charles" }));
    const link = await screen.findByRole("button", { name: "Albany: open this article" });
    expect(link.closest("p")?.textContent).toBe("An American singer born in Albany.");
    fireEvent.click(link);
    await waitFor(() => expect(api.article).toHaveBeenLastCalledWith("zim-wikipedia-en", "Albany,_Georgia"));
    expect(await screen.findByRole("heading", { name: /Albany, Georgia/ })).toBeInTheDocument();
    await noAxeViolations(container);
    fireEvent.click(screen.getByRole("button", { name: "Back to “Ray Charles”" }));
    expect(await screen.findByRole("heading", { name: /Ray Charles/ })).toBeInTheDocument();
  });
});

describe("Packs screen", () => {
  test("lists licence, attribution and fingerprint; removing asks first; spelling is per paper", async () => {
    const api = fakeApi(false);
    render(<PacksScreen api={api} projectId="prj_1" documentId="doc_1" onClose={() => {}} />);
    expect(await screen.findByText(/Fingerprint/)).toBeInTheDocument();
    expect(screen.getByText("9d89abc")).toBeInTheDocument();
    expect(screen.getByText(/Licence: CC BY-SA 4.0 and GFDL/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: /spelling check/ }));
    await waitFor(() => expect(api.setSpelling).toHaveBeenCalledWith("prj_1", "doc_1", "wiktionary-en", true));
    fireEvent.click(screen.getByRole("button", { name: /Remove Wiktionary/ }));
    expect(api.removePack).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(api.removePack).toHaveBeenCalledWith("wiktionary-en"));
    fireEvent.click(screen.getByRole("button", { name: /Open download page/ }));
    await waitFor(() => expect(api.openOnline).toHaveBeenCalledWith("kaikki", ""));
  });
});

function makeEditor(content: JSONContent[]) {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}

const body = (): JSONContent[] => [
  { type: "paragraph", attrs: { segmentId: S1 }, content: [{ type: "text", text: "The researchers ran a survey." }] },
  { type: "blockquote", attrs: { segmentId: S2 }, content: [{ type: "paragraph", attrs: { segmentId: S3 }, content: [{ type: "text", text: "A huge mistake." }] }] },
];

function select(e: Editor, word: string, nth = 0) {
  let found = -1;
  let seen = 0;
  e.state.doc.descendants((n, pos) => {
    if (found >= 0 || !n.isText) return;
    const i = n.text!.indexOf(word);
    if (i >= 0) { if (seen === nth) found = pos + i; seen += 1; }
  });
  e.view.dispatch(e.state.tr.setSelection(TextSelection.create(e.state.doc, found, found + word.length)));
}

const ran = (over: Partial<ThesaurusResult> = {}): ThesaurusResult => ({
  word: "ran", lemma: "run", class_here: "verb", form_here: "past tense", quoted: false, refusal: null, work: WORK,
  groups: [
    { sense_id: "wn31:5", class: "verb", definition: "direct or control", example: null, fits: true, cautions: ["“run” has 41 meanings as a verb."],
      options: [{ word: "operate", replacement: "operated", cautions: [] }, { word: "go", replacement: "went", cautions: ["Close in meaning, not the same."] }] },
    { sense_id: "wn31:9", class: "noun", definition: "a score in baseball", example: null, fits: false, cautions: ["In this sentence it reads as a verb."],
      options: [{ word: "tally", replacement: "tally", cautions: [] }] },
  ], ...over,
});

describe("Synonyms in the paper", () => {
  test("the selected word is read as the core reads its passage", () => {
    const e = makeEditor(body());
    select(e, "ran");
    const s = selectedWord(e.state);
    expect(s).toMatchObject({ passage: "The researchers ran a survey.", start: 16, end: 19, word: "ran", blockQuote: false });
    select(e, "huge");
    expect(selectedWord(e.state)).toMatchObject({ word: "huge", blockQuote: true });
    e.view.dispatch(e.state.tr.setSelection(TextSelection.create(e.state.doc, 2)));
    expect(typeof selectedWord(e.state)).toBe("string");
  });

  test("a synonym is applied by a click and recorded as a thesaurus change; other meanings cannot be applied", async () => {
    const e = makeEditor(body());
    select(e, "ran");
    const api = fakeApi();
    api.thesaurus.mockResolvedValue(ran());
    const { container } = render(<SynonymsPanel editor={e as never} api={api} />);
    const op = await screen.findByRole("button", { name: /operated/ });
    expect(screen.getByRole("button", { name: /tally/ })).toBeDisabled();
    expect(api.thesaurus).toHaveBeenCalledWith({ passage: "The researchers ran a survey.", start: 16, end: 19, block_quote: false });
    await noAxeViolations(container);
    fireEvent.click(op);
    expect(e.state.doc.textContent).toContain("The researchers operated a survey.");
    expect(pendingOrigins(e)).toContainEqual({ segment_id: S1, origin: { type: "thesaurus", word: "ran", replacement: "operated", sense: "wn31:5" } });
    expect(await screen.findByText(/records it as a thesaurus change/)).toBeInTheDocument();
  });

  test("a word in a quotation is never replaced", async () => {
    const e = makeEditor(body());
    select(e, "huge");
    const api = fakeApi();
    api.thesaurus.mockResolvedValue({ ...ran(), word: "huge", quoted: true, refusal: "“huge” is inside a quotation. Folio never changes quoted words." });
    render(<SynonymsPanel editor={e as never} api={api} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("inside a quotation");
    for (const b of screen.getAllByRole("button", { name: /operated|went|tally/ })) expect(b).toBeDisabled();
    expect(e.state.doc.textContent).toContain("A huge mistake.");
  });

  test("a stale selection is not replaced", () => {
    const e = makeEditor(body());
    select(e, "ran");
    const s = selectedWord(e.state);
    if (typeof s === "string") throw new Error(s);
    e.view.dispatch(e.state.tr.insertText("walked", s.from, s.to));
    expect(applySynonym(e.state, s, "operated", "wn31:5")).toBeNull();
  });
});
