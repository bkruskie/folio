// Class review (ADR-0071): a folder of `.folio` submissions read in the background, each verified
// and read in its own temporary copy, nothing written back. The class list: student or group,
// paper, words, style, record status, checkpoint matched, open issues per check, AI sessions and
// whether a submitted file matches a recorded export. Sortable and filterable; a row opens the
// submission for review, on its overview.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown, ArrowUp, ArrowUpDown, FileSpreadsheet, FolderSearch, FolderCheck, ShieldAlert, ShieldCheck, ShieldQuestion, Lock, X, Eye, KeyRound,
} from "lucide-react";
import { parseCheckpointCsv, rowFor, type ClassAnchor, type ClassList, type ClassRow, type InsightApi } from "../../data/insight.ts";
import { failureText } from "../../data/transport.ts";
import { formatNumber, useT, t } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { Badge, EmptyState, announce } from "../../components/guide.tsx";
import "./insight.css";

type Col = "who" | "paper" | "words" | "style" | "status" | "checkpoint" | "citations" | "writing" | "originality" | "accessibility" | "ai" | "submitted";
const COLS: Col[] = ["who", "paper", "words", "style", "status", "checkpoint", "citations", "writing", "originality", "accessibility", "ai", "submitted"];
const STATUS_RANK: Record<string, number> = { altered: 0, disagrees: 1, unreadable: 2, newer: 3, sealed: 4, not_covered: 5, intact: 6 };

export function who(r: ClassRow): string {
  if (r.people.length) return r.people.join(", ");
  if (r.author) return r.author;
  return r.file_name.replace(/\.folio$/i, "");
}

function StatusBadge({ r }: { r: ClassRow }) {
  const T = useT();
  const word = T("insight.class.status", { status: r.status });
  if (r.status === "intact") return <Badge kind="ok" icon={ShieldCheck}>{word}</Badge>;
  if (r.status === "sealed") return <Badge kind="info" icon={Lock}>{word}</Badge>;
  if (r.status === "not_covered") return <Badge kind="warn" icon={ShieldQuestion}>{word}</Badge>;
  return <Badge kind="danger" icon={ShieldAlert}>{word}</Badge>;
}

export function ClassReview({ api, onOpened, onClose }: { api: InsightApi; onOpened?: (() => void) | undefined; onClose: () => void }) {
  const T = useT();
  const [list, setList] = useState<ClassList | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [sort, setSort] = useState<{ col: Col; up: boolean }>({ col: "who", up: true });
  const [filter, setFilter] = useState("");
  const [onlyProblems, setOnlyProblems] = useState(false);
  const [anchors, setAnchors] = useState<Record<number, { fp: string; a: ClassAnchor | null }>>({});
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const csv = useRef<HTMLInputElement>(null);

  const load = useCallback(() => { api.classList().then(setList, (e) => setProblem(failureText(e))); }, [api]);
  useEffect(() => { load(); }, [load]);
  // Progress after each submission; the list is read again (at most a few times a second).
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const offP = api.onProgress?.((p) => {
      if (p.summary) setProblem(p.summary);
      if (!p.running) announce(T("insight.class.done", { count: p.done }));
      if (timer) return;
      timer = setTimeout(() => { timer = null; load(); }, p.running ? 250 : 0);
    });
    const offS = api.onSubmitted?.((r) => {
      if (r.ok) { setNote(T("insight.class.submittedMatched", { files: r.files, matched: r.matched })); announce(T("insight.class.submittedMatched", { files: r.files, matched: r.matched })); load(); }
      else setProblem(r.summary);
    });
    return () => { offP?.(); offS?.(); if (timer) clearTimeout(timer); };
  }, [api, load, T]);

  const check = async (index: number, fp: string) => {
    const clean = fp.replace(/\s+/g, "").toLowerCase();
    setAnchors((a) => ({ ...a, [index]: { fp: clean, a: null } }));
    try {
      const a = await api.classAnchor(index, clean);
      setAnchors((x) => ({ ...x, [index]: { fp: clean, a } }));
    } catch (e) { setProblem(failureText(e)); }
  };
  const importCsv = async (file: File) => {
    if (!list) return;
    const text = await new Promise<string>((ok, bad) => { const r = new FileReader(); r.onload = () => ok(String(r.result ?? "")); r.onerror = () => bad(r.error); r.readAsText(file); });
    const { rows, skipped } = parseCheckpointCsv(text);
    let matched = 0;
    const unknown: string[] = [];
    for (const r of rows) {
      const row = rowFor(list.rows, r.key);
      if (!row) { unknown.push(r.key); continue; }
      matched += 1;
      await check(row.index, r.fingerprint);
    }
    const msg = T("insight.class.csvRead", { matched, unknown: unknown.length, skipped });
    setNote(unknown.length ? `${msg} ${unknown.slice(0, 5).join(", ")}${unknown.length > 5 ? "…" : ""}` : msg);
    announce(msg);
  };

  const rows = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const all = (list?.rows ?? []).filter((r) => (!q || [who(r), r.file_name, r.paper_title, r.project_name].some((s) => s.toLowerCase().includes(q)))
      && (!onlyProblems || r.status !== "intact" || (r.citations_open ?? 0) > 0 || (anchors[r.index]?.a && anchors[r.index]!.a!.found_at == null)));
    const key = (r: ClassRow): string | number => {
      switch (sort.col) {
        case "who": return who(r).toLowerCase();
        case "paper": return r.paper_title.toLowerCase();
        case "words": return r.words;
        case "style": return r.style;
        case "status": return STATUS_RANK[r.status] ?? 9;
        case "checkpoint": { const a = anchors[r.index]?.a; return a ? (a.found_at != null ? 2 : 0) : 1; }
        case "citations": return r.citations_open ?? -1;
        case "writing": return r.writing_open ?? -1;
        case "originality": return r.originality_open ?? -1;
        case "accessibility": return r.accessibility_open ?? -1;
        case "ai": return r.ai_sessions;
        case "submitted": return r.submitted.length;
      }
    };
    return [...all].sort((a, b) => { const x = key(a), y = key(b); const c = x < y ? -1 : x > y ? 1 : 0; return sort.up ? c : -c; });
  }, [list, filter, onlyProblems, sort, anchors]);

  const open = async (r: ClassRow) => {
    if (!api.openRow) return;
    try { await api.openRow(r.index); onOpened?.(); } catch (e) { setProblem(failureText(e)); }
  };
  const count = (n: number | null) => (n == null ? <span className="fo-muted">{T("insight.class.notRun")}</span> : n === 0 ? <Badge kind="ok">{T("insight.check.clear")}</Badge> : <Badge kind="warn">{formatNumber(n)}</Badge>);

  if (!list) return <p className="fo-muted" role="status">{T("insight.reading")}</p>;
  const running = list.running;
  return (
    <section className="fo-insights fo-class" aria-labelledby="fo-class-h">
      <div className="fo-ins-head">
        <h2 id="fo-class-h">{T("insight.class.title")}</h2>
        <InfoTip title={T("insight.class.title")} text={T("insight.class.tip")} anchor="class-review" />
        {list.folder ? <span className="fo-muted">{T("insight.class.folder", { folder: list.folder, count: list.total })}</span> : null}
        <span className="fo-grow" />
        {api.reviewSeveral ? <button type="button" className="fo-secondary" onClick={() => void api.reviewSeveral!().catch((e) => setProblem(failureText(e)))}><FolderSearch size={14} aria-hidden="true" />{list.folder ? T("insight.class.another") : T("insight.class.choose")}</button> : null}
        <button type="button" className="fo-quiet" onClick={() => { void api.closeClass?.(); onClose(); }}><X size={14} aria-hidden="true" />{T("insight.close")}</button>
      </div>
      {problem ? <p role="alert" className="fo-ins-error">{problem}</p> : null}
      {!list.folder ? (
        <EmptyState icon={FolderSearch} title={T("insight.class.empty")}
          action={api.reviewSeveral ? { label: T("insight.class.choose"), onClick: () => void api.reviewSeveral!().catch((e) => setProblem(failureText(e))), icon: FolderSearch } : undefined} />
      ) : <>
        {running || list.done < list.total ? (
          <div className="fo-class-progress">
            <progress max={Math.max(1, list.total)} value={list.done} aria-label={T("insight.class.progress", { done: list.done, total: list.total })} />
            <span role="status">{running ? T("insight.class.progress", { done: list.done, total: list.total }) : T("insight.class.stopped", { done: list.done, total: list.total })}</span>
            {running && api.cancel ? <button type="button" className="fo-secondary" onClick={() => void api.cancel!()}><X size={14} aria-hidden="true" />{T("insight.class.cancel")}</button> : null}
          </div>
        ) : null}
        <div className="fo-class-tools">
          <label className="fo-class-filter"><span>{T("insight.class.filter")}</span>
            <input type="search" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={T("insight.class.filterHint")} /></label>
          <label className="fo-class-check"><input type="checkbox" checked={onlyProblems} onChange={(e) => setOnlyProblems(e.target.checked)} />{T("insight.class.onlyProblems")}</label>
          <span className="fo-grow" />
          {api.matchSubmitted ? <button type="button" className="fo-secondary" disabled={running} onClick={() => void api.matchSubmitted!()}><FolderCheck size={14} aria-hidden="true" />{T("insight.class.submitted")}</button> : null}
          <button type="button" className="fo-secondary" disabled={running} onClick={() => csv.current?.click()}><FileSpreadsheet size={14} aria-hidden="true" />{T("insight.class.csv")}</button>
          <InfoTip title={T("insight.class.csv")} text={T("insight.class.csvTip")} anchor="class-review-checkpoints" />
          <input ref={csv} type="file" accept=".csv,.txt,text/csv,text/plain" hidden aria-hidden="true" tabIndex={-1}
            onChange={(e) => { const f = e.target.files?.[0]; if (f) void importCsv(f); e.target.value = ""; }} />
        </div>
        {note ? <p className="fo-muted" role="status">{note}</p> : null}
        {list.submitted_folder ? <p className="fo-muted">{T("insight.class.submittedFrom", { folder: list.submitted_folder, files: list.submitted_files })}</p> : null}
        <div className="fo-class-wrap">
          <table className="fo-table fo-class-table" aria-rowcount={rows.length + 1}>
            <caption className="fo-sr">{T("insight.class.caption", { count: rows.length })}</caption>
            <thead>
              <tr>{COLS.map((c) => {
                const on = sort.col === c;
                const Icon = on ? (sort.up ? ArrowUp : ArrowDown) : ArrowUpDown;
                return (
                  <th key={c} scope="col" aria-sort={on ? (sort.up ? "ascending" : "descending") : "none"}>
                    <button type="button" className="fo-class-sort" onClick={() => setSort({ col: c, up: on ? !sort.up : true })}>
                      {T("insight.class.col", { col: c })}<Icon size={12} aria-hidden="true" />
                    </button>
                  </th>
                );
              })}</tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const an = anchors[r.index];
                const readable = !["sealed", "altered", "unreadable", "newer"].includes(r.status);
                return (
                  <tr key={r.index}>
                    <th scope="row">
                      <div className="fo-class-who">
                        <strong>{who(r)}</strong>{r.group ? <span className="fo-muted">{T("insight.class.group")}</span> : null}
                        <span className="fo-muted">{r.file_name}</span>
                        {api.openRow && r.status !== "altered" && r.status !== "unreadable" && r.status !== "newer"
                          ? <button type="button" className="fo-secondary" onClick={() => void open(r)} aria-label={T("insight.class.openFor", { who: who(r) })}><Eye size={13} aria-hidden="true" />{T("insight.class.open")}</button> : null}
                      </div>
                    </th>
                    <td>{readable ? (r.paper_title || <span className="fo-muted">{T("insight.class.untitled")}</span>) : ""}</td>
                    <td>{readable ? formatNumber(r.words) : ""}</td>
                    <td>{readable ? r.style.toUpperCase().replace("_", " ") : ""}</td>
                    <td><StatusBadge r={r} />{r.status_detail ? <div className="fo-muted fo-class-detail">{r.status_detail}</div> : null}</td>
                    <td>
                      {an?.a ? (an.a.found_at != null ? <Badge kind="ok" icon={ShieldCheck}>{T("insight.class.cpFound", { at: an.a.found_at, events: an.a.events })}</Badge>
                        : <Badge kind="danger" icon={ShieldAlert}>{an.a.well_formed ? T("insight.class.cpNotFound") : T("insight.class.cpMalformed")}</Badge>)
                        : <span className="fo-muted">{T("insight.class.cpNone", { count: r.checkpoints })}</span>}
                      {readable ? (editing === r.index ? (
                        <form className="fo-class-fp" onSubmit={(e) => { e.preventDefault(); void check(r.index, draft); setEditing(null); }}>
                          <label className="fo-sr" htmlFor={`fo-fp-${r.index}`}>{T("insight.class.fpFor", { who: who(r) })}</label>
                          <input id={`fo-fp-${r.index}`} value={draft} onChange={(e) => setDraft(e.target.value)} spellCheck={false} autoComplete="off" placeholder={t("review.64Characters")} autoFocus />
                          <button type="submit" className="fo-secondary">{T("review.compare")}</button>
                          <button type="button" className="fo-quiet" onClick={() => setEditing(null)}>{T("insight.cancel")}</button>
                        </form>
                      ) : <button type="button" className="fo-quiet" onClick={() => { setEditing(r.index); setDraft(an?.fp ?? ""); }} aria-label={T("insight.class.fpFor", { who: who(r) })}><KeyRound size={13} aria-hidden="true" />{T("insight.class.enterFp")}</button>) : null}
                    </td>
                    <td>{readable ? count(r.citations_open) : ""}</td>
                    <td>{readable ? count(r.writing_open) : ""}</td>
                    <td>{readable ? count(r.originality_open) : ""}</td>
                    <td>{readable ? count(r.accessibility_open) : ""}</td>
                    <td>{readable ? formatNumber(r.ai_sessions) : ""}</td>
                    <td>{!list.submitted_folder ? <span className="fo-muted">{T("insight.class.noSubmitted")}</span>
                      : r.submitted.length ? <Badge kind="ok" icon={ShieldCheck}>{r.submitted.join(", ")}</Badge>
                      : <Badge kind="warn">{T("insight.class.noMatch", { exports: r.exports })}</Badge>}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        {rows.length === 0 && list.rows.length > 0 ? <p className="fo-muted">{T("insight.class.noneShown")}</p> : null}
      </>}
    </section>
  );
}
