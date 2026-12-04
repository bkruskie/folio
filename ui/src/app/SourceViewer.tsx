// The source viewer: read a source page by page, highlight passages (exact place, a colour by
// role), write notes on a highlight or a page, turn a highlight into evidence in one step, set a
// source aside or bring it back, and open a second source beside the first to compare and save
// evidence from either. Pages read by OCR say so. The process record gets kind and ids only:
// source opened, a page in view for two seconds, highlights, set aside / back in use, compared.
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { HighlightColour } from "../contracts/HighlightColour";
import type { HighlightView } from "../contracts/HighlightView";
import type { SourceAnnotations } from "../contracts/SourceAnnotations";
import type { SourceNoteView } from "../contracts/SourceNoteView";
import { MoreMenu } from "./MoreMenu.tsx";
import { meaningOf, useMeanings } from "./sources/words.ts";
import { COLOURS, PageDwell, piecesOf, type AnnotationsApi } from "../data/annotations.ts";
import type { ProvenanceApi } from "../data/provenance.ts";
import { placeOf, type ResearchApi } from "../data/research.ts";
import type { SourcesApi } from "../data/sources.ts";
import type { VisionApi } from "../data/vision.ts";
import "./sourceviewer.css";
import { referenceApi, requestLookup } from "../data/reference.ts";
import { formatDateTime } from "../i18n/index.ts";
import { markConcept, useConceptStore } from "./learning/conceptStore.ts";
import { ConceptPin, conceptsMetIn } from "./learning/ConceptPin.tsx";

const KIND_WORD: Record<EvidenceKind, string> = {
  quote: "Quote", paraphrase: "Paraphrase", statistic: "Statistic", figure: "Figure", observation: "Your observation",
};
const SAVE_KINDS: EvidenceKind[] = ["quote", "paraphrase", "statistic"];
/** Reasons offered for setting a source aside (the core keeps the words given). */
const ASIDE_REASONS = ["Not relevant", "Not reliable", "Duplicate", "For later"];

const clip = (s: string, n = 60) => (Array.from(s).length > n ? Array.from(s).slice(0, n).join("") + "…" : s);

export interface SourceViewerProps {
  projectId: string;
  /** The source chosen in the sources list. */
  reading: AssetText;
  assets: AssetSummary[];
  sources: SourcesApi;
  research: ResearchApi | null | undefined;
  provenance?: ProvenanceApi | null | undefined;
  annotations?: AnnotationsApi | null | undefined;
  vision?: VisionApi | null | undefined;
  onNotice: (text: string) => void;
  onProblem: (e: unknown) => void;
  /** Evidence was saved: reload the evidence list. */
  onSaved: () => void;
}

/** One source, or two side by side. */
export function SourceViewer(props: SourceViewerProps) {
  const { projectId, reading, assets, sources, provenance, onProblem } = props;
  const [other, setOther] = useState<AssetText | null>(null);
  useEffect(() => { setOther((o) => (o && o.asset.id === reading.asset.id ? null : o)); }, [reading.asset.id]);

  const compare = async (id: string) => {
    if (!id) return;
    try {
      const t = await sources.text(id);
      setOther(t);
      if (provenance) {
        void provenance.research(projectId, { type: "source_opened", asset_id: id }).catch(() => {});
        void provenance.research(projectId, { type: "sources_compared", asset_ids: [reading.asset.id, id], note: null }).catch(() => {});
      }
    } catch (e) { onProblem(e); }
  };
  const candidates = assets.filter((a) => a.id !== reading.asset.id && a.extraction === "extracted");

  const picker = !other && candidates.length ? (
    <label className="fo-compare-pick">
      <span className="fo-muted">Compare with</span>
      <select value="" onChange={(e) => void compare(e.target.value)} aria-label="Compare with another source">
        <option value="">Choose a source…</option>
        {candidates.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
      </select>
    </label>
  ) : null;

  if (!other) return <SourcePane {...props} text={reading} extra={picker} />;
  return (
    <div className="fo-compare" role="group" aria-label="Sources side by side">
      <SourcePane {...props} text={reading} extra={null} />
      <SourcePane {...props} text={other} extra={<button className="fo-link" onClick={() => setOther(null)}>Close comparison</button>} />
    </div>
  );
}

/** A selection inside one passage, as character offsets in the source's extracted text. */
interface Picked { start: number; end: number; words: string }

function SourcePane({ projectId, text, research, provenance, annotations, vision, onNotice, onProblem, onSaved, extra }: SourceViewerProps & { text: AssetText; extra: ReactNode }) {
  const meanings = useMeanings();
  const assetId = text.asset.id;
  const box = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [marks, setMarks] = useState<SourceAnnotations | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [aside, setAside] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [reason, setReason] = useState(ASIDE_REASONS[0]!);
  const [ocrPages, setOcrPages] = useState<number[]>([]);

  const pages = useMemo(() => {
    const out: { page: number | null; segs: AssetText["segments"] }[] = [];
    for (const s of text.segments) {
      const last = out[out.length - 1];
      if (last && last.page === s.locator.page) last.segs.push(s);
      else out.push({ page: s.locator.page, segs: [s] });
    }
    return out;
  }, [text]);

  const loadMarks = useCallback(async () => {
    if (!annotations) return;
    try { setMarks(await annotations.list(assetId)); } catch (e) { onProblem(e); }
  }, [annotations, assetId, onProblem]);
  const loadUse = useCallback(async () => {
    if (!provenance) return;
    try { setAside((await provenance.sources()).find((u) => u.asset_id === assetId)?.set_aside ?? null); } catch { /* shown elsewhere */ }
  }, [provenance, assetId]);

  useEffect(() => { setPicked(null); setChosen(null); void loadMarks(); void loadUse(); }, [loadMarks, loadUse]);
  useEffect(() => {
    if (!annotations) return;
    const stop = annotations.watch(() => void loadMarks());
    return () => stop();
  }, [annotations, loadMarks]);
  useEffect(() => {
    let live = true;
    setOcrPages([]);
    if (vision && text.asset.media_type === "application/pdf") {
      vision.visual(assetId).then((v) => { if (live) setOcrPages(v?.ocr_pages ?? []); }, () => {});
    }
    return () => { live = false; };
  }, [vision, assetId, text.asset.media_type]);

  // Pages viewed: a page counts once it has been in view for two seconds (once per opening).
  useEffect(() => {
    const root = box.current;
    if (!provenance || !root || typeof IntersectionObserver === "undefined") return;
    const dwell = new PageDwell(2_000);
    const io = new IntersectionObserver((entries) => {
      const now = Date.now();
      for (const e of entries) {
        const page = Number((e.target as HTMLElement).dataset.page);
        if (page > 0) dwell.seen(page, e.isIntersecting, now);
      }
    }, { rootMargin: "-20% 0px -20% 0px" });
    root.querySelectorAll<HTMLElement>("section[data-page]").forEach((s) => io.observe(s));
    const timer = setInterval(() => {
      for (const page of dwell.due(Date.now())) {
        void provenance.research(projectId, { type: "page_viewed", asset_id: assetId, page }).catch(() => {});
      }
    }, 500);
    return () => { io.disconnect(); clearInterval(timer); };
  }, [provenance, projectId, assetId, pages]);

  // Where the student first met a concept in this source (ADR-0062): a small mark at the passage.
  const { concepts, api: conceptsOn } = useConceptStore();
  const met = useMemo(() => conceptsMetIn(concepts, assetId), [concepts, assetId]);
  const visible = useMemo(() => (marks?.highlights ?? []).filter((h) => !h.removed), [marks]);
  const removedCount = (marks?.highlights.filter((h) => h.removed).length ?? 0) + (marks?.notes.filter((n) => n.removed).length ?? 0);
  const selected = visible.find((h) => h.id === chosen) ?? null;
  const notesOf = (hid: string | null) => (marks?.notes ?? []).filter((n) => !n.removed && n.highlight_id === hid);

  const onSelect = () => {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) { setPicked(null); return; }
    const r = sel.getRangeAt(0);
    const para = (n: Node | null) => (n instanceof Element ? n : n?.parentElement)?.closest<HTMLElement>("[data-start]") ?? null;
    const a = para(r.startContainer), b = para(r.endContainer);
    if (!a || a !== b || !box.current?.contains(a)) { setPicked(null); return; }
    const base = Number(a.dataset.start);
    // Count characters (code points) from the passage's start, through any highlight marks.
    const upTo = (node: Node, offset: number) => {
      const pre = document.createRange();
      pre.selectNodeContents(a);
      pre.setEnd(node, offset);
      return Array.from(pre.toString()).length;
    };
    const start = base + upTo(r.startContainer, r.startOffset);
    const end = base + upTo(r.endContainer, r.endOffset);
    if (end <= start) { setPicked(null); return; }
    setPicked({ start, end, words: r.toString() });
  };

  const done = (message: string) => {
    setPicked(null);
    window.getSelection()?.removeAllRanges();
    onNotice(message);
  };
  const save = async (kind: EvidenceKind) => {
    if (!research || !picked) return;
    try {
      const e = await research.capture(projectId, assetId, picked.start, picked.end, kind);
      done(`Saved as ${KIND_WORD[e.kind].toLowerCase()}: ${placeOf(e)}.`);
      onSaved();
    } catch (e) { onProblem(e); }
  };
  const highlight = async (colour: HighlightColour) => {
    if (!annotations || !picked) return;
    try {
      const h = await annotations.add(projectId, assetId, picked.start, picked.end, colour);
      done(h.page != null ? `Highlighted on page ${h.page}.` : "Highlighted.");
      setChosen(h.id);
      await loadMarks();
    } catch (e) { onProblem(e); }
  };
  const act = async (f: () => Promise<unknown>, message?: string) => {
    try { await f(); if (message) onNotice(message); await loadMarks(); } catch (e) { onProblem(e); }
  };
  const toEvidence = async (h: HighlightView, kind: EvidenceKind) => {
    if (!annotations) return;
    try {
      const r = await annotations.toEvidence(projectId, h, kind);
      onNotice(`Saved as ${KIND_WORD[r.evidence.kind].toLowerCase()}: ${placeOf(r.evidence)}.`);
      onSaved();
      await loadMarks();
    } catch (e) { onProblem(e); }
  };
  const setAsideNow = async (why: string | null) => {
    if (!provenance) return;
    try {
      await provenance.research(projectId, why ? { type: "source_set_aside", asset_id: assetId, reason: why } : { type: "source_restored", asset_id: assetId });
      setAsking(false);
      onNotice(why ? `Set aside: ${why}.` : "Back in use.");
      await loadUse();
    } catch (e) { onProblem(e); }
  };
  const show = (h: HighlightView) => {
    setChosen(h.id);
    box.current?.querySelector<HTMLElement>(`[data-hl="${h.id}"]`)?.scrollIntoView?.({ block: "center" });
  };

  return (
    <div className="fo-reader" role="region" aria-label={`Source: ${text.asset.name}`}>
      <div className="fo-reader-head">
        <strong>{text.asset.name}</strong>
        <span className="fo-muted">Original kept · {text.asset.sha256.slice(0, 12)}</span>
      </div>
      <div className="fo-reader-tools">
        {provenance ? (aside ? <>
          <span className="fo-tag" data-tone="warn">Set aside: {aside}</span>
          <button className="fo-link" onClick={() => void setAsideNow(null)}>Back in use</button>
        </> : asking ? (
          <form className="fo-aside-form" onSubmit={(e) => { e.preventDefault(); void setAsideNow(reason); }}>
            <label className="fo-muted" htmlFor={`fo-aside-${assetId}`}>Why set it aside?</label>
            <select id={`fo-aside-${assetId}`} value={reason} onChange={(e) => setReason(e.target.value)}>
              {ASIDE_REASONS.map((r) => <option key={r}>{r}</option>)}
            </select>
            <button type="submit" className="fo-link">Set aside</button>
            <button type="button" className="fo-link" onClick={() => setAsking(false)}>Cancel</button>
          </form>
        ) : <button className="fo-link" onClick={() => setAsking(true)}>Set aside…</button>) : null}
        <span className="fo-grow" />
        {extra}
      </div>
      {ocrPages.length ? (
        <p className="fo-muted fo-ocr-note">
          {ocrPages.length === 1 ? `Page ${ocrPages[0]} was` : `Pages ${ocrPages.join(", ")} were`} read by OCR (no text layer). OCR text is less certain than a text layer: check it against the page.
        </p>
      ) : null}
      {picked ? (
        <div className="fo-pickbar" role="toolbar" aria-label="Save the selected passage">
          <span className="fo-muted">Save “{clip(picked.words)}” as</span>
          {SAVE_KINDS.map((k) => <button key={k} onClick={() => void save(k)}>{KIND_WORD[k]}</button>)}
          {referenceApi() && picked.words.trim().length <= 100 ? <button onClick={() => requestLookup({ term: picked.words.trim(), from: "source" })}>Look up</button> : null}
          {conceptsOn && Array.from(picked.words.trim()).length <= 200 ? <button onClick={() => {
            const { start, end, words } = picked;
            setPicked(null);
            window.getSelection()?.removeAllRanges();
            void markConcept(words, { type: "source", asset_id: assetId, char_start: start, char_end: end, page: null });
          }}>Mark as a concept</button> : null}
          {annotations ? <>
            <span className="fo-muted">or highlight</span>
            {COLOURS.map((c) => (
              <button key={c.colour} className="fo-swatch-button" aria-label={`Highlight: ${meaningOf(meanings, c.colour)}`} data-tip={meaningOf(meanings, c.colour)} onClick={() => void highlight(c.colour)}>
                <span className="fo-swatch" data-colour={c.colour} aria-hidden="true" />
              </button>
            ))}
          </> : null}
        </div>
      ) : null}
      {selected && annotations ? (
        <HighlightBar h={selected} notes={notesOf(selected.id)} onClose={() => setChosen(null)}
          onEvidence={(k) => void toEvidence(selected, k)}
          onColour={(c) => void act(() => annotations.recolour(projectId, selected, c))}
          onRemove={() => void act(() => annotations.remove(projectId, selected), "Highlight removed (kept in the record).").then(() => setChosen(null))}
          onNote={(t) => act(() => annotations.addNote(projectId, assetId, { highlightId: selected.id }, t), "Note added.")}
          onRemoveNote={(n) => void act(() => annotations.removeNote(projectId, n), "Note removed (kept in the record).")}
          onEditNote={(n, t) => act(() => annotations.editNote(projectId, n, t), "Note changed. Its earlier wording is kept.")} />
      ) : null}
      {annotations && marks ? (
        <MarksList marks={marks} visible={visible} removedCount={removedCount} pages={pages.map((p) => p.page).filter((p): p is number => p != null)}
          onShow={show}
          onNote={(where, t) => act(() => annotations.addNote(projectId, assetId, where, t), "Note added.")}
          onRemoveNote={(n) => void act(() => annotations.removeNote(projectId, n), "Note removed (kept in the record).")}
          onEditNote={(n, t) => act(() => annotations.editNote(projectId, n, t), "Note changed. Its earlier wording is kept.")} />
      ) : null}
      <div className="fo-page" ref={box} data-asset-id={assetId} onMouseUp={onSelect} onKeyUp={onSelect}>
        {pages.map((p, i) => (
          <section key={i} data-page={p.page ?? undefined} aria-label={p.page != null ? `Page ${p.page}` : "Text"}>
            {p.page != null ? (
              <div className="fo-pageno">Page {p.page}{ocrPages.includes(p.page) ? <span className="fo-ocr-mark"> · read by OCR</span> : null}</div>
            ) : null}
            {p.segs.map((s) => (
              <p key={s.seq} data-start={s.locator.char_start}>
                {met.filter((m) => s.locator.char_start <= m.at && m.at < s.locator.char_end).map((m) => <ConceptPin key={m.concept.id} c={m.concept} />)}
                {visible.length === 0 ? s.text : piecesOf(s.text, s.locator.char_start, visible).map((piece, k) => piece.highlight ? (
                  <mark key={k} className="fo-mark" data-colour={piece.highlight.colour} data-hl={piece.highlight.id}
                    data-evidence={piece.highlight.evidence_id ? "true" : undefined}
                    data-chosen={piece.highlight.id === chosen ? "true" : undefined}
                    onClick={() => setChosen(piece.highlight!.id)}>{piece.text}</mark>
                ) : piece.text)}
              </p>
            ))}
          </section>
        ))}
      </div>
    </div>
  );
}

/** The chosen highlight: save it as evidence, change its colour, note it, or remove it. */
function HighlightBar({ h, notes, onClose, onEvidence, onColour, onRemove, onNote, onRemoveNote, onEditNote }: {
  h: HighlightView; notes: SourceNoteView[]; onClose: () => void; onEvidence: (k: EvidenceKind) => void;
  onColour: (c: HighlightColour) => void; onRemove: () => void; onNote: (text: string) => Promise<void>;
  onRemoveNote: (n: SourceNoteView) => void; onEditNote: (n: SourceNoteView, text: string) => Promise<void>;
}) {
  const meanings = useMeanings();
  const [note, setNote] = useState("");
  return (
    <div className="fo-hlbar" role="toolbar" aria-label="Chosen highlight">
      <div className="fo-hlbar-row">
        <span className="fo-swatch" data-colour={h.colour} aria-hidden="true" />
        <span className="fo-hlbar-words">“{clip(h.text, 80)}”</span>
        <span className="fo-muted">{h.page != null ? `Page ${h.page}` : `Line ${h.line_start}`}</span>
        <span className="fo-grow" />
        <button className="fo-link" onClick={onClose}>Close</button>
      </div>
      <div className="fo-hlbar-row">
        {h.evidence_id ? <span className="fo-tag" data-tone="ok">Saved as evidence</span> : <>
          <span className="fo-muted">Not evidence. Save as</span>
          {SAVE_KINDS.map((k) => <button key={k} className="fo-chip" onClick={() => onEvidence(k)}>{KIND_WORD[k]}</button>)}
        </>}
        <span className="fo-grow" />
        <span className="fo-muted">Colour</span>
        {COLOURS.map((c) => (
          <button key={c.colour} className="fo-swatch-button" aria-label={meaningOf(meanings, c.colour)} data-tip={meaningOf(meanings, c.colour)} aria-pressed={h.colour === c.colour} onClick={() => onColour(c.colour)}>
            <span className="fo-swatch" data-colour={c.colour} aria-hidden="true" />
          </button>
        ))}
        <button className="fo-link" onClick={onRemove}>Remove highlight</button>
      </div>
      {notes.length ? <ul className="fo-notes">{notes.map((n) => <NoteItem key={n.id} n={n} onRemove={onRemoveNote} onEdit={onEditNote} />)}</ul> : null}
      <form className="fo-note-form" onSubmit={(e) => { e.preventDefault(); if (note.trim()) void onNote(note.trim()).then(() => setNote("")); }}>
        <label className="fo-sr" htmlFor={`fo-hlnote-${h.id}`}>Note on this highlight</label>
        <textarea id={`fo-hlnote-${h.id}`} rows={2} maxLength={4000} value={note} onChange={(e) => setNote(e.target.value)} placeholder="Note on this highlight" />
        <button type="submit" className="fo-chip" disabled={!note.trim()}>Add note</button>
      </form>
    </div>
  );
}

/** A note: removing hides it (kept); rewording is rare, tucked in ⋯, and keeps every earlier
 *  wording, shown under the note. */
function NoteItem({ n, prefix = "", onRemove, onEdit }: {
  n: SourceNoteView; prefix?: string; onRemove: (n: SourceNoteView) => void; onEdit: (n: SourceNoteView, text: string) => Promise<void>;
}) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(n.text);
  const [showEarlier, setShowEarlier] = useState(false);
  const earlier = n.earlier ?? [];
  return (
    <li className="fo-note">
      {editing ? (
        <form className="fo-note-form" aria-label="Change the note's wording" onSubmit={(e) => {
          e.preventDefault();
          if (text.trim() && text.trim() !== n.text) void onEdit(n, text.trim()).then(() => setEditing(false));
        }}>
          <label className="fo-sr" htmlFor={`fo-note-edit-${n.id}`}>New wording</label>
          <textarea id={`fo-note-edit-${n.id}`} rows={2} maxLength={4000} value={text} onChange={(e) => setText(e.target.value)} />
          <span className="fo-muted">The earlier wording is kept in the note's history.</span>
          <button type="button" className="fo-link" onClick={() => { setEditing(false); setText(n.text); }}>Cancel</button>
          <button type="submit" className="fo-chip" disabled={!text.trim() || text.trim() === n.text}>Save wording</button>
        </form>
      ) : (
        <span>{prefix}{n.text}{earlier.length ? <span className="fo-muted"> (changed)</span> : null}</span>
      )}
      <button className="fo-link" aria-label={`Remove note: ${clip(n.text, 30)}`} onClick={() => onRemove(n)}>Remove</button>
      <MoreMenu label="More for this note" items={[
        { label: "Change the wording…", onSelect: () => { setText(n.text); setEditing(true); } },
        ...(earlier.length ? [{ label: showEarlier ? "Hide earlier wordings" : `Show earlier wordings (${earlier.length})`, onSelect: () => setShowEarlier((v) => !v) }] : []),
      ]} />
      {showEarlier && earlier.length ? (
        <ul className="fo-history" aria-label="Earlier wordings">
          {earlier.map((e, i) => <li key={i}><del>{e.text}</del> · replaced {formatDateTime(new Date(Number(e.replaced_at)))}</li>)}
        </ul>
      ) : null}
    </li>
  );
}

/** Every highlight and note in this source, in reading order, and a form for page notes. */
function MarksList({ marks, visible, removedCount, pages, onShow, onNote, onRemoveNote, onEditNote }: {
  marks: SourceAnnotations; visible: HighlightView[]; removedCount: number; pages: number[];
  onShow: (h: HighlightView) => void; onNote: (where: { page?: number }, text: string) => Promise<void>;
  onRemoveNote: (n: SourceNoteView) => void; onEditNote: (n: SourceNoteView, text: string) => Promise<void>;
}) {
  const meanings = useMeanings();
  const [where, setWhere] = useState("");
  const [text, setText] = useState("");
  const live = marks.notes.filter((n) => !n.removed);
  const removedHighlights = new Set(marks.highlights.filter((h) => h.removed).map((h) => h.id));
  const pageNotes = live.filter((n) => n.highlight_id == null);
  const count = visible.length + live.filter((n) => !n.highlight_id || !removedHighlights.has(n.highlight_id)).length;
  const formId = `fo-pagenote-${marks.asset_id}`;
  return (
    <details className="fo-marks">
      <summary>Highlights and notes ({count})</summary>
      {visible.length === 0 && pageNotes.length === 0 ? <p className="fo-muted">Select a passage to highlight it, or add a note below.</p> : null}
      <ul className="fo-marks-list" aria-label="Highlights">
        {visible.map((h) => (
          <li key={h.id}>
            <button className="fo-mark-item" onClick={() => onShow(h)}>
              <span className="fo-swatch" data-colour={h.colour} aria-hidden="true" />
              <span className="fo-sr">{meaningOf(meanings, h.colour)}: </span>
              <span>“{clip(h.text, 70)}”</span>
              <span className="fo-muted">{h.page != null ? `p. ${h.page}` : `l. ${h.line_start}`}</span>
            </button>
            {h.evidence_id ? <span className="fo-tag" data-tone="ok">Evidence</span> : null}
            {live.some((n) => n.highlight_id === h.id) ? (
              <ul className="fo-notes">{live.filter((n) => n.highlight_id === h.id).map((n) => <NoteItem key={n.id} n={n} onRemove={onRemoveNote} onEdit={onEditNote} />)}</ul>
            ) : null}
          </li>
        ))}
      </ul>
      {pageNotes.length ? (
        <ul className="fo-notes" aria-label="Notes on pages">
          {pageNotes.map((n) => (
            <NoteItem key={n.id} n={n} prefix={n.page != null ? `Page ${n.page}: ` : "Whole source: "} onRemove={() => onRemoveNote(n)} onEdit={onEditNote} />
          ))}
        </ul>
      ) : null}
      {removedCount ? <p className="fo-muted">{removedCount} removed (hidden here, kept in the record).</p> : null}
      <form className="fo-note-form" onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim()) return;
        void onNote(where ? { page: Number(where) } : {}, text.trim()).then(() => setText(""));
      }}>
        <label className="fo-muted" htmlFor={`${formId}-where`}>Note on</label>
        <select id={`${formId}-where`} value={where} onChange={(e) => setWhere(e.target.value)}>
          <option value="">The whole source</option>
          {pages.map((p) => <option key={p} value={String(p)}>Page {p}</option>)}
        </select>
        <label className="fo-sr" htmlFor={formId}>Note text</label>
        <textarea id={formId} rows={2} maxLength={4000} value={text} onChange={(e) => setText(e.target.value)} placeholder="Your note" />
        <button type="submit" className="fo-chip" disabled={!text.trim()}>Add note</button>
      </form>
    </details>
  );
}
