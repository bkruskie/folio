// Node views and tools for equations, code blocks and computed outputs (ADR-0049).
// - Display equations draw with KaTeX, numbered as the exports number them; double-click edits.
// - The equation editor: LaTeX with a live preview, a symbol palette, label and numbering, and
//   the exporter's own check ("Word, PDF and web: ready" or the command it cannot convert).
// - A code block: language, caption ("Listing N"), line numbers; Run (Python, R, Julia,
//   JavaScript) or Check (Lean) with the interpreter on this computer, in Folio's sandbox. The
//   paper is saved first: only saved code runs. Results are the core's record of the run.
// - A computed output: what a recorded run produced, marked as computed, with its run, and
//   whether a newer run of that code gave different results.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Editor } from "@tiptap/core";
import { NodeViewContent, NodeViewWrapper, type NodeViewProps } from "@tiptap/react";
import { computeApi, originWords, resultWords, type OutputView, type RunView, type UnitIssue } from "../../data/compute.ts";
import { failureText } from "../../data/transport.ts";
import { ORIGIN_META, UNREPORTED_META } from "./extensions.ts";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin.ts";
import { CODE_LANGUAGES, SYMBOLS, insertBlockAtCaret, mathStorage, renderTex } from "./mathcode.ts";
import { Braces, Radical, Ruler, SquareFunction, TextCursorInput } from "lucide-react";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { formatDate, t, useT } from "../../i18n/index.ts";

function useNumbering(editor: Editor) {
  const s = mathStorage(editor);
  const [, setTick] = useState(0);
  useEffect(() => {
    const paint = () => setTick((tx) => tx + 1);
    s.views.add(paint);
    return () => { s.views.delete(paint); };
  }, [s]);
  return s.numbering;
}

function errText(e: unknown): string {
  if (e && typeof e === "object" && "summary" in e) return String((e as { summary: string }).summary);
  try { return failureText(e); } catch { return e instanceof Error ? e.message : String(e); }
}

// ---- Display equation -------------------------------------------------------------------------

export function MathBlockView({ node, editor, getPos, selected }: NodeViewProps) {
  const t = useT();
  const numbering = useNumbering(editor);
  const seg = node.attrs.segmentId as string | null;
  const number = seg ? numbering.bySegment.get(seg) : undefined;
  const r = useMemo(() => renderTex(node.attrs.latex as string, true), [node.attrs.latex]);
  const edit = () => {
    const pos = typeof getPos === "function" ? getPos() : null;
    if (typeof pos === "number") mathStorage(editor).editEquation({ pos, display: true });
  };
  return (
    <NodeViewWrapper className={`fo-math-block${selected ? " is-selected" : ""}`} data-math-block="">
      {/* Focusable, so a wide equation can be scrolled and edited from the keyboard (Enter). */}
      <div className="fo-math-body" onDoubleClick={edit} title={r.error ? t("paper.cannotBeDrawn", { error: r.error }) : t("paper.doubleClickOrPressEnter")}
        tabIndex={0} role="group" aria-label={(number ? t("paper.equationNPressEnter", { number }) : t("paper.equationPressEnterToEdit"))}
        onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); edit(); } }}
        dangerouslySetInnerHTML={{ __html: r.html }} />
      <span className="fo-math-number" aria-label={number ? t("paper.equation", { number }) : t("paper.unnumberedEquation")}>{number ?? ""}</span>
      {node.attrs.label ? <span className="fo-math-label">{node.attrs.label as string}</span> : null}
      {r.error ? <p className="fo-math-problem" role="note">{t("paper.thisLatexCannotBeDrawn", { error: r.error })}</p> : null}
    </NodeViewWrapper>
  );
}

// ---- Equation editor ----------------------------------------------------------------------------

export interface EquationDraft { latex: string; display: boolean; label: string; numbered: boolean }

export function EquationEditor({ initial, existing, onSave, onClose }: {
  initial: EquationDraft; existing: boolean;
  onSave: (d: EquationDraft) => void; onClose: () => void;
}) {
  const t = useT();
  const [d, setD] = useState<EquationDraft>(initial);
  const [check, setCheck] = useState<{ ok: boolean; problem: string | null; units?: UnitIssue[] } | null>(null);
  const area = useRef<HTMLTextAreaElement | null>(null);
  const preview = useMemo(() => renderTex(d.latex, d.display), [d.latex, d.display]);
  useEffect(() => {
    const api = computeApi();
    if (!api) { setCheck(null); return; }
    let live = true;
    const tx = setTimeout(() => { api.checkMath(d.latex).then((c) => { if (live) setCheck(c); }, () => {}); }, 250);
    return () => { live = false; clearTimeout(tx); };
  }, [d.latex]);
  const insert = (snippet: string) => {
    const el = area.current;
    const at = el ? el.selectionStart : d.latex.length;
    const end = el ? el.selectionEnd : at;
    const next = d.latex.slice(0, at) + snippet + d.latex.slice(end);
    setD({ ...d, latex: next });
    requestAnimationFrame(() => { el?.focus(); el?.setSelectionRange(at + snippet.length, at + snippet.length); });
  };
  const labelOk = !d.label || /^[A-Za-z0-9:_.-]{1,64}$/.test(d.label);
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
      <div role="dialog" aria-modal="true" aria-labelledby="fo-eq-h">
      <form className="fo-dialog fo-eq-dialog"
        onSubmit={(e) => { e.preventDefault(); if (labelOk && d.latex.trim()) onSave({ ...d, latex: d.latex.trim(), label: d.label.trim() }); }}>
        <h2 id="fo-eq-h">{existing ? t("paper.editEquation") : t("paper.insertEquation")}</h2>
        {!existing ? (
          <div className="fo-eq-kind" role="radiogroup" aria-label={t("paper.kindOfEquation")}>
            <label><input type="radio" checked={d.display} onChange={() => setD({ ...d, display: true })} />{" "}{t("paper.onItsOwnLine")}</label>
            <label><input type="radio" checked={!d.display} onChange={() => setD({ ...d, display: false })} />{" "}{t("paper.inTheText")}</label>
          </div>
        ) : null}
        <label className="fo-field">
          <span>{t("paper.latex")}</span>
          <textarea ref={area} className="fo-eq-source" rows={3} value={d.latex} autoFocus spellCheck={false} maxLength={4000}
            onChange={(e) => setD({ ...d, latex: e.target.value })} placeholder={t("paper.eGEMc2")} />
        </label>
        <div className="fo-eq-palette" aria-label={t("paper.symbols")}>
          {SYMBOLS.map((g) => (
            <div key={g.group} className="fo-eq-group" role="group" aria-label={g.group}>
              <span className="fo-muted">{g.group}</span>
              {g.items.map(([tex, label]) => (
                <button key={tex} type="button" title={tex} aria-label={t("paper.insert", { tex })} onClick={() => insert(tex)}>{label}</button>
              ))}
            </div>
          ))}
        </div>
        <div className="fo-eq-preview" role="group" aria-label={t("paper.preview")} dangerouslySetInnerHTML={{ __html: preview.html }} />
        {preview.error ? <p className="fo-math-problem" role="alert">{t("paper.cannotBeDrawn", { error: preview.error })}</p> : null}
        <p className="fo-muted" role="status">
          {check == null ? t("paper.exportsAreCheckedInThe") : check.ok ? t("paper.wordPdfAndWebExports") : t("paper.exportsWillPrintThisAs", { problem: check.problem })}
        </p>
        <UnitNotes issues={check?.units ?? []} />
        {d.display ? <>
          <label className="fo-field">
            <span>{t("paper.labelForReferencesOptional")}</span>
            <input value={d.label} maxLength={64} placeholder="eq:energy" onChange={(e) => setD({ ...d, label: e.target.value })} aria-invalid={!labelOk} />
          </label>
          {!labelOk ? <p className="fo-math-problem" role="alert">{t("paper.aLabelUsesLettersDigits")}</p> : null}
          <label className="fo-check"><input type="checkbox" checked={d.numbered} onChange={(e) => setD({ ...d, numbered: e.target.checked })} />{" "}{t("paper.numbered")}</label>
        </> : null}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-quiet" onClick={onClose}>{t("paper.cancel")}</button>
          <button type="submit" className="fo-primary" disabled={!d.latex.trim() || !labelOk}>{existing ? t("paper.save") : t("paper.insert2")}</button>
        </div>
      </form>
      </div>
    </div>
  );
}

/** Quantities whose units measure different things, added or set equal: suggestions to look
 *  at, each with both quantities drawn as the paper draws them. Nothing is changed. */
export function UnitNotes({ issues }: { issues: UnitIssue[] }) {
  const t = useT();
  if (!issues.length) return null;
  const pic = (tex: string) => <span className="fo-unit-q" dangerouslySetInnerHTML={{ __html: renderTex(tex, false).html }} />;
  const dim = (d: string) => d || t("mathsci.units.noUnit");
  return (
    <div className="fo-unit-notes" role="note" aria-label={t("mathsci.units.title")}>
      <strong><Ruler size={14} aria-hidden="true" focusable="false" /> {t("mathsci.units.title")}</strong>
      <InfoTip title={t("mathsci.units.title")} text={t("mathsci.units.info")} anchor="equations-units" />
      <ul>
        {issues.map((u, i) => {
          const [before, mid, after] = t("mathsci.units.mismatch", { a: "@@A@@", aDim: dim(u.a_dim), b: "@@B@@", bDim: dim(u.b_dim) }).split(/@@A@@|@@B@@/);
          return <li key={i}>{before}{pic(u.a)}{mid}{pic(u.b)}{after}</li>;
        })}
      </ul>
    </div>
  );
}

/** Toolbar buttons and the dialogs they open. */
export function MathCodeTools({ editor, bare, onApi }: {
  editor: Editor;
  /** The window draws the ribbon (ADR-0065): no buttons here, only the dialogs they open. */
  bare?: boolean | undefined;
  onApi?: ((a: { equation: () => void; equationInline: () => void; equationRef: () => void; code: () => void; insert: (latex: string) => void }) => void) | undefined;
}) {
  const t = useT();
  const [draft, setDraft] = useState<{ d: EquationDraft; pos: number | null } | null>(null);
  const [referencing, setReferencing] = useState(false);
  const numbering = useNumbering(editor);
  // Double-clicking an equation opens it here.
  useEffect(() => {
    const s = mathStorage(editor);
    s.editEquation = (at) => {
      if (!at) { setDraft({ d: { latex: "", display: true, label: "", numbered: true }, pos: null }); return; }
      const n = editor.state.doc.nodeAt(at.pos);
      if (!n) return;
      setDraft({ d: { latex: (n.attrs.latex as string) ?? "", display: at.display, label: (n.attrs.label as string) ?? "", numbered: n.attrs.numbered !== false }, pos: at.pos });
    };
    return () => { s.editEquation = () => {}; };
  }, [editor]);
  const save = (d: EquationDraft) => {
    const at = draft?.pos ?? null;
    if (at != null) {
      const n = editor.state.doc.nodeAt(at);
      if (n) editor.view.dispatch(editor.state.tr.setNodeMarkup(at, undefined, { ...n.attrs, latex: d.latex, ...(d.display ? { label: d.label || null, numbered: d.numbered } : {}) }));
    } else if (d.display) {
      insertBlockAtCaret(editor, "mathBlock", { latex: d.latex, label: d.label || null, numbered: d.numbered });
    } else {
      editor.chain().focus().insertContent({ type: "math", attrs: { latex: d.latex } }).run();
    }
    setDraft(null);
  };
  const labels = [...numbering.byLabel.entries()];
  const insertCode = () => editor.chain().focus().insertContent({ type: "codeBlock", attrs: { language: "python", lineNumbers: true } }).run();
  useEffect(() => {
    onApi?.({
      equation: () => setDraft({ d: { latex: "", display: true, label: "", numbered: true }, pos: null }),
      equationInline: () => setDraft({ d: { latex: "", display: false, label: "", numbered: false }, pos: null }),
      equationRef: () => setReferencing((r) => !r), code: insertCode,
      // A common formula from the ribbon's gallery: opened in the editor to check before it goes in.
      insert: (latex) => setDraft({ d: { latex, display: true, label: "", numbered: true }, pos: null }),
    });
  });
  const btn = (label: string, run: () => void, text: React.ReactNode) => (
    <button type="button" aria-label={label} data-tip={label} onMouseDown={(e) => e.preventDefault()} onClick={run}>{text}</button>
  );
  return <>
    {bare ? null : <>
    {btn(t("paper.insertAnEquation"), () => setDraft({ d: { latex: "", display: true, label: "", numbered: true }, pos: null }), <><Radical size={16} aria-hidden="true" /><span className="fo-tw">{t("paper.equation2")}</span></>)}
    {btn(t("paper.referToANumberedEquation"), () => setReferencing((r) => !r), <><SquareFunction size={16} aria-hidden="true" /><span className="fo-tw">{t("paper.eqRef")}</span></>)}
    {btn(t("paper.insertACodeBlock"), () => editor.chain().focus().insertContent({ type: "codeBlock", attrs: { language: "python", lineNumbers: true } }).run(), <><Braces size={16} aria-hidden="true" /><span className="fo-tw">{t("paper.code")}</span></>)}
    </>}
    {referencing ? (
      <span className={bare ? "fo-eqref-pick fo-findbar" : "fo-eqref-pick"} role="group" aria-label={t("paper.equationToReferTo")}>
        {labels.length ? labels.map(([l, n]) => (
          <button key={l} type="button" onMouseDown={(e) => e.preventDefault()}
            onClick={() => { editor.chain().focus().insertContent({ type: "eqref", attrs: { label: l } }).run(); setReferencing(false); }}>{n} {l}</button>
        )) : <span className="fo-muted">{t("paper.giveANumberedEquationA")}</span>}
      </span>
    ) : null}
    {draft ? <EquationEditor initial={draft.d} existing={draft.pos != null} onSave={save} onClose={() => setDraft(null)} /> : null}
  </>;
}

// ---- Code block ---------------------------------------------------------------------------------

async function sha256(text: string): Promise<string> {
  const b = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

function when(ms: number) {
  return formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });
}

/** Printed output as ordinary text of the paper, after the code block at `pos` and its outputs,
 *  recorded as the output of this run (ADR-0073): the student can then edit it like any words. */
export function insertRunText(editor: Editor, pos: number, r: RunView, o: OutputView): boolean {
  const block = editor.state.doc.nodeAt(pos);
  const text = (o.text ?? "").replace(/\s+$/, "");
  const para = editor.schema.nodes.paragraph;
  if (!block || !text || !para) return false;
  let at = pos + block.nodeSize;
  let next = editor.state.doc.nodeAt(at);
  while (next && next.type.name === "computedOutput") { at += next.nodeSize; next = editor.state.doc.nodeAt(at); }
  const paras = text.split("\n").slice(0, 200).map((line) => para.create(null, line ? editor.schema.text(line) : null));
  const origin: ChangeOrigin = { type: "run_output", run_id: r.id, output: o.idx };
  editor.view.dispatch(editor.state.tr.insert(at, paras).setMeta(ORIGIN_META, origin));
  return true;
}

export function CodeBlockView({ node, editor, getPos, updateAttributes }: NodeViewProps) {
  const t = useT();
  const numbering = useNumbering(editor);
  const seg = node.attrs.segmentId as string | null;
  const lang = (node.attrs.language as string) ?? "plain";
  const meta = CODE_LANGUAGES.find((l) => l.id === lang);
  const listing = seg ? numbering.listings.get(seg) : undefined;
  const lines = Math.max(1, node.textContent.split("\n").length);
  const [runs, setRuns] = useState<RunView[]>([]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [codeHash, setCodeHash] = useState<string | null>(null);
  const ctx = mathStorage(editor).context;
  const api = computeApi();
  const load = useCallback(async () => {
    if (!api || !ctx || !seg) return;
    try { setRuns(await api.runs(ctx.documentId, seg)); } catch { /* shown as no runs */ }
  }, [api, ctx, seg]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { void sha256(node.textContent).then(setCodeHash, () => setCodeHash(null)); }, [node.textContent]);
  const run = async () => {
    if (!api || !ctx || !seg) return;
    setBusy(true);
    setProblem(null);
    try {
      if (!(await ctx.flush())) { setProblem(t("paper.thePaperCouldNotBe")); return; }
      const r = await api.run(ctx.projectId, ctx.documentId, seg);
      setRuns((rs) => [r, ...rs]);
    } catch (e) { setProblem(errText(e)); } finally { setBusy(false); }
  };
  const stop = async () => { if (api && ctx && seg) { try { await api.stop(ctx.projectId, seg); } catch (e) { setProblem(errText(e)); } } };
  const insertOutput = (r: RunView, o: OutputView) => {
    const pos = typeof getPos === "function" ? getPos() : null;
    if (typeof pos !== "number") return;
    // After the block and any outputs already placed under it.
    let at = pos + node.nodeSize;
    let next = editor.state.doc.nodeAt(at);
    while (next && next.type.name === "computedOutput") { at += next.nodeSize; next = editor.state.doc.nodeAt(at); }
    const tr = editor.state.tr.insert(at, editor.schema.nodes.computedOutput!.create({ runId: r.id, output: o.idx }));
    // The node names its run; no typing happened, so no typed origin is claimed.
    editor.view.dispatch(tr.setMeta(UNREPORTED_META, true));
  };
  const insertText = (r: RunView, o: OutputView) => {
    const pos = typeof getPos === "function" ? getPos() : null;
    if (typeof pos === "number") insertRunText(editor, pos, r, o);
  };
  const latest = runs[0];
  const runnable = meta?.runnable ?? false;
  return (
    <NodeViewWrapper className="fo-code" data-language={lang}>
      <div className="fo-code-head" contentEditable={false}>
        {listing ? <strong>{t("paper.listing", { listing })}</strong> : null}
        <input className="fo-code-caption" aria-label={t("paper.listingCaption")} placeholder={t("paper.captionMakesItANumbered")} maxLength={500}
          value={(node.attrs.caption as string) ?? ""} onChange={(e) => updateAttributes({ caption: e.target.value || null })} />
        <select aria-label={t("paper.codeLanguage")} value={lang} onChange={(e) => updateAttributes({ language: e.target.value })}>
          {CODE_LANGUAGES.map((l) => <option key={l.id} value={l.id}>{l.label}</option>)}
        </select>
        <label className="fo-check"><input type="checkbox" checked={node.attrs.lineNumbers !== false} onChange={(e) => updateAttributes({ lineNumbers: e.target.checked })} />{" "}{t("paper.lineNumbers")}</label>
        {runnable ? (busy
          ? <button type="button" onClick={() => void stop()}>{t("paper.stop")}</button>
          : <button type="button" className="fo-primary" disabled={!api || !ctx} onClick={() => void run()}
            title={api ? undefined : t("paper.runningCodeNeedsTheDesktop")}>{lang === "lean" ? t("paper.check") : t("paper.run")}</button>) : null}
      </div>
      <pre className={node.attrs.lineNumbers !== false ? "fo-code-lines" : undefined} spellCheck={false}>
        {node.attrs.lineNumbers !== false ? (
          <span className="fo-code-gutter" aria-hidden="true" contentEditable={false}>
            {Array.from({ length: lines }, (_, i) => <span key={i}>{i + 1}</span>)}
          </span>
        ) : null}
        <NodeViewContent<"code"> as="code" className={`fo-code-text language-${lang}`} />
      </pre>
      <div contentEditable={false}>
        {busy ? <p className="fo-code-status" role="status">{lang === "lean" ? t("paper.checkingWithLean") : t("paper.runningInFolioSSandbox")}</p> : null}
        {problem ? <p className="fo-code-problem" role="alert">{problem}</p> : null}
        {latest ? <RunPanel run={latest} stale={codeHash != null && codeHash !== latest.code_sha256} onInsert={(o) => insertOutput(latest, o)} onInsertText={(o) => insertText(latest, o)} /> : null}
      </div>
    </NodeViewWrapper>
  );
}

function OutputBody({ run, o }: { run: RunView; o: OutputView }) {
  const t = useT();
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (o.kind !== "image") return;
    const api = computeApi();
    let live = true;
    api?.output(run.id, o.idx).then((r) => { if (live) setUrl(r.data_url); }, () => {});
    return () => { live = false; };
  }, [run.id, o.idx, o.kind]);
  if (o.kind === "image") return url ? <img src={url} alt={t("paper.computedOutput", { name: o.name })} /> : <span className="fo-muted">{t("paper.loadingThePicture")}</span>;
  if (o.kind === "table") {
    const rows = (o.text ?? "").trim().split("\n").slice(0, 50).map((l) => l.split(","));
    return (
      <table className="fo-computed-table"><tbody>
        {rows.map((r, i) => <tr key={i}>{r.map((c, k) => i === 0 ? <th key={k}>{c}</th> : <td key={k}>{c}</td>)}</tr>)}
      </tbody></table>
    );
  }
  return <pre className="fo-computed-text" tabIndex={0}>{o.text}</pre>;
}

export function RunPanel({ run, stale, onInsert, onInsertText }: { run: RunView; stale: boolean; onInsert: (o: OutputView) => void; onInsertText?: ((o: OutputView) => void) | undefined }) {
  const t = useT();
  const secs = ((run.finished_at - run.started_at) / 1000).toFixed(1);
  const proof = run.kind === "proof";
  const badge = proof ? `fo-run-badge fo-run-${run.result ?? "failed"}` : `fo-run-badge fo-run-${run.ended === "exited:0" ? "ok" : "stopped"}`;
  return (
    <section className="fo-run" aria-label={proof ? t("paper.leanCheck") : t("paper.lastRun")}>
      <div className="fo-run-head">
        <span className={badge}>{resultWords(run)}</span>
        <span>{run.interpreter_version} · {when(run.started_at)} · {secs} s</span>
        <span>{run.isolation === "none" ? t("paper.notIsolatedFromTheNetwork") : t("paper.noNetwork")}</span>
        {run.outputs_changed === true ? <span className="fo-run-changed">{t("paper.resultsChangedSinceTheRun")}</span> : null}
        {run.outputs_changed === false ? <span>{t("paper.sameResultsAsTheRun")}</span> : null}
      </div>
      {stale ? <p className="fo-run-stale" role="note">{t("paper.theCodeHasChangedSince", { proof: proof ? "yes" : "no" })}</p> : null}
      <p className="fo-muted fo-run-facts">{t("paper.code")}{" "}{run.code_sha256.slice(0, 12)} · {originWords(run.code_origins)}{run.lake_project ? t("paper.lakeProject", { lake_project: run.lake_project }) : ""}</p>
      {proof ? (
        <ol className="fo-lean-messages">
          {(run.messages ?? []).map((m, i) => (
            <li key={i} className={`fo-lean-${m.severity}`}>
              <span>{m.line != null ? t("paper.line", { line: m.line, mColumn: (m.column ?? 0) + 1 }) : ""}{m.severity}</span>
              <pre tabIndex={0}>{m.goals ? m.text.split("\n")[0] : m.text}</pre>
              {m.goals ? <pre className="fo-lean-goals" tabIndex={0} role="group" aria-label={t("paper.goals")}>{m.goals}</pre> : null}
            </li>
          ))}
          {!run.messages?.length ? <li className="fo-muted">{t("paper.leanReportedNoMessages")}</li> : null}
        </ol>
      ) : (
        <>
          {run.stderr.trim() ? <pre className="fo-run-stderr" tabIndex={0} role="group" aria-label={t("paper.errorsAndWarnings")}>{run.stderr.slice(-4000)}</pre> : null}
          {run.outputs.map((o) => (
            <div key={o.idx} className="fo-run-output">
              <div className="fo-run-output-head">
                <span>{o.kind === "text" ? t("paper.printedOutput") : o.kind === "image" ? t("paper.picture", { name: o.name }) : t("paper.table", { name: o.name })}</span>
                <button type="button" onClick={() => onInsert(o)}>{t("paper.insertInPaper")}</button>
                {o.kind === "text" && onInsertText && (o.text ?? "").trim() ? (
                  <button type="button" data-tip={t("mathsci.code.copyToTextTip")} aria-label={t("mathsci.code.copyToTextTip")} onClick={() => onInsertText(o)}>
                    <TextCursorInput size={14} aria-hidden="true" focusable="false" /> {t("mathsci.code.copyToText")}
                  </button>
                ) : null}
              </div>
              <OutputBody run={run} o={o} />
            </div>
          ))}
          {!run.outputs.length ? <p className="fo-muted">{t("paper.noOutput")}</p> : null}
        </>
      )}
    </section>
  );
}

// ---- Computed output in the paper ---------------------------------------------------------------

export function ComputedOutputView({ node, editor, updateAttributes, selected }: NodeViewProps) {
  const t = useT();
  const [run, setRun] = useState<RunView | null>(null);
  const [newer, setNewer] = useState<RunView | null>(null);
  const [missing, setMissing] = useState(false);
  const numbering = useNumbering(editor);
  const runId = node.attrs.runId as string;
  const idx = Number(node.attrs.output ?? 0);
  useEffect(() => {
    const api = computeApi();
    if (!api) return;
    let live = true;
    void (async () => {
      try {
        const r = await api.runById(runId);
        if (!live) return;
        if (!r) { setMissing(true); return; }
        setRun(r);
        const latest = (await api.runs(r.document_id, r.segment_id))[0];
        if (live) setNewer(latest && latest.id !== r.id ? latest : null);
      } catch { if (live) setMissing(true); }
    })();
    return () => { live = false; };
  }, [runId]);
  const o = run?.outputs.find((x) => x.idx === idx);
  const listing = run ? numbering.listings.get(run.segment_id) : undefined;
  return (
    <NodeViewWrapper className={`fo-computed${selected ? " is-selected" : ""}`} data-run={runId}>
      <div className="fo-computed-head" contentEditable={false}>
        <span className="fo-computed-badge">{t("paper.computedOutput2")}</span>
        {run ? <span>{listing ? t("paper.listing", { listing }) : t("paper.codeBlock")} · {run.interpreter_version} · {when(run.started_at)}</span> : null}
        {missing ? <span>{t("paper.thisRunIsNotIn")}</span> : null}
      </div>
      {run && o ? <OutputBody run={run} o={o} /> : !missing ? <p className="fo-muted">{computeApi() ? t("paper.loading") : t("paper.computedOutputsAreShownIn")}</p> : null}
      {newer ? (
        <p className="fo-computed-newer" contentEditable={false}>
          {newer.outputs_sha256 === run?.outputs_sha256 ? t("paper.aNewerRunOfThis") : t("paper.aNewerRunOfThis2")}
          {newer.outputs_sha256 !== run?.outputs_sha256 && newer.outputs.some((x) => x.idx === idx)
            ? <> <button type="button" className="fo-quiet" onClick={() => updateAttributes({ runId: newer.id })}>{t("paper.showTheNewerRun")}</button></> : null}
        </p>
      ) : null}
    </NodeViewWrapper>
  );
}
