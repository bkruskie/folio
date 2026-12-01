// Source details: the bibliographic record of one file in the Sources list — what kind of work
// it is and the details a reference needs. Nothing here is invented: what Folio found in the file
// itself (a PDF's document properties, a DOI or ISBN in its text) is shown as a suggestion the
// student uses or ignores; every field says where its value came from (the file, fetched online,
// typed by you) and whether you have checked it against the original; missing fields are listed
// in words; and the reference is previewed live, as typed, by the same engine as the reference
// list. Saving goes through `source.create` / `source.update`; checking through `source.verify`.
import { useCallback, useEffect, useMemo, useState } from "react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { Author } from "../contracts/Author";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import type { DetectedValue } from "../contracts/DetectedValue";
import type { FieldOrigin } from "../contracts/FieldOrigin";
import type { FileDetection } from "../contracts/FileDetection";
import type { ReferencePreview } from "../contracts/ReferencePreview";
import type { SourceFields } from "../contracts/SourceFields";
import type { SourceKind } from "../contracts/SourceKind";
import type { SourceView } from "../contracts/SourceView";
import { STYLES } from "../data/citations.ts";
import type { ResearchApi } from "../data/research.ts";
import { failureText } from "../data/transport.ts";
import "./sourcedetails.css";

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
  other: ["authors", "issued", "title", "container_title", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved"],
};
const ALL_FIELDS: FieldName[] = ["authors", "issued", "title", "container_title", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved"];

/** A field's name for this kind of source, as a student would call it. */
export function fieldLabel(kind: SourceKind, f: FieldName): string {
  switch (f) {
    case "authors": return kind === "image" ? "Creators" : kind === "personal" ? "Who (you or the person you spoke to)" : "Authors";
    case "issued": return kind === "personal" ? "Date" : "Publication date";
    case "title": return kind === "book_chapter" ? "Chapter title" : kind === "personal" ? "What it is" : "Title";
    case "container_title":
      return kind === "journal_article" ? "Journal" : kind === "book_chapter" ? "Book title" : kind === "web_page" ? "Website name" : kind === "image" ? "Where it appeared" : "Journal, book or site name";
    case "publisher": return kind === "report" ? "Publisher or organisation" : kind === "image" ? "Published by" : "Publisher";
    case "volume": return "Volume";
    case "issue": return "Issue";
    case "pages": return "Pages";
    case "doi": return "DOI";
    case "isbn": return "ISBN";
    case "url": return "Web address";
    case "retrieved": return "Date retrieved";
  }
}

const HINT: Partial<Record<FieldName, string>> = {
  issued: "YYYY, YYYY-MM or YYYY-MM-DD", pages: "e.g. 112-138", doi: "10.xxxx/…", isbn: "10 or 13 digits",
  url: "https://…", retrieved: "YYYY-MM-DD",
};

const ORIGIN_WORD: Record<FieldOrigin, string> = {
  file: "From the file", fetched: "Fetched online", typed: "Typed by you", assistant: "Suggested by the assistant",
};

/** The project's required style as a citation style (Chicago is author-date unless notes). */
export function citationStyleOf(d: DocumentStyle | null | undefined): CitationStyle {
  return d === "chicago17" ? "chicago17_author_date" : d ?? "apa7";
}

/** The details as they would be saved: trimmed, empty as unknown, blank author rows left out. */
export function cleanFields(f: SourceFields): SourceFields {
  const t = (v: string | null) => (v == null || !v.trim() ? null : v.trim());
  return {
    title: t(f.title), issued: t(f.issued), container_title: t(f.container_title), publisher: t(f.publisher),
    volume: t(f.volume), issue: t(f.issue), pages: t(f.pages), doi: t(f.doi), isbn: t(f.isbn), url: t(f.url),
    retrieved: t(f.retrieved),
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
function detectedFields(v: DetectedValue): SourceFields {
  if (v.field === "authors") return { ...EMPTY_FIELDS, authors: v.authors };
  return { ...EMPTY_FIELDS, [v.field]: v.value };
}
/** Is the form's value exactly what the file gives? */
export function sameAsDetected(form: SourceFields, v: DetectedValue): boolean {
  const name = v.field as FieldName;
  const want = valueKey(cleanFields(detectedFields(v)), name);
  return want !== "" && valueKey(cleanFields(form), name) === want;
}
const authorsWord = (a: Author[]) => a.map((x) => (x.given ? `${x.family}, ${x.given}` : x.family)).join("; ");

export function SourceDetails({ api, projectId, asset, style: initialStyle, onClose, onProblem }: {
  api: Pick<ResearchApi, "sources" | "createSource" | "updateSource" | "verifySource" | "detect" | "previewReference" | "watch">;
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
  }, [api, asset.id]);
  useEffect(() => {
    const stop = api.watch(() => void load(true));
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
  const fromFile = (found?.values ?? []).filter((v) => used.includes(v.field) && sameAsDetected(fields, v)).map((v) => v.field);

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
    try { adopt(await api.verifySource(projectId, saved, [f], yes)); } catch (e) { setError(failureText(e)); } finally { setBusy(false); }
  };

  /** What a field's value is now, in words: where it came from and whether it is checked. */
  const status = (f: FieldName) => {
    const now = valueKey(clean, f);
    const before = saved ? valueKey(saved.fields, f) : "";
    const state = saved?.field_states.find((s) => s.field === f);
    if (saved && now === before && state) {
      return (
        <span className="fo-sd-status">
          <span className="fo-tag" data-tone={state.origin === "typed" ? undefined : "info"}>{ORIGIN_WORD[state.origin]}</span>
          {state.verified
            ? <><span className="fo-tag" data-tone="ok">Verified by you</span> <button type="button" className="fo-link" disabled={busy} onClick={() => void verify(f, false)}>Undo</button></>
            : <><span className="fo-tag" data-tone="warn">Not verified</span> <button type="button" className="fo-link" disabled={busy}
                aria-label={`Mark ${fieldLabel(kind, f).toLowerCase()} verified`} onClick={() => void verify(f, true)}>Mark verified</button></>}
        </span>
      );
    }
    if (now === before) return null;
    if (!now) return <span className="fo-sd-status fo-muted">Removed when you save</span>;
    const det = found?.values.find((v) => v.field === f);
    const fileValue = det && used.includes(f) && sameAsDetected(fields, det);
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
        <p className="fo-muted">
          {saved ? "What a reference to this file needs. Check each detail against the original and mark it verified." : "No source details yet. Folio does not guess them: type what the original says, or use what Folio found in the file."}
        </p>
        {found && (found.values.length || found.notes.length) ? (
          <div className="fo-sd-found" role="group" aria-label="Found in the file">
            <div className="fo-label">Found in the file</div>
            {offers.length ? (
              <ul>
                {offers.map((v) => {
                  const inForm = sameAsDetected(fields, v);
                  return (
                    <li key={v.field}>
                      <span><strong>{fieldLabel(kind, v.field as FieldName)}:</strong> {v.value}
                        {v.field === "authors" ? <span className="fo-muted"> (read as {authorsWord(v.authors)})</span> : null}
                        <span className="fo-muted"> · {v.found_in}</span></span>
                      {inForm ? <span className="fo-tag" data-tone="info">In the details</span>
                        : <button type="button" className="fo-secondary" aria-label={`Use the ${fieldLabel(kind, v.field as FieldName).toLowerCase()} found in the file`} onClick={() => use(v)}>Use</button>}
                    </li>
                  );
                })}
              </ul>
            ) : null}
            {found.notes.map((n) => <p key={n} className="fo-muted">{n}</p>)}
            <p className="fo-muted">A suggestion is not part of the source until you use it, and it stays not verified until you check it.</p>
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
                    <input value={a.family} maxLength={1000} onChange={(e) => setAuthor(i, "family", e.target.value)} /></label>
                  <label className="fo-field"><span>Given names ({i + 1})</span>
                    <input value={a.given ?? ""} maxLength={1000} onChange={(e) => setAuthor(i, "given", e.target.value)} /></label>
                  <button type="button" className="fo-link" aria-label={`Remove author ${i + 1}`}
                    onClick={() => setFields((x) => ({ ...x, authors: x.authors.filter((_, j) => j !== i) }))}>Remove</button>
                </div>
              ))}
              <button type="button" className="fo-link" onClick={() => setFields((x) => ({ ...x, authors: [...x.authors, { family: "", given: null }] }))}>
                {fields.authors.length ? "Add another author" : "Add an author"}
              </button>
            </fieldset>
          ) : (
            <div key={f} className="fo-sd-row">
              <label className="fo-field">
                <span>{fieldLabel(kind, f)}</span>
                <input value={fields[f] ?? ""} maxLength={1000} placeholder={HINT[f]} onChange={(e) => setText(f, e.target.value)} />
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
          {error ? <p className="fo-sd-problem" role="alert">{error}</p> : null}
          {note ? <p className="fo-muted" role="status">{note}</p> : null}
          <div className="fo-dialog-actions">
            <button type="submit" className="fo-primary" disabled={busy || (!!saved && !dirty)}>{busy ? "Saving…" : saved ? "Save changes" : "Save source details"}</button>
          </div>
        </form>
      </>}
    </section>
  );
}
