// The Source Manager (ADR-0067), Research › Sources ↘ and File: every source in one sortable,
// filterable grid with its six-step state, cautions, where it is used, evidence and when it was
// last read; likely duplicates offered (never merged by Folio); several checked at once; import
// and export of reference files; and the reading summary of the chosen source. The grid is a
// real ARIA grid: one Tab stop, arrow keys between cells, Enter to use a cell's control.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import {
  ArrowDown, ArrowUp, BookOpenText, CheckCheck, Copy, Download, FileUp, Highlighter, Library, ListChecks, Pencil, Quote,
  Search, TriangleAlert, X, Merge as MergeIcon, MapPin,
} from "lucide-react";
import type { CitationStyle } from "../../contracts/CitationStyle";
import type { LikelyDuplicate } from "../../contracts/LikelyDuplicate";
import type { ManagedSource } from "../../contracts/ManagedSource";
import type { SourceExportFormat } from "../../contracts/SourceExportFormat";
import type { SourceKind } from "../../contracts/SourceKind";
import type { SourceManagerView } from "../../contracts/SourceManagerView";
import type { SourceUsePlace } from "../../contracts/SourceUsePlace";
import type { SourceView } from "../../contracts/SourceView";
import type { ResearchApi } from "../../data/research.ts";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { failureText } from "../../data/transport.ts";
import { announce, Badge } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { formatDate, useT } from "../../i18n/index.ts";
import { MergeDialog } from "./MergeDialog.tsx";
import { CheckDialog } from "./CheckDialog.tsx";
import { EditDialog } from "./EditDialog.tsx";
import { MeaningsDialog } from "./MeaningsDialog.tsx";
import { ReadingSummaryView } from "./ReadingSummary.tsx";
import { authorsShort, stepsDone, titleOf } from "./words.ts";
import "./sources.css";

type SortKey = "title" | "authors" | "year" | "kind" | "steps" | "used" | "evidence" | "read";
type Show = "all" | "to_check" | "not_cited" | "duplicates" | "flagged";
const KINDS: SourceKind[] = ["journal_article", "book", "book_chapter", "report", "web_page", "image", "personal", "dictionary_entry", "encyclopedia_entry", "social_post", "other"];
const COLS = 9;

export interface SourceManagerProps {
  api: SourceMgrApi;
  research: ResearchApi | null;
  projectId: string;
  style?: CitationStyle | undefined;
  readOnly?: boolean;
  onClose: () => void;
  /** Open the source's file in the reader. */
  onRead?: ((assetId: string) => void) | undefined;
  /** Open the file's full details beside its reader. */
  onDetails?: ((assetId: string) => void) | undefined;
  /** Cite it at the paper's caret; absent when no paper is open. */
  onCite?: ((sourceId: string) => void) | undefined;
  /** Go to a place in the paper. */
  onGoTo?: ((place: SourceUsePlace) => void) | undefined;
  onImport?: (() => void) | undefined;
  /** Run a change that rewrites papers (a merge) so the open paper saves first and reads again. */
  rewritePaper?: ((run: () => Promise<unknown>) => Promise<void>) | undefined;
}

export function SourceManager({ api, research, projectId, style, readOnly, onClose, onRead, onDetails, onCite, onGoTo, onImport, rewritePaper }: SourceManagerProps) {
  const t = useT();
  const [view, setView] = useState<SourceManagerView | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<SourceKind | "">("");
  const [show, setShow] = useState<Show>("all");
  const [sort, setSort] = useState<{ key: SortKey; up: boolean }>({ key: "title", up: true });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [current, setCurrent] = useState<string | null>(null);
  const [focus, setFocus] = useState<{ r: number; c: number }>({ r: 0, c: 1 });
  const [merging, setMerging] = useState<LikelyDuplicate | { a: string; b: string } | null>(null);
  const [checking, setChecking] = useState(false);
  const [editing, setEditing] = useState<SourceView | null>(null);
  const [meanings, setMeanings] = useState(false);
  const [usesOf, setUsesOf] = useState<string | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const grid = useRef<HTMLTableElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const opener = useRef<Element | null>(null);
  const exportBtn = useRef<HTMLButtonElement>(null);

  const load = useCallback(async () => {
    try { setView(await api.manager(style)); setProblem(null); } catch (e) { setProblem(failureText(e)); }
  }, [api, style]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const s = api.watch(() => void load()); return () => s(); }, [api, load]);
  useEffect(() => api.onExported((r) => { const msg = r.ok ? t("srcmgr.exported", { name: r.file_name }) : r.summary; setNotice(msg); announce(msg); }), [api, t]);
  useEffect(() => {
    opener.current = document.activeElement;
    setTimeout(() => dialog.current?.querySelector<HTMLElement>("#fo-sm-search")?.focus(), 0);
    return () => { (opener.current as HTMLElement | null)?.focus?.(); };
  }, []);

  const inner = !!(merging || checking || editing || meanings || exportOpen);
  useEffect(() => {
    if (inner) return;
    const onKey = (e: globalThis.KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); onClose(); } };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [inner, onClose]);

  const dupIds = useMemo(() => new Set((view?.duplicates ?? []).flatMap((d) => [d.a, d.b])), [view]);
  const rows = useMemo(() => {
    if (!view) return [];
    const q = query.trim().toLocaleLowerCase();
    const list = view.sources.filter((m) => {
      const s = m.source;
      if (kind && s.kind !== kind) return false;
      if (show === "to_check" && m.steps[1]?.status === "done") return false;
      if (show === "not_cited" && m.used.length > 0) return false;
      if (show === "duplicates" && !dupIds.has(s.id)) return false;
      if (show === "flagged" && !(s.marks ?? []).length) return false;
      if (!q) return true;
      return [s.fields.title, authorsShort(s.fields.authors), s.fields.doi, s.fields.isbn, m.file_name, m.year].some((v) => v?.toLocaleLowerCase().includes(q));
    });
    const val = (m: ManagedSource): string | number => {
      switch (sort.key) {
        case "title": return titleOf(m.source).toLocaleLowerCase();
        case "authors": return authorsShort(m.source.fields.authors).toLocaleLowerCase();
        case "year": return m.year ?? "";
        case "kind": return t("srcmgr.kind", { kind: m.source.kind });
        case "steps": return stepsDone(m);
        case "used": return m.used.length;
        case "evidence": return m.evidence;
        case "read": return m.last_read ?? 0;
      }
    };
    return [...list].sort((a, b) => { const x = val(a), y = val(b); const c = x < y ? -1 : x > y ? 1 : 0; return sort.up ? c : -c; });
  }, [view, query, kind, show, sort, dupIds, t]);

  const chosen = rows.find((m) => m.source.id === current) ?? rows[0] ?? null;
  const byId = (id: string) => view?.sources.find((m) => m.source.id === id)?.source ?? null;

  // The grid: row 0 is the header; cells hold one control each, except the actions cell.
  const cell = (r: number, c: number) => grid.current?.querySelector<HTMLElement>(`[data-cell="${r}:${c}"]`);
  const moveTo = (r: number, c: number) => {
    const rr = Math.max(0, Math.min(rows.length, r));
    const cc = Math.max(0, Math.min(COLS - 1, c));
    setFocus({ r: rr, c: cc });
    if (rr > 0) setCurrent(rows[rr - 1]!.source.id);
    setTimeout(() => cell(rr, cc)?.focus(), 0);
  };
  const onGridKey = (e: KeyboardEvent<HTMLTableElement>) => {
    const target = e.target as HTMLElement;
    const inner = target.closest("[data-cell]") !== target;
    if (inner) {
      // Inside a cell's controls: arrows move between them, Esc goes back to the cell.
      const box = target.closest<HTMLElement>("[data-cell]")!;
      const ctrls = [...box.querySelectorAll<HTMLElement>("button, input")];
      const i = ctrls.indexOf(target);
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); box.focus(); return; }
      if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && ctrls.length > 1) { e.preventDefault(); ctrls[(i + (e.key === "ArrowRight" ? 1 : ctrls.length - 1)) % ctrls.length]?.focus(); }
      return;
    }
    const { r, c } = focus;
    const keys: Record<string, () => void> = {
      ArrowDown: () => moveTo(r + 1, c), ArrowUp: () => moveTo(r - 1, c), ArrowRight: () => moveTo(r, c + 1), ArrowLeft: () => moveTo(r, c - 1),
      Home: () => moveTo(e.ctrlKey ? 1 : r, 0), End: () => moveTo(e.ctrlKey ? rows.length : r, COLS - 1),
      PageDown: () => moveTo(r + 10, c), PageUp: () => moveTo(r - 10, c),
      Enter: () => { const ctrls = target.querySelectorAll<HTMLElement>("button, input"); if (ctrls.length === 1) ctrls[0]!.click(); else ctrls[0]?.focus(); },
      " ": () => { const box = target.querySelector<HTMLInputElement>("input[type=checkbox]"); if (box) box.click(); else keys.Enter!(); },
    };
    const k = keys[e.key];
    if (k) { e.preventDefault(); k(); }
  };
  const tab = (r: number, c: number) => (focus.r === r && focus.c === c ? 0 : -1);
  const td = (r: number, c: number, children: React.ReactNode, cls?: string) => (
    <td data-cell={`${r}:${c}`} tabIndex={tab(r, c)} className={cls} onFocus={() => { setFocus({ r, c }); if (r > 0) setCurrent(rows[r - 1]!.source.id); }}>{children}</td>
  );
  const th = (c: number, key: SortKey | null, label: string) => (
    <th scope="col" data-cell={`0:${c}`} tabIndex={tab(0, c)} onFocus={() => setFocus({ r: 0, c })}
      aria-sort={key && sort.key === key ? (sort.up ? "ascending" : "descending") : undefined}>
      {key ? (
        <button type="button" className="fo-sm-sort" tabIndex={-1} onClick={() => setSort((s) => ({ key, up: s.key === key ? !s.up : true }))}>
          {label}{sort.key === key ? (sort.up ? <ArrowUp size={12} aria-hidden="true" /> : <ArrowDown size={12} aria-hidden="true" />) : null}
        </button>
      ) : label}
    </th>
  );

  const toggle = (id: string) => setPicked((p) => { const n = new Set(p); if (n.has(id)) n.delete(id); else n.add(id); return n; });
  const doExport = async (format: SourceExportFormat) => {
    setExportOpen(false);
    const ids = picked.size ? [...picked] : undefined;
    try {
      const preview = await api.exportText(format, style, ids);
      if (preview.lost.length) setNotice(t("srcmgr.lostInFormat", { count: preview.lost.length }));
      if (api.exportDialog) await api.exportDialog(format, style, ids);
      else { await navigator.clipboard?.writeText(preview.text); setNotice(t("srcmgr.copiedExport")); }
    } catch (e) { setProblem(failureText(e)); }
  };

  const used = (m: ManagedSource) => m.used.length;
  const S = view?.sources.length ?? 0;
  return (
    <div className="fo-dialog-backdrop fo-sm-backdrop">
      <div ref={dialog} className="fo-sm" role="dialog" aria-modal="true" aria-labelledby="fo-sm-title">
        <div className="fo-sm-head">
          <Library size={18} aria-hidden="true" />
          <h2 id="fo-sm-title">{t("srcmgr.title")}</h2>
          <InfoTip title={t("srcmgr.aboutTitle")} text={t("srcmgr.about")} anchor="source-manager" />
          <span className="fo-muted">{t("srcmgr.count", { count: S })}</span>
          <span className="fo-grow" />
          <button type="button" className="fo-quiet" aria-label={t("srcmgr.close")} onClick={onClose}><X size={16} aria-hidden="true" /></button>
        </div>
        <div className="fo-sm-tools" role="toolbar" aria-label={t("srcmgr.tools")}>
          <label className="fo-sm-search"><Search size={14} aria-hidden="true" />
            <input id="fo-sm-search" type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("srcmgr.searchPlaceholder")} aria-label={t("srcmgr.search")} />
          </label>
          <select aria-label={t("srcmgr.kindFilter")} value={kind} onChange={(e) => setKind(e.target.value as SourceKind | "")}>
            <option value="">{t("srcmgr.allKinds")}</option>
            {KINDS.map((k) => <option key={k} value={k}>{t("srcmgr.kind", { kind: k })}</option>)}
          </select>
          <select aria-label={t("srcmgr.showFilter")} value={show} onChange={(e) => setShow(e.target.value as Show)}>
            {(["all", "to_check", "not_cited", "duplicates", "flagged"] as const).map((s) => <option key={s} value={s}>{t("srcmgr.show", { show: s })}</option>)}
          </select>
          <span className="fo-grow" />
          {onImport && !readOnly ? <button type="button" className="fo-secondary" onClick={onImport}><FileUp size={14} aria-hidden="true" />{t("srcmgr.import")}</button> : null}
          <span className="fo-sm-menu">
            <button ref={exportBtn} type="button" className="fo-secondary" aria-haspopup="menu" aria-expanded={exportOpen} onClick={() => setExportOpen((o) => !o)} disabled={!S}>
              <Download size={14} aria-hidden="true" />{picked.size ? t("srcmgr.exportSome", { count: picked.size }) : t("srcmgr.export")}
            </button>
            {exportOpen ? (
              <span className="fo-sm-menulist" role="menu" onKeyDown={(e) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setExportOpen(false); exportBtn.current?.focus(); } }}>
                {(["bibtex", "ris", "csl_json", "reference_list"] as const).map((f, i) => (
                  <button key={f} type="button" role="menuitem" autoFocus={i === 0} onClick={() => void doExport(f)}>{t("srcmgr.format", { format: f })}</button>
                ))}
              </span>
            ) : null}
          </span>
          {!readOnly && research ? <button type="button" className="fo-secondary" disabled={!picked.size} onClick={() => setChecking(true)}><ListChecks size={14} aria-hidden="true" />{t("srcmgr.checkSelected", { count: picked.size })}</button> : null}
          {!readOnly ? <button type="button" className="fo-secondary" onClick={() => setMeanings(true)}><Highlighter size={14} aria-hidden="true" />{t("srcmgr.meanings")}</button> : null}
        </div>
        {problem ? <p className="fo-sm-problem" role="alert"><TriangleAlert size={14} aria-hidden="true" />{problem}</p> : null}
        {notice ? <p className="fo-muted" role="status">{notice}</p> : null}
        {view && view.duplicates.length && !readOnly ? (
          <div className="fo-sm-dups" role="region" aria-label={t("srcmgr.duplicates")}>
            <Copy size={14} aria-hidden="true" />
            <span>{t("srcmgr.duplicatesFound", { count: view.duplicates.length })}</span>
            <InfoTip title={t("srcmgr.duplicates")} text={t("srcmgr.duplicatesAbout")} anchor="duplicates" />
            {view.duplicates.slice(0, 3).map((d) => (
              <button key={`${d.a}-${d.b}`} type="button" className="fo-secondary" onClick={() => setMerging(d)}>
                <MergeIcon size={14} aria-hidden="true" />{t("srcmgr.reviewPair", { a: titleOf(byId(d.a)), b: titleOf(byId(d.b)) })}
              </button>
            ))}
          </div>
        ) : null}
        <div className="fo-sm-body">
          <div className="fo-sm-gridwrap">
            {!view ? <p className="fo-muted">{t("srcmgr.loading")}</p> : !S ? (
              <div className="fo-emptystate">
                <Library size={22} aria-hidden="true" className="fo-emptystate-icon" />
                <p className="fo-emptystate-title">{t("srcmgr.empty")}</p>
                {onImport && !readOnly ? <button type="button" className="fo-primary" onClick={onImport}><FileUp size={14} aria-hidden="true" />{t("srcmgr.import")}</button> : null}
              </div>
            ) : (
              <table ref={grid} role="grid" className="fo-sm-grid" aria-label={t("srcmgr.gridLabel")} aria-rowcount={rows.length + 1} aria-multiselectable="true" onKeyDown={onGridKey}>
                <thead>
                  <tr>
                    <th scope="col" data-cell="0:0" tabIndex={tab(0, 0)} onFocus={() => setFocus({ r: 0, c: 0 })}>
                      <input type="checkbox" tabIndex={-1} aria-label={t("srcmgr.selectAll")} checked={rows.length > 0 && rows.every((m) => picked.has(m.source.id))}
                        onChange={(e) => setPicked(e.target.checked ? new Set(rows.map((m) => m.source.id)) : new Set())} />
                    </th>
                    {th(1, "title", t("srcmgr.colTitle"))}
                    {th(2, "authors", t("srcmgr.colAuthors"))}
                    {th(3, "year", t("srcmgr.colYear"))}
                    {th(4, "kind", t("srcmgr.colKind"))}
                    {th(5, "steps", t("srcmgr.colChecked"))}
                    {th(6, "used", t("srcmgr.colUsed"))}
                    {th(7, "evidence", t("srcmgr.colEvidence"))}
                    {th(8, "read", t("srcmgr.colRead"))}
                  </tr>
                </thead>
                <tbody>
                  {rows.length === 0 ? (
                    <tr><td colSpan={COLS} className="fo-muted">{t("srcmgr.noMatch")}</td></tr>
                  ) : rows.map((m, i) => {
                    const r = i + 1;
                    const s = m.source;
                    const done = stepsDone(m);
                    return (
                      <tr key={s.id} aria-rowindex={r + 1} aria-selected={picked.has(s.id)} data-current={chosen?.source.id === s.id || undefined}>
                        {td(r, 0, <input type="checkbox" tabIndex={-1} aria-label={t("srcmgr.selectOne", { title: titleOf(s) })} checked={picked.has(s.id)} onChange={() => toggle(s.id)} />)}
                        {td(r, 1, <span className="fo-sm-title">{titleOf(s)}{(s.marks ?? []).map((k) => <Badge key={k} kind="warn">{t("srcmgr.mark", { mark: k })}</Badge>)}{dupIds.has(s.id) ? <Badge kind="info" icon={Copy}>{t("srcmgr.maybeDuplicate")}</Badge> : null}</span>)}
                        {td(r, 2, authorsShort(s.fields.authors) || <span className="fo-muted">{t("srcmgr.none")}</span>)}
                        {td(r, 3, m.year ?? <span className="fo-muted">{t("srcmgr.noDate")}</span>)}
                        {td(r, 4, t("srcmgr.kind", { kind: s.kind }))}
                        {td(r, 5, <span className="fo-sm-steps" aria-label={t("srcmgr.stepsDone", { done, total: 6 })} role="img">
                          {m.steps.map((x) => <span key={x.step} className="fo-sm-step" data-status={x.status} title={`${x.step}. ${t("srcmgr.step", { n: x.step })}: ${t("srcmgr.stepStatus", { status: x.status })}`} />)}
                          <span className="fo-sm-stepn" aria-hidden="true">{done}/6</span></span>)}
                        {td(r, 6, used(m) ? <button type="button" className="fo-quiet" tabIndex={-1} aria-expanded={usesOf === s.id} onClick={() => setUsesOf(usesOf === s.id ? null : s.id)}>
                          <MapPin size={13} aria-hidden="true" />{t("srcmgr.usedN", { count: used(m) })}</button> : <span className="fo-muted">{t("srcmgr.notCited")}</span>)}
                        {td(r, 7, String(m.evidence))}
                        {td(r, 8, m.last_read ? formatDate(m.last_read) : <span className="fo-muted">{t("srcmgr.notRecorded")}</span>)}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            )}
          </div>
          {chosen ? (
            <aside className="fo-sm-side" aria-label={t("srcmgr.aboutSource", { title: titleOf(chosen.source) })}>
              <h3>{titleOf(chosen.source)}</h3>
              <div className="fo-row-actions">
                {chosen.source.asset_id && onRead ? <button type="button" className="fo-secondary" onClick={() => onRead(chosen.source.asset_id!)}><BookOpenText size={14} aria-hidden="true" />{t("srcmgr.read")}</button> : null}
                {research && !readOnly ? <button type="button" className="fo-secondary" onClick={() => setEditing(chosen.source)}><Pencil size={14} aria-hidden="true" />{t("srcmgr.edit")}</button> : null}
                {chosen.source.asset_id && onDetails ? <button type="button" className="fo-secondary" onClick={() => onDetails(chosen.source.asset_id!)}><CheckCheck size={14} aria-hidden="true" />{t("srcmgr.detailsBeside")}</button> : null}
                {onCite && !readOnly ? <button type="button" className="fo-secondary" onClick={() => onCite(chosen.source.id)}><Quote size={14} aria-hidden="true" />{t("srcmgr.cite")}</button> : null}
                {!readOnly && S > 1 ? <button type="button" className="fo-secondary" onClick={() => setMerging({ a: chosen.source.id, b: "" })}><MergeIcon size={14} aria-hidden="true" />{t("srcmgr.mergeWith")}</button> : null}
              </div>
              <ol className="fo-sm-steplist" aria-label={t("srcmgr.sixSteps")}>
                {chosen.steps.map((x) => (
                  <li key={x.step} data-status={x.status}><span className="fo-sm-step" data-status={x.status} aria-hidden="true" />
                    {t("srcmgr.step", { n: x.step })}: <strong>{t("srcmgr.stepStatus", { status: x.status })}</strong></li>
                ))}
              </ol>
              {usesOf === chosen.source.id || chosen.used.length ? (
                <section aria-label={t("srcmgr.whereUsed")}>
                  <h4>{t("srcmgr.whereUsed")}</h4>
                  {chosen.used.length ? <ul className="fo-sm-uses">
                    {chosen.used.map((u, k) => (
                      <li key={k}><button type="button" className="fo-quiet" disabled={!onGoTo} onClick={() => onGoTo?.(u)}>
                        <MapPin size={13} aria-hidden="true" /><span>{u.document_name}: {u.snippet || t("srcmgr.figure")}</span></button></li>
                    ))}
                  </ul> : <p className="fo-muted">{t("srcmgr.notCited")}</p>}
                </section>
              ) : null}
              <ReadingSummaryView api={api} sourceId={chosen.source.id} />
            </aside>
          ) : null}
        </div>
        {merging ? <MergeDialog api={api} projectId={projectId} sources={view?.sources.map((m) => m.source) ?? []} pair={merging}
          onClose={() => setMerging(null)} rewritePaper={rewritePaper}
          onDone={(msg) => { setMerging(null); setNotice(msg); announce(msg); void load(); }} /> : null}
        {checking && research ? <CheckDialog research={research} projectId={projectId} sources={(view?.sources ?? []).filter((m) => picked.has(m.source.id)).map((m) => m.source)}
          onClose={() => setChecking(false)} onDone={(msg) => { setChecking(false); setPicked(new Set()); setNotice(msg); announce(msg); void load(); }} /> : null}
        {editing && research ? <EditDialog research={research} projectId={projectId} source={editing} onClose={() => setEditing(null)}
          onDone={(msg) => { setEditing(null); setNotice(msg); announce(msg); void load(); }} /> : null}
        {meanings ? <MeaningsDialog api={api} projectId={projectId} onClose={() => setMeanings(false)} /> : null}
      </div>
    </div>
  );
}
