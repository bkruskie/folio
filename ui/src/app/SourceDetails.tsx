// Source details: the bibliographic record of one file in the Sources list — what kind of work
// it is and the details a reference needs. Nothing here is invented: what Folio found in the file
// itself (a PDF's document properties, a DOI or ISBN in its text) is shown as a suggestion the
// student uses or ignores; every field says where its value came from (the file, fetched online,
// typed by you) and whether you have checked it against the original; missing fields are listed
// in words; and the reference is previewed live, as typed, by the same engine as the reference
// list. Saving goes through `source.create` / `source.update`; checking through `source.verify`.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Badge, type BadgeKind } from "../components/guide.tsx";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { Author } from "../contracts/Author";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import type { DetectedValue } from "../contracts/DetectedValue";
import type { DetectConfidence } from "../contracts/DetectConfidence";
import type { DetectedReference } from "../contracts/DetectedReference";
import type { SourceChange } from "../contracts/SourceChange";
import type { FieldOrigin } from "../contracts/FieldOrigin";
import type { FileDetection } from "../contracts/FileDetection";
import type { ReferencePreview } from "../contracts/ReferencePreview";
import type { SourceFields } from "../contracts/SourceFields";
import type { SourceKind } from "../contracts/SourceKind";
import type { SourceView } from "../contracts/SourceView";
import { STYLES } from "../data/citations.ts";
import type { ResearchApi } from "../data/research.ts";
import { failureText } from "../data/transport.ts";
import { MoreMenu } from "./MoreMenu.tsx";
import "./sourcedetails.css";
import { SourceMarks } from "./SourceMarks.tsx";
import { ReadingSummaryView } from "./sources/ReadingSummary.tsx";
import { sourceMgrApi } from "../data/sourcemgr.ts";
import { formatDateTime } from "../i18n/index.ts";

export type FieldName = keyof SourceFields;
type TextField = Exclude<FieldName, "authors">;

export const EMPTY_FIELDS: SourceFields = {
  title: null, authors: [], issued: null, container_title: null, publisher: null, volume: null,
  issue: null, pages: null, doi: null, isbn: null, url: null, retrieved: null,
};

export const KINDS: { kind: SourceKind; label: string }[] = [
  { kind: "journal_article", label: "Journal article" },
  { kind: "book", label: "Book" },
  { kind: "book_chapter", label: "Chapter in a book" },
  { kind: "report", label: "Report" },
  { kind: "web_page", label: "Web page" },
  { kind: "image", label: "Image, chart or figure" },
  { kind: "personal", label: "Your own notes or interview" },
  { kind: "dictionary_entry", label: "Dictionary or thesaurus entry (slang dictionaries too)" },
  { kind: "encyclopedia_entry", label: "Encyclopedia article (Wikipedia and others)" },
  { kind: "social_post", label: "Social-media post" },
  { kind: "other", label: "Something else" },
];
export const kindLabel = (k: SourceKind): string => KINDS.find((x) => x.kind === k)?.label ?? k;

/** The fields offered for each kind, in the order a reference reads them. A field that already
 *  has a value is always shown too, so nothing typed is ever hidden. */
export const FIELDS_BY_KIND: Record<SourceKind, FieldName[]> = {
  journal_article: ["authors", "issued", "title", "container_title", "volume", "issue", "pages", "doi", "url"],
  book: ["authors", "issued", "title", "publisher", "isbn", "doi", "url"],
  book_chapter: ["authors", "issued", "title", "container_title", "publisher", "pages", "isbn", "doi"],
  report: ["authors", "issued", "title", "publisher", "doi", "url"],
  web_page: ["authors", "issued", "title", "container_title", "url", "retrieved"],
  image: ["authors", "issued", "title", "publisher", "container_title", "url", "retrieved"],
  personal: ["authors", "issued", "title"],
  dictionary_entry: ["title", "container_title", "edition", "authors", "issued", "publisher", "pages", "url", "retrieved"],
  encyclopedia_entry: ["title", "container_title", "edition", "authors", "issued", "publisher", "pages", "url", "retrieved"],
  social_post: ["handle", "authors", "issued", "title", "container_title", "url", "retrieved"],
  other: ["authors", "issued", "title", "container_title", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved"],
};
const ALL_FIELDS: FieldName[] = ["authors", "issued", "title", "container_title", "edition", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved", "handle"];
const ENTRY_KINDS: SourceKind[] = ["dictionary_entry", "encyclopedia_entry"];

/** A field's name for this kind of source, as a student would call it. */
export function fieldLabel(kind: SourceKind, f: FieldName): string {
  switch (f) {
    case "authors": return kind === "image" ? "Creators" : kind === "personal" ? "Who (you or the person you spoke to)" : kind === "social_post" ? "Name of the person or group (if known)" : ENTRY_KINDS.includes(kind) ? "Authors (only if the entry names them)" : "Authors";
    case "issued": return kind === "personal" ? "Date" : kind === "social_post" ? "Date posted" : ENTRY_KINDS.includes(kind) ? "Date of the entry or revision" : "Publication date";
    case "title": return kind === "book_chapter" ? "Chapter title" : kind === "personal" ? "What it is" : kind === "social_post" ? "The post's words (the first 20 are used)" : kind === "dictionary_entry" ? "Word or phrase (headword)" : kind === "encyclopedia_entry" ? "Article title" : "Title";
    case "container_title":
      return kind === "social_post" ? "Platform (X, Instagram, TikTok…)" : kind === "journal_article" ? "Journal" : kind === "book_chapter" ? "Book title" : kind === "web_page" ? "Website name" : kind === "image" ? "Where it appeared"
        : kind === "dictionary_entry" ? "Dictionary (e.g. Wiktionary, Urban Dictionary)" : kind === "encyclopedia_entry" ? "Encyclopedia (e.g. Wikipedia)" : "Journal, book or site name";
    case "edition": return "Edition, version or revision";
    case "publisher": return kind === "report" ? "Publisher or organisation" : kind === "image" ? "Published by" : "Publisher";
    case "volume": return "Volume";
    case "issue": return "Issue";
    case "pages": return "Pages";
    case "doi": return "DOI";
    case "isbn": return "ISBN";
    case "url": return "Web address";
    case "retrieved": return kind === "social_post" ? "Date captured" : "Date retrieved";
    case "handle": return "Account handle (@name)";
  }
}

const HINT: Partial<Record<FieldName, string>> = {
  issued: "YYYY, YYYY-MM or YYYY-MM-DD", pages: "e.g. 112-138", doi: "10.xxxx/…", isbn: "10 or 13 digits",
  url: "https://…", retrieved: "YYYY-MM-DD", edition: "e.g. 11th ed. or 3.1", handle: "@name",
};

const ORIGIN_BADGE: Record<FieldOrigin, BadgeKind> = { file: "fromFile", fetched: "fromFile", typed: "typed", assistant: "ai" };
const ORIGIN_WORD: Record<FieldOrigin, string> = {
  file: "From the file", fetched: "Fetched online", typed: "Typed by you", assistant: "Suggested by the assistant",
};

/** The project's required style as a citation style (Chicago is author-date unless notes). */
export function citationStyleOf(d: DocumentStyle | null | undefined): CitationStyle {
  return d === "chicago17" ? "chicago17_author_date" : d ?? "apa7";
}

/** The details as they would be saved: trimmed, empty as unknown, blank author rows left out. */
export function cleanFields(f: SourceFields): SourceFields {
  const t = (v: string | null | undefined) => (v == null || !v.trim() ? null : v.trim());
  const handle = t(f.handle);
  return {
    ...(handle ? { handle } : {}),
    title: t(f.title), issued: t(f.issued), container_title: t(f.container_title), publisher: t(f.publisher),
    volume: t(f.volume), issue: t(f.issue), pages: t(f.pages), doi: t(f.doi), isbn: t(f.isbn), url: t(f.url),
    retrieved: t(f.retrieved),
    ...(t(f.edition ?? null) ? { edition: t(f.edition ?? null) as string } : {}),
    authors: f.authors
      .map((a) => ({ family: a.family.trim(), given: t(a.given) }))
      .filter((a) => a.family || a.given),
  };
}

/** A field's value as one comparable string ("" when unknown). */
export function valueKey(f: SourceFields, name: FieldName): string {
  if (name === "authors") return f.authors.length ? JSON.stringify(f.authors.map((a) => [a.family, a.given ?? null])) : "";
  return f[name] ?? "";
}
function detectedFields(v: Pick<DetectedValue, "field" | "value" | "authors">): SourceFields {
  if (v.field === "authors") return { ...EMPTY_FIELDS, authors: v.authors };
  return { ...EMPTY_FIELDS, [v.field]: v.value };
}
/** Is the form's value exactly what the file gives? */
export function sameAsDetected(form: SourceFields, v: Pick<DetectedValue, "field" | "value" | "authors">): boolean {
  const name = v.field as FieldName;
  const want = valueKey(cleanFields(detectedFields(v)), name);
  return want !== "" && valueKey(cleanFields(form), name) === want;
}
/** Words for a detected value Folio has no source field for (shown for information). */
const INFO_LABEL: Record<string, string> = {
  issn: "ISSN", arxiv: "arXiv identifier", pmid: "PubMed ID (PMID)", pmcid: "PubMed Central ID (PMCID)",
  rights: "Rights", credit: "Credit", created: "Date the file or picture was made", received: "Received",
  accepted: "Accepted", keywords: "Keywords", subject: "Subject", description: "Description", language: "Language",
  company: "Organisation in the file's properties",
};
const CONFIDENCE_WORD: Record<DetectConfidence, string> = {
  high: "Declared for citing", medium: "Stated in the file", low: "A guess by a stated rule",
};
const isField = (f: string): f is FieldName => (ALL_FIELDS as string[]).includes(f);
export const detectedLabel = (kind: SourceKind, f: string): string => (isField(f) ? fieldLabel(kind, f) : INFO_LABEL[f] ?? f);
const showValue = (v: string | null | undefined) => (v == null || v === "" ? "(empty)" : v.startsWith("[{") ? authorsWord(JSON.parse(v) as Author[]) : v);

const authorsWord = (a: Author[]) => a.map((x) => (x.given ? `${x.family}, ${x.given}` : x.family)).join("; ");

export function SourceDetails({ api, projectId, asset, style: initialStyle, onClose, onProblem }: {
  api: Pick<ResearchApi, "sources" | "createSource" | "updateSource" | "verifySource" | "detect" | "previewReference" | "watch">
    & Partial<Pick<ResearchApi, "lookAgain" | "sourceHistory" | "addReference" | "markSource">>;
  projectId: string;
  asset: AssetSummary;
  /** The project's citation style (from the assignment), if stated. */
  style?: CitationStyle | undefined;
  onClose: () => void;
  onProblem?: (e: unknown) => void;
}) {
  const [saved, setSaved] = useState<SourceView | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [kind, setKind] = useState<SourceKind>(asset.media_type.startsWith("image/") ? "image" : "journal_article");
  const [fields, setFields] = useState<SourceFields>(EMPTY_FIELDS);
  const [used, setUsed] = useState<string[]>([]);
  const [found, setFound] = useState<FileDetection | null>(null);
  const [style, setStyle] = useState<CitationStyle>(initialStyle ?? "apa7");
  const [preview, setPreview] = useState<ReferencePreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [history, setHistory] = useState<{ field: FieldName; changes: SourceChange[] } | null>(null);
  const [detectTick, setDetectTick] = useState(0);

  useEffect(() => { if (initialStyle) setStyle(initialStyle); }, [initialStyle]);

  const adopt = useCallback((s: SourceView | null) => {
    setSaved(s);
    if (s) { setKind(s.kind); setFields({ ...EMPTY_FIELDS, ...s.fields }); }
    setUsed([]);
  }, []);

  // The saved record for this file (the first one registered for it), and what the file says.
  const load = useCallback(async (keepForm: boolean) => {
    try {
      const all = await api.sources();
      const s = all.find((x) => x.asset_id === asset.id) ?? null;
      if (keepForm) setSaved(s); else adopt(s);
      setLoaded(true);
    } catch (e) { setError(failureText(e)); onProblem?.(e); setLoaded(true); }
  }, [api, asset.id, adopt, onProblem]);
  useEffect(() => { setLoaded(false); setNote(null); setError(null); void load(false); }, [load]);
  useEffect(() => {
    let live = true;
    api.detect(asset.id).then((d) => { if (live) setFound(d); }, () => { if (live) setFound(null); });
    return () => { live = false; };
  }, [api, asset.id, detectTick]);
  useEffect(() => {
    const stop = api.watch(() => { void load(true); setDetectTick((n) => n + 1); });
    return () => stop();
  }, [api, load]);

  // The reference as typed, redrawn shortly after each change.
  const clean = useMemo(() => cleanFields(fields), [fields]);
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      api.previewReference(style, kind, clean).then((p) => { if (live) setPreview(p); }, (e) => { if (live) setError(failureText(e)); });
    }, 200);
    return () => { live = false; clearTimeout(t); };
  }, [api, style, kind, clean]);

  const shown = useMemo(() => {
    const list = FIELDS_BY_KIND[kind];
    const extra = ALL_FIELDS.filter((f) => !list.includes(f) && (valueKey(fields, f) !== "" || (saved && valueKey(saved.fields, f) !== "")));
    return [...list, ...extra];
  }, [kind, fields, saved]);

  const setText = (f: TextField, v: string) => setFields((x) => ({ ...x, [f]: v }));
  const setAuthor = (i: number, part: keyof Author, v: string) =>
    setFields((x) => ({ ...x, authors: x.authors.map((a, j) => (j === i ? { ...a, [part]: v } : a)) }));
  const use = (v: DetectedValue) => {
    setFields((x) => ({ ...x, ...(v.field === "authors" ? { authors: v.authors } : { [v.field]: v.value }) }));
    setUsed((u) => (u.includes(v.field) ? u : [...u, v.field]));
  };

  const dirty = !saved || saved.kind !== kind || ALL_FIELDS.some((f) => valueKey(clean, f) !== valueKey(saved.fields, f));
  const fromFile = [...new Set((found?.values ?? []).filter((v) => v.usable && used.includes(v.field) && sameAsDetected(fields, v)).map((v) => v.field))];

  const save = async () => {
    setBusy(true); setError(null); setNote(null);
    try {
      const v = saved
        ? await api.updateSource(projectId, saved, kind, clean, fromFile)
        : await api.createSource(projectId, kind, clean, asset.id, fromFile);
      adopt(v);
      setNote("Saved. Fields you changed are marked not verified until you check them.");
    } catch (e) { setError(failureText(e)); } finally { setBusy(false); }
  };
  const verify = async (f: FieldName, yes: boolean) => {
    if (!saved) return;
    setBusy(true); setError(null);
    try {
      const v = await api.verifySource(projectId, saved, [f], yes);
      // Keep anything the student is typing; take the saved record's checks.
      if (dirty) setSaved(v); else adopt(v);
      if (!yes) setNote(`Check taken back for ${fieldLabel(kind, f).toLowerCase()}: you can change it now. Both steps are kept in the record.`);
    } catch (e) { setError(failureText(e)); } finally { setBusy(false); }
  };
  const showHistory = async (f: FieldName) => {
    if (!saved || !api.sourceHistory) return;
    try {
      const all = await api.sourceHistory(saved.id);
      setHistory({ field: f, changes: all.filter((c) => c.changes.some((x) => x.field === f)) });
    } catch (e) { setError(failureText(e)); }
  };
  const lookAgain = async () => {
    if (!api.lookAgain) return;
    setError(null);
    try { await api.lookAgain(projectId, asset.id); setDetectTick((n) => n + 1); setNote("Folio is reading the file's details again from its stored original. What you typed or verified is not changed."); }
    catch (e) { setError(failureText(e)); }
  };
  const addReference = async (r: DetectedReference) => {
    if (!api.addReference) return;
    setBusy(true); setError(null);
    try { await api.addReference(projectId, r.kind, r.fields, asset.id, r.index); setDetectTick((n) => n + 1); setNote(`Added “${r.fields.title ?? r.label}” to your sources. Its details are from the file and not verified yet.`); }
    catch (e) { setError(failureText(e)); } finally { setBusy(false); }
  };
  const isVerified = (f: FieldName) => !!saved?.field_states.find((s) => s.field === f)?.verified && valueKey(saved.fields, f) === valueKey(clean, f);
  /** The rare changes to a saved field: take back its check, see its history. */
  const fieldMenu = (f: FieldName) => saved && saved.field_states.some((s) => s.field === f) ? (
    <MoreMenu label={`More for ${fieldLabel(kind, f).toLowerCase()}`} items={[
      ...(isVerified(f) ? [{ label: "Un-verify to change it", onSelect: () => void verify(f, false) }] : []),
      ...(api.sourceHistory ? [{ label: "History of this detail", onSelect: () => void showHistory(f) }] : []),
    ]} />
  ) : null;

  /** What a field's value is now, in words: where it came from and whether it is checked. */
  const status = (f: FieldName) => {
    const now = valueKey(clean, f);
    const before = saved ? valueKey(saved.fields, f) : "";
    const state = saved?.field_states.find((s) => s.field === f);
    if (saved && now === before && state) {
      return (
        <span className="fo-sd-status">
          <Badge kind={ORIGIN_BADGE[state.origin]}>{ORIGIN_WORD[state.origin]}</Badge>
          {state.verified
            ? <Badge kind="verified">Verified by you</Badge>
            : <><Badge kind="unverified">Not verified</Badge> <button type="button" className="fo-link" disabled={busy}
                aria-label={`Mark ${fieldLabel(kind, f).toLowerCase()} verified`} onClick={() => void verify(f, true)}>Mark verified</button></>}
          {fieldMenu(f)}
        </span>
      );
    }
    if (now === before) return null;
    if (!now) return <span className="fo-sd-status fo-muted">Removed when you save</span>;
    const fileValue = used.includes(f) && (found?.values ?? []).some((v) => v.field === f && v.usable && sameAsDetected(fields, v));
    return <span className="fo-sd-status fo-muted">{fileValue ? "From the file" : "Typed by you"} · not saved yet</span>;
  };

  const offers = found?.values ?? [];
  return (
    <section className="fo-sd" aria-labelledby="fo-sd-h">
      <div className="fo-sd-head">
        <h2 id="fo-sd-h">Source details</h2>
        <span className="fo-muted">{asset.name}</span>
        <span className="fo-grow" />
        <button type="button" className="fo-link" onClick={onClose}>Close</button>
      </div>
      {!loaded ? <p className="fo-muted">Loading…</p> : <>
        {saved && api.markSource ? <SourceMarks source={saved} onSave={async (m, n) => {
          try { adopt(await api.markSource!(projectId, saved, m, n)); } catch (e) { setError(failureText(e)); }
        }} /> : null}
        <p className="fo-muted">
          {saved ? "What a reference to this file needs. Check each detail against the original and mark it verified." : "No source details yet. Folio does not guess them: type what the original says, or use what Folio found in the file."}
        </p>
        {found ? (
          <div className="fo-sd-found" role="group" aria-label="Found in the file">
            <div className="fo-sd-found-head">
              <span className="fo-label">Found in the file</span>
              <span className="fo-muted">
                {found.looking ? "Reading the file again…" : found.detected_at != null ? `Read ${formatDateTime(new Date(Number(found.detected_at)))}` : "Not read with the current detection yet"}
              </span>
              <span className="fo-grow" />
              {api.lookAgain ? <button type="button" className="fo-link" disabled={found.looking} onClick={() => void lookAgain()}>Look again</button> : null}
            </div>
            {(found.conflicts ?? []).map((c) => (
              <p key={c.field} className="fo-sd-conflict" role="note">
                The file gives different {detectedLabel(kind, c.field).toLowerCase()} values in different places ({c.values.map((v) => `“${v}”`).join(", ")}). Folio does not pick one: check the original.
              </p>
            ))}
            {offers.length ? (
              <ul>
                {offers.map((v, i) => {
                  const inForm = v.usable && sameAsDetected(fields, v);
                  const label = detectedLabel(kind, v.field);
                  return (
                    <li key={`${v.field}-${i}`}>
                      <span><strong>{label}:</strong> {v.value}
                        {v.field === "authors" ? <span className="fo-muted"> (read as {authorsWord(v.authors)})</span> : null}
                        {v.raw ? <span className="fo-muted"> (written “{v.raw}”)</span> : null}
                        <span className="fo-muted"> · {v.found_in}</span>
                        {" "}<span className="fo-tag" data-tone={v.confidence === "high" ? "ok" : v.confidence === "low" ? "warn" : undefined}>{CONFIDENCE_WORD[v.confidence]}</span></span>
                      {!v.usable ? <span className="fo-muted">For information</span>
                        : inForm ? <span className="fo-tag" data-tone="info">In the details</span>
                        : <button type="button" className="fo-secondary" aria-label={`Use the ${label.toLowerCase()} found in ${v.found_in}`} onClick={() => use(v)}>Use</button>}
                    </li>
                  );
                })}
              </ul>
            ) : null}
            {found.references?.length ? (
              <div className="fo-sd-refs" role="group" aria-label="Entries in this reference file">
                <div className="fo-label">{found.references.length === 1 ? "1 entry" : `${found.references.length} entries`} in this reference file</div>
                <ul>
                  {found.references.map((r) => (
                    <li key={r.index}>
                      <span><strong>{r.fields.title ?? r.label}</strong>
                        <span className="fo-muted"> · {authorsWord(r.fields.authors) || "no author"} · {r.fields.issued ?? "no date"} · {kindLabel(r.kind)} · {r.found_in}</span>
                        {r.skipped.length ? <span className="fo-muted"> · not used: {r.skipped.join("; ")}</span> : null}</span>
                      {r.already ? <span className="fo-tag" data-tone="info">In your sources</span>
                        : api.addReference ? <button type="button" className="fo-secondary" disabled={busy} aria-label={`Add “${r.fields.title ?? r.label}” as a source`} onClick={() => void addReference(r)}>Add as a source</button> : null}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
            {found.notes.map((n) => <p key={n} className="fo-muted">{n}</p>)}
            <p className="fo-muted">A suggestion is not part of the source until you use it, and it stays not verified until you check it.</p>
          </div>
        ) : null}
        {history ? (
          <div className="fo-sd-history" role="group" aria-label={`History of ${fieldLabel(kind, history.field).toLowerCase()}`}>
            <div className="fo-sd-found-head">
              <span className="fo-label">History of {fieldLabel(kind, history.field).toLowerCase()}</span>
              <span className="fo-grow" />
              <button type="button" className="fo-link" onClick={() => setHistory(null)}>Close history</button>
            </div>
            <ul className="fo-history">
              {history.changes.map((c, i) => c.changes.filter((x) => x.field === history.field).map((x) => (
                <li key={`${i}-${x.field}`}>
                  {formatDateTime(new Date(Number(c.at)))} · {c.actor === "user" ? "you" : c.actor === "system" ? "Folio" : "the assistant"}:{" "}
                  {x.before !== x.after ? <>{x.before != null ? <><del>{showValue(x.before)}</del> → </> : null}{showValue(x.after)}</> : null}
                  {x.verified_before !== x.verified_after ? (x.verified_after ? " marked verified" : " check taken back") : null}
                </li>
              )))}
            </ul>
          </div>
        ) : null}
        <form className="fo-sd-form" onSubmit={(e) => { e.preventDefault(); void save(); }}>
          <label className="fo-field">
            <span>What kind of work is it?</span>
            <select value={kind} onChange={(e) => setKind(e.target.value as SourceKind)}>
              {KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label}</option>)}
            </select>
          </label>
          {shown.map((f) => f === "authors" ? (
            <fieldset key={f} className="fo-sd-authors">
              <legend>{fieldLabel(kind, f)} {status(f)}</legend>
              {fields.authors.map((a, i) => (
                <div key={i} className="fo-sd-author">
                  <label className="fo-field"><span>Family name or organisation ({i + 1})</span>
                    <input value={a.family} maxLength={1000} readOnly={isVerified("authors")} onChange={(e) => setAuthor(i, "family", e.target.value)} /></label>
                  <label className="fo-field"><span>Given names ({i + 1})</span>
                    <input value={a.given ?? ""} maxLength={1000} readOnly={isVerified("authors")} onChange={(e) => setAuthor(i, "given", e.target.value)} /></label>
                  <button type="button" className="fo-link" disabled={isVerified("authors")} aria-label={`Remove author ${i + 1}`}
                    onClick={() => setFields((x) => ({ ...x, authors: x.authors.filter((_, j) => j !== i) }))}>Remove</button>
                </div>
              ))}
              <button type="button" className="fo-link" disabled={isVerified("authors")} onClick={() => setFields((x) => ({ ...x, authors: [...x.authors, { family: "", given: null }] }))}>
                {fields.authors.length ? "Add another author" : "Add an author"}
              </button>
            </fieldset>
          ) : (
            <div key={f} className="fo-sd-row">
              <label className="fo-field">
                <span>{fieldLabel(kind, f)}</span>
                <input value={fields[f] ?? ""} maxLength={1000} placeholder={HINT[f]} readOnly={isVerified(f)}
                  aria-describedby={isVerified(f) ? "fo-sd-verified-hint" : undefined} onChange={(e) => setText(f, e.target.value)} />
              </label>
              {status(f)}
            </div>
          ))}
          {preview && (preview.required_missing.length || preview.missing.length) ? (
            <div className="fo-sd-missing" role="note" aria-label="Missing details">
              {preview.required_missing.length ? <p>A reference to a {kindLabel(kind).toLowerCase()} needs: {preview.required_missing.join(", ")}. Missing details stay missing until you add them.</p> : null}
              {preview.missing.filter((m) => !preview.required_missing.includes(m)).length
                ? <p>{STYLES.find((s) => s.id === style)?.label} also asks for: {preview.missing.filter((m) => !preview.required_missing.includes(m)).join(", ")}.</p> : null}
            </div>
          ) : null}
          <div className="fo-sd-preview" aria-live="polite">
            <div className="fo-sd-preview-head">
              <span className="fo-label">Reference preview</span>
              <label className="fo-sd-style"><span className="fo-muted">Style</span>
                <select value={style} onChange={(e) => setStyle(e.target.value as CitationStyle)} aria-label="Preview style">
                  {STYLES.map((s) => <option key={s.id} value={s.id}>{s.label}</option>)}
                </select>
              </label>
            </div>
            {!preview ? <p className="fo-muted">Drawing…</p>
              : preview.problem ? <p className="fo-sd-problem" role="alert">{preview.problem}</p>
              : <>
                <p className="fo-sd-entry" data-testid="reference-preview">{preview.runs.map((r, i) => (r.italic ? <em key={i}>{r.text}</em> : <span key={i}>{r.text}</span>))}</p>
                <p className="fo-muted">In the text: {preview.in_text || "—"}{preview.listed ? "" : " · cited in the text only, not listed in the references"}</p>
              </>}
            <p className="fo-muted">As typed{saved && dirty ? ", not saved yet" : ""}. Nothing is filled in for you.</p>
          </div>
          {saved?.field_states.some((x) => x.verified) ? (
            <p id="fo-sd-verified-hint" className="fo-muted">A verified detail is kept as checked. To change one (rarely needed), choose ⋯ then “Un-verify to change it”; both steps are kept in the record.</p>
          ) : null}
          {error ? <p className="fo-sd-problem" role="alert">{error}</p> : null}
          {note ? <p className="fo-muted" role="status">{note}</p> : null}
          <div className="fo-dialog-actions">
            <button type="submit" className="fo-primary" disabled={busy || (!!saved && !dirty)}>{busy ? "Saving…" : saved ? "Save changes" : "Save source details"}</button>
          </div>
        </form>
        {saved && sourceMgrApi() ? <ReadingSummaryView api={sourceMgrApi()!} sourceId={saved.id} /> : null}
      </>}
    </section>
  );
}
