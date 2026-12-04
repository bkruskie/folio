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
import { formatDateTime, t, useT } from "../i18n/index.ts";
import { words } from "../i18n/words.ts";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { BookA, Lightbulb, MessageSquarePlus, Archive, ArchiveRestore, Save, Trash2, X, Columns2 } from "lucide-react";
import { markConcept, useConceptStore } from "./learning/conceptStore.ts";
import { ConceptPin, conceptsMetIn } from "./learning/ConceptPin.tsx";

const KIND_WORD = {
  get quote() { return t("common.evidenceKind", { kind: "quote" }); }, get paraphrase() { return t("common.evidenceKind", { kind: "paraphrase" }); },
  get statistic() { return t("common.evidenceKind", { kind: "statistic" }); }, get figure() { return t("common.evidenceKind", { kind: "figure" }); },
  get observation() { return t("common.evidenceKind", { kind: "observation" }); },
} as Record<EvidenceKind, string>;
const SAVE_KINDS: EvidenceKind[] = ["quote", "paraphrase", "statistic"];
/** Reasons offered for setting a source aside (the core keeps the words given). */
const ASIDE = words({ relevant: "viewer.reasonNotRelevant", reliable: "viewer.reasonNotReliable", duplicate: "viewer.reasonDuplicate", later: "viewer.reasonLater" });
const ASIDE_REASONS = (): string[] => [ASIDE.relevant, ASIDE.reliable, ASIDE.duplicate, ASIDE.later];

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
  useT();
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
      <Columns2 size={14} aria-hidden="true" focusable="false" />
      <span className="fo-muted">{t("viewer.compareWith")}</span>
      <select value="" onChange={(e) => void compare(e.target.value)} aria-label={t("viewer.compareLabel")}>
        <option value="">{t("viewer.chooseSource")}</option>
        {candidates.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
      </select>
    </label>
  ) : null;

  if (!other) return <SourcePane {...props} text={reading} extra={picker} />;
  return (
    <div className="fo-compare" role="group" aria-label={t("viewer.sideBySide")}>
      <SourcePane {...props} text={reading} extra={null} />
      <SourcePane {...props} text={other} extra={<button type="button" className="fo-quiet" onClick={() => setOther(null)}><X size={14} aria-hidden="true" focusable="false" />{t("viewer.closeComparison")}</button>} />
    </div>
  );
}

/** A selection inside one passage, as character offsets in the source's extracted text. */
interface Picked { start: number; end: number; words: string }

function SourcePane({ projectId, text, research, provenance, annotations, vision, onNotice, onProblem, onSaved, extra }: SourceViewerProps & { text: AssetText; extra: ReactNode }) {
  useT();
  const meanings = useMeanings();
  const assetId = text.asset.id;
  const box = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [marks, setMarks] = useState<SourceAnnotations | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [aside, setAside] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [reason, setReason] = useState(ASIDE_REASONS()[0]!);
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
      done(t("viewer.savedAs", { kind: KIND_WORD[e.kind].toLowerCase(), place: placeOf(e) }));
      onSaved();
    } catch (e) { onProblem(e); }
  };
  const highlight = async (colour: HighlightColour) => {
    if (!annotations || !picked) return;
    try {
      const h = await annotations.add(projectId, assetId, picked.start, picked.end, colour);
      done(h.page != null ? t("viewer.highlightedPage", { page: h.page }) : t("viewer.highlighted"));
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
      onNotice(t("viewer.savedAs", { kind: KIND_WORD[r.evidence.kind].toLowerCase(), place: placeOf(r.evidence) }));
      onSaved();
      await loadMarks();
    } catch (e) { onProblem(e); }
  };
  const setAsideNow = async (why: string | null) => {
    if (!provenance) return;
    try {
      await provenance.research(projectId, why ? { type: "source_set_aside", asset_id: assetId, reason: why } : { type: "source_restored", asset_id: assetId });
      setAsking(false);
      onNotice(why ? t("viewer.asideNotice", { why }) : t("viewer.backInUseNotice"));
      await loadUse();
    } catch (e) { onProblem(e); }
  };
  const show = (h: HighlightView) => {
    setChosen(h.id);
    box.current?.querySelector<HTMLElement>(`[data-hl="${h.id}"]`)?.scrollIntoView?.({ block: "center" });
  };

  return (
    <div className="fo-reader" role="region" aria-label={t("viewer.sourceRegion", { name: text.asset.name })}>
      <div className="fo-reader-head">
        <strong>{text.asset.name}</strong>
        <span className="fo-muted">{t("viewer.originalKept")} · {text.asset.sha256.slice(0, 12)}</span>
        <InfoTip title={t("viewer.originalKept")} text={t("viewer.originalKeptAbout")} anchor="sources" />
      </div>
      <div className="fo-reader-tools">
        {provenance ? (aside ? <>
          <span className="fo-tag" data-tone="warn">{t("viewer.setAsideTag", { why: aside })}</span>
          <button type="button" className="fo-quiet" onClick={() => void setAsideNow(null)}><ArchiveRestore size={14} aria-hidden="true" focusable="false" />{t("viewer.backInUse")}</button>
        </> : asking ? (
          <form className="fo-aside-form" onSubmit={(e) => { e.preventDefault(); void setAsideNow(reason); }}>
            <label className="fo-muted" htmlFor={`fo-aside-${assetId}`}>{t("viewer.whyAside")}</label>
            <select id={`fo-aside-${assetId}`} value={reason} onChange={(e) => setReason(e.target.value)}>
              {ASIDE_REASONS().map((r) => <option key={r}>{r}</option>)}
            </select>
            <button type="submit" className="fo-secondary"><Archive size={14} aria-hidden="true" focusable="false" />{t("viewer.setAside")}</button>
            <button type="button" className="fo-quiet" onClick={() => setAsking(false)}>{t("viewer.cancel")}</button>
          </form>
        ) : <button type="button" className="fo-quiet" onClick={() => setAsking(true)}><Archive size={14} aria-hidden="true" focusable="false" />{t("viewer.setAsideMore")}</button>) : null}
        <span className="fo-grow" />
        {extra}
      </div>
      {ocrPages.length ? (
        <p className="fo-muted fo-ocr-note">
          {t("viewer.ocrPages", { count: ocrPages.length, pages: ocrPages.join(", ") })} <InfoTip title="OCR" text={t("viewer.ocrAbout")} anchor="ocr" />
        </p>
      ) : null}
      {picked ? (
        <div className="fo-pickbar" role="toolbar" aria-label={t("viewer.saveBar")}>
          <span className="fo-muted">{t("viewer.saveAs", { words: clip(picked.words) })}</span>
          {SAVE_KINDS.map((k) => <button key={k} onClick={() => void save(k)}>{KIND_WORD[k]}</button>)}
          {referenceApi() && picked.words.trim().length <= 100 ? <button onClick={() => requestLookup({ term: picked.words.trim(), from: "source" })}><BookA size={14} aria-hidden="true" focusable="false" />{t("viewer.lookUp")}</button> : null}
          {conceptsOn && Array.from(picked.words.trim()).length <= 200 ? <button onClick={() => {
            const { start, end, words } = picked;
            setPicked(null);
            window.getSelection()?.removeAllRanges();
            void markConcept(words, { type: "source", asset_id: assetId, char_start: start, char_end: end, page: null });
          }} aria-label={t("viewer.markConceptLong")}><Lightbulb size={14} aria-hidden="true" focusable="false" />{t("viewer.markConcept")}</button> : null}
          {annotations ? <>
            <span className="fo-muted">{t("viewer.orHighlight")}</span>
            {COLOURS.map((c) => (
              <button key={c.colour} className="fo-swatch-button" aria-label={t("viewer.highlightAs", { meaning: meaningOf(meanings, c.colour) })} data-tip={meaningOf(meanings, c.colour)} onClick={() => void highlight(c.colour)}>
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
          onRemove={() => void act(() => annotations.remove(projectId, selected), t("viewer.removed")).then(() => setChosen(null))}
          onNote={(words) => act(() => annotations.addNote(projectId, assetId, { highlightId: selected.id }, words), t("viewer.noteAdded"))}
          onRemoveNote={(n) => void act(() => annotations.removeNote(projectId, n), t("viewer.noteRemoved"))}
          onEditNote={(n, words) => act(() => annotations.editNote(projectId, n, words), t("viewer.noteChanged"))} />
      ) : null}
      {annotations && marks ? (
        <MarksList marks={marks} visible={visible} removedCount={removedCount} pages={pages.map((p) => p.page).filter((p): p is number => p != null)}
          onShow={show}
          onNote={(where, words) => act(() => annotations.addNote(projectId, assetId, where, words), t("viewer.noteAdded"))}
          onRemoveNote={(n) => void act(() => annotations.removeNote(projectId, n), t("viewer.noteRemoved"))}
          onEditNote={(n, words) => act(() => annotations.editNote(projectId, n, words), t("viewer.noteChanged"))} />
      ) : null}
      <div className="fo-page" ref={box} data-asset-id={assetId} onMouseUp={onSelect} onKeyUp={onSelect}>
        {pages.map((p, i) => (
          <section key={i} data-page={p.page ?? undefined} aria-label={p.page != null ? t("viewer.page", { page: p.page }) : t("viewer.text")}>
            {p.page != null ? (
              <div className="fo-pageno">{t("viewer.page", { page: p.page })}{ocrPages.includes(p.page) ? <span className="fo-ocr-mark"> {t("viewer.byOcr")}</span> : null}</div>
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
  const t = useT();
  const meanings = useMeanings();
  const [note, setNote] = useState("");
  return (
    <div className="fo-hlbar" role="toolbar" aria-label={t("viewer.chosen")}>
      <div className="fo-hlbar-row">
        <span className="fo-swatch" data-colour={h.colour} aria-hidden="true" />
        <span className="fo-hlbar-words">“{clip(h.text, 80)}”</span>
        <span className="fo-muted">{h.page != null ? t("viewer.page", { page: h.page }) : t("viewer.line", { line: h.line_start })}</span>
        <span className="fo-grow" />
        <button type="button" className="fo-iconbtn" aria-label={t("viewer.closeHighlight")} data-tip={t("viewer.close")} onClick={onClose}><X size={14} aria-hidden="true" focusable="false" /></button>
      </div>
      <div className="fo-hlbar-row">
        {h.evidence_id ? <span className="fo-tag" data-tone="ok">{t("viewer.savedEvidence")}</span> : <>
          <span className="fo-muted">{t("viewer.notEvidence")}</span>
          {SAVE_KINDS.map((k) => <button key={k} className="fo-chip" onClick={() => onEvidence(k)}>{KIND_WORD[k]}</button>)}
        </>}
        <span className="fo-grow" />
        <span className="fo-muted">{t("viewer.colour")}</span>
        {COLOURS.map((c) => (
          <button key={c.colour} className="fo-swatch-button" aria-label={meaningOf(meanings, c.colour)} data-tip={meaningOf(meanings, c.colour)} aria-pressed={h.colour === c.colour} onClick={() => onColour(c.colour)}>
            <span className="fo-swatch" data-colour={c.colour} aria-hidden="true" />
          </button>
        ))}
        <button type="button" className="fo-quiet" onClick={onRemove}><Trash2 size={14} aria-hidden="true" focusable="false" />{t("viewer.removeHighlight")}</button>
      </div>
      {notes.length ? <ul className="fo-notes">{notes.map((n) => <NoteItem key={n.id} n={n} onRemove={onRemoveNote} onEdit={onEditNote} />)}</ul> : null}
      <form className="fo-note-form" onSubmit={(e) => { e.preventDefault(); if (note.trim()) void onNote(note.trim()).then(() => setNote("")); }}>
        <label className="fo-sr" htmlFor={`fo-hlnote-${h.id}`}>{t("viewer.noteOnHighlight")}</label>
        <textarea id={`fo-hlnote-${h.id}`} rows={2} maxLength={4000} value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("viewer.noteOnHighlight")} />
        <button type="submit" className="fo-chip" disabled={!note.trim()}><MessageSquarePlus size={14} aria-hidden="true" focusable="false" />{t("viewer.addNote")}</button>
      </form>
    </div>
  );
}

/** A note: removing hides it (kept); rewording is rare, tucked in ⋯, and keeps every earlier
 *  wording, shown under the note. */
function NoteItem({ n, prefix = "", onRemove, onEdit }: {
  n: SourceNoteView; prefix?: string; onRemove: (n: SourceNoteView) => void; onEdit: (n: SourceNoteView, text: string) => Promise<void>;
}) {
  const t = useT();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(n.text);
  const [showEarlier, setShowEarlier] = useState(false);
  const earlier = n.earlier ?? [];
  return (
    <li className="fo-note">
      {editing ? (
        <form className="fo-note-form" aria-label={t("viewer.changeWording")} onSubmit={(e) => {
          e.preventDefault();
          if (text.trim() && text.trim() !== n.text) void onEdit(n, text.trim()).then(() => setEditing(false));
        }}>
          <label className="fo-sr" htmlFor={`fo-note-edit-${n.id}`}>{t("viewer.newWording")}</label>
          <textarea id={`fo-note-edit-${n.id}`} rows={2} maxLength={4000} value={text} onChange={(e) => setText(e.target.value)} />
          <InfoTip title={t("viewer.newWording")} text={t("viewer.keptAbout")} anchor="highlighting" />
          <button type="button" className="fo-quiet" onClick={() => { setEditing(false); setText(n.text); }}>{t("viewer.cancel")}</button>
          <button type="submit" className="fo-chip" disabled={!text.trim() || text.trim() === n.text}><Save size={14} aria-hidden="true" focusable="false" />{t("viewer.saveWording")}</button>
        </form>
      ) : (
        <span>{prefix}{n.text}{earlier.length ? <span className="fo-muted"> {t("viewer.changed")}</span> : null}</span>
      )}
      <button type="button" className="fo-iconbtn" aria-label={t("viewer.removeNote", { text: clip(n.text, 30) })} data-tip={t("viewer.remove")} onClick={() => onRemove(n)}><Trash2 size={13} aria-hidden="true" focusable="false" /></button>
      <MoreMenu label={t("viewer.moreNote")} items={[
        { label: t("viewer.changeWordingMenu"), onSelect: () => { setText(n.text); setEditing(true); } },
        ...(earlier.length ? [{ label: showEarlier ? t("viewer.hideEarlier") : t("viewer.showEarlier", { count: earlier.length }), onSelect: () => setShowEarlier((v) => !v) }] : []),
      ]} />
      {showEarlier && earlier.length ? (
        <ul className="fo-history" aria-label={t("viewer.earlier")}>
          {earlier.map((e, i) => <li key={i}><del>{e.text}</del> {t("viewer.replaced", { when: formatDateTime(new Date(Number(e.replaced_at))) })}</li>)}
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
  const t = useT();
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
      <summary>{t("viewer.marks", { count })}</summary>
      {visible.length === 0 && pageNotes.length === 0 ? <p className="fo-muted">{t("viewer.marksEmpty")}</p> : null}
      <ul className="fo-marks-list" aria-label={t("viewer.highlights")}>
        {visible.map((h) => (
          <li key={h.id}>
            <button className="fo-mark-item" onClick={() => onShow(h)}>
              <span className="fo-swatch" data-colour={h.colour} aria-hidden="true" />
              <span className="fo-sr">{meaningOf(meanings, h.colour)}: </span>
              <span>“{clip(h.text, 70)}”</span>
              <span className="fo-muted">{h.page != null ? t("viewer.pageShort", { page: h.page }) : t("viewer.lineShort", { line: h.line_start })}</span>
            </button>
            {h.evidence_id ? <span className="fo-tag" data-tone="ok">{t("viewer.evidence")}</span> : null}
            {live.some((n) => n.highlight_id === h.id) ? (
              <ul className="fo-notes">{live.filter((n) => n.highlight_id === h.id).map((n) => <NoteItem key={n.id} n={n} onRemove={onRemoveNote} onEdit={onEditNote} />)}</ul>
            ) : null}
          </li>
        ))}
      </ul>
      {pageNotes.length ? (
        <ul className="fo-notes" aria-label={t("viewer.pageNotes")}>
          {pageNotes.map((n) => (
            <NoteItem key={n.id} n={n} prefix={n.page != null ? t("viewer.pagePrefix", { page: n.page }) : t("viewer.wholePrefix")} onRemove={() => onRemoveNote(n)} onEdit={onEditNote} />
          ))}
        </ul>
      ) : null}
      {removedCount ? <p className="fo-muted">{t("viewer.removedCount", { count: removedCount })}</p> : null}
      <form className="fo-note-form" onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim()) return;
        void onNote(where ? { page: Number(where) } : {}, text.trim()).then(() => setText(""));
      }}>
        <label className="fo-muted" htmlFor={`${formId}-where`}>{t("viewer.noteOn")}</label>
        <select id={`${formId}-where`} value={where} onChange={(e) => setWhere(e.target.value)}>
          <option value="">{t("viewer.wholeSource")}</option>
          {pages.map((p) => <option key={p} value={String(p)}>{t("viewer.page", { page: p })}</option>)}
        </select>
        <label className="fo-sr" htmlFor={formId}>{t("viewer.noteText")}</label>
        <textarea id={formId} rows={2} maxLength={4000} value={text} onChange={(e) => setText(e.target.value)} placeholder={t("viewer.yourNote")} />
        <button type="submit" className="fo-chip" disabled={!text.trim()}><MessageSquarePlus size={14} aria-hidden="true" focusable="false" />{t("viewer.addNote")}</button>
      </form>
    </details>
  );
}
