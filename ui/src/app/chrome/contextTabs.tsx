// Contextual tabs (ADR-0062), as Word's: a coloured tab at the end of the tab row while the cursor
// is in an equation, a code block, a Lean proof or a table, gone when it leaves. Each kind is a
// function from the paper and where the cursor is to commands (so the palette lists them too) and
// a tab; a new kind is one more entry in `KINDS`.
import { useEditorState } from "@tiptap/react";
import { NodeSelection } from "@tiptap/pm/state";
import {
  ArrowDownToLine, ArrowLeftToLine, ArrowRightToLine, ArrowUpToLine, Columns3, Hash, Link2, ListOrdered, Merge, Pencil, Play, Rows3, ShieldCheck,
  Sigma, Split, Square, TableProperties, Trash2, Code2, Radical, Omega, type LucideIcon,
} from "lucide-react";
import type { Command } from "../commands.ts";
import { CODE_LANGUAGES, mathStorage } from "../paper/mathcode.ts";
import type { PaperChrome } from "./paperBridge.ts";
import type { RibbonTab } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";

export type ObjectContext =
  | { kind: "table" }
  | { kind: "equation"; pos: number; display: boolean }
  | { kind: "code" | "lean"; pos: number; language: string }
  | null;

/** What kind of object the cursor is in. */
export function useObjectContext(p: PaperChrome | null): ObjectContext {
  return useEditorState({
    editor: p?.editor ?? null,
    selector: ({ editor: e }): ObjectContext => {
      if (!e) return null;
      const sel = e.state.selection;
      if (sel instanceof NodeSelection && (sel.node.type.name === "mathBlock" || sel.node.type.name === "math")) return { kind: "equation", pos: sel.from, display: sel.node.type.name === "mathBlock" };
      const $f = sel.$from;
      for (let d = $f.depth; d > 0; d -= 1) {
        const n = $f.node(d);
        if (n.type.name === "codeBlock") { const language = String(n.attrs.language ?? "plain"); return { kind: language === "lean" ? "lean" : "code", pos: $f.before(d), language }; }
      }
      return e.isActive("table") ? { kind: "table" } : null;
    },
    equalityFn: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  }) ?? null;
}

const X = RS.context;

function codeButton(p: PaperChrome, pos: number, label: RegExp): HTMLButtonElement | null {
  const dom = p.editor.view.nodeDOM(pos) as HTMLElement | null;
  return [...(dom?.querySelectorAll<HTMLButtonElement>(".fo-code-head button") ?? [])].find((b) => label.test(b.textContent ?? "")) ?? null;
}

/** Commands and the tab for the object the cursor is in. */
export function contextual(p: PaperChrome | null, ctx: ObjectContext): { commands: Command[]; tabs: RibbonTab[] } {
  if (!p || !ctx || p.readOnly) return { commands: [], tabs: [] };
  const ed = p.editor;
  const c = () => ed.chain().focus();
  const g = X.group;
  const cmd = (id: string, label: string, icon: LucideIcon, run: () => void, extra: Partial<Command> = {}): Command => ({ id, label, group: g, icon, edits: true, run, ...extra });
  if (ctx.kind === "table") {
    const commands = [
      cmd("t-row-above", X.rowAbove, ArrowUpToLine, () => c().addRowBefore().run()),
      cmd("t-row-below", X.rowBelow, ArrowDownToLine, () => c().addRowAfter().run()),
      cmd("t-col-left", X.colLeft, ArrowLeftToLine, () => c().addColumnBefore().run()),
      cmd("t-col-right", X.colRight, ArrowRightToLine, () => c().addColumnAfter().run()),
      cmd("t-del-row", X.delRow, Rows3, () => c().deleteRow().run()),
      cmd("t-del-col", X.delCol, Columns3, () => c().deleteColumn().run()),
      cmd("t-merge", X.merge, Merge, () => c().mergeCells().run()),
      cmd("t-split", X.split, Split, () => c().splitCell().run()),
      cmd("t-header", X.headerRow, Square, () => c().toggleHeaderRow().run()),
    ];
    return { commands, tabs: [{ id: "table", label: RS.tabs.table.label, tip: RS.tabs.table.tip, contextual: true, groups: [
      { id: "rows", label: X.rowsCols, icon: Rows3, items: [{ cmd: "t-row-above", short: X.above, big: true }, { cmd: "t-row-below", short: X.below, big: true },
        { cmd: "t-col-left", short: X.left, big: true }, { cmd: "t-col-right", short: X.right, big: true }] },
      { id: "delete", label: X.delete, icon: Trash2, items: [{ cmd: "t-del-row", short: X.delRowShort, row: true }, { cmd: "t-del-col", short: X.delColShort, row: true }, { cmd: "p-del-table", short: X.delTableShort, row: true }] },
      { id: "merge", label: X.mergeGroup, icon: Merge, items: [{ cmd: "t-merge", short: X.mergeShort, row: true }, { cmd: "t-split", short: X.splitShort, row: true }] },
      { id: "props", label: X.tableGroup, icon: TableProperties, items: [{ cmd: "t-header", short: X.headerRowShort, row: true }, { cmd: "p-table-props", short: X.propsShort, big: true }] },
    ] }] };
  }
  if (ctx.kind === "equation") {
    const node = ed.state.doc.nodeAt(ctx.pos);
    const latex = String(node?.attrs.latex ?? "");
    const append = (snippet: string) => {
      ed.view.dispatch(ed.state.tr.setNodeMarkup(ctx.pos, undefined, { ...node?.attrs, latex: `${latex}${latex ? " " : ""}${snippet}` }));
      mathStorage(ed).editEquation({ pos: ctx.pos, display: ctx.display });
    };
    const commands = [
      cmd("eq-edit", X.editEq, Pencil, () => mathStorage(ed).editEquation({ pos: ctx.pos, display: ctx.display })),
      cmd("eq-number", X.numberEq, Hash, () => ed.view.dispatch(ed.state.tr.setNodeMarkup(ctx.pos, undefined, { ...node?.attrs, numbered: node?.attrs.numbered === false })),
        { pressed: ctx.display && node?.attrs.numbered !== false, unavailable: ctx.display ? undefined : X.inlineNoNumber }),
      cmd("eq-ref", X.refEq, Link2, () => p.act.equationRef()),
    ];
    const gallery = (id: string, label: string, short: string, icon: LucideIcon, entries: [string, string][]) =>
      ({ menu: id, label, short, icon, big: true, edits: true, entries: () => entries.map(([l, tex]) => ({ label: `${l}   ${tex}`, run: () => append(tex) })) });
    return { commands, tabs: [{ id: "equation", label: X.equationTab, tip: "J", contextual: true, groups: [
      { id: "edit", label: X.eqGroup, icon: Radical, items: [{ cmd: "eq-edit", short: X.editEqShort, big: true }, { cmd: "eq-number", short: X.numberShort, row: true }, { cmd: "eq-ref", short: X.refShort, row: true }] },
      { id: "structures", label: X.structures, icon: Sigma, items: [
        gallery("eq-frac", X.fraction, X.fractionShort, Radical, [["Fraction", "\\frac{a}{b}"], ["Inline fraction", "a/b"], ["Binomial", "\\binom{n}{k}"]]),
        gallery("eq-script", X.script, X.scriptShort, Hash, [["Superscript", "x^{2}"], ["Subscript", "x_{i}"], ["Both", "x_{i}^{2}"]]),
        gallery("eq-radical", X.radical, X.radicalShort, Radical, [["Square root", "\\sqrt{x}"], ["Nth root", "\\sqrt[n]{x}"]]),
        gallery("eq-integral", X.integral, X.integralShort, Sigma, [["Integral", "\\int_{a}^{b} f(x)\\,dx"], ["Double integral", "\\iint_{D} f\\,dA"], ["Contour integral", "\\oint_{C} f\\,ds"]]),
        gallery("eq-large", X.large, X.largeShort, Sigma, [["Sum", "\\sum_{i=1}^{n}"], ["Product", "\\prod_{i=1}^{n}"], ["Union", "\\bigcup_{i}"]]),
        gallery("eq-brackets", X.brackets, X.bracketsShort, Code2, [["Parentheses", "\\left( x \\right)"], ["Square brackets", "\\left[ x \\right]"], ["Absolute value", "\\left| x \\right|"], ["Cases", "\\begin{cases} a & x > 0 \\\\ b & x \\le 0 \\end{cases}"]]),
        gallery("eq-func", X.functions, X.functionsShort, Sigma, [["Sine", "\\sin\\theta"], ["Natural log", "\\ln x"], ["Limit", "\\lim_{x \\to \\infty}"], ["Exponential", "e^{x}"]]),
        gallery("eq-accent", X.accents, X.accentsShort, Pencil, [["Bar", "\\bar{x}"], ["Hat", "\\hat{x}"], ["Vector", "\\vec{v}"], ["Dot", "\\dot{x}"]]),
        gallery("eq-matrix", X.matrix, X.matrixShort, TableProperties, [["2 × 2 matrix", "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}"], ["3 × 1 vector", "\\begin{pmatrix} x \\\\ y \\\\ z \\end{pmatrix}"]]),
      ] },
      { id: "symbols", label: X.symbols, icon: Omega, items: [gallery("eq-symbols", X.symbolsLong, X.symbolsShort, Omega, [
        ["alpha", "\\alpha"], ["beta", "\\beta"], ["theta", "\\theta"], ["lambda", "\\lambda"], ["sigma", "\\sigma"], ["pi", "\\pi"],
        ["plus or minus", "\\pm"], ["times", "\\times"], ["less or equal", "\\le"], ["greater or equal", "\\ge"], ["not equal", "\\ne"], ["approximately", "\\approx"],
        ["right arrow", "\\rightarrow"], ["implies", "\\Rightarrow"], ["infinity", "\\infty"], ["partial", "\\partial"], ["element of", "\\in"], ["for all", "\\forall"],
      ])] },
    ] }] };
  }
  // A code block or a Lean proof.
  const lean = ctx.kind === "lean";
  const node = ed.state.doc.nodeAt(ctx.pos);
  const set = (attrs: Record<string, unknown>) => ed.view.dispatch(ed.state.tr.setNodeMarkup(ctx.pos, undefined, { ...node?.attrs, ...attrs }));
  const runnable = CODE_LANGUAGES.find((l) => l.id === ctx.language)?.runnable ?? false;
  const commands = [
    cmd("code-run", lean ? X.checkProof : X.run, Play, () => codeButton(p, ctx.pos, lean ? /^Check$/ : /^Run$/)?.click(),
      { edits: false, unavailable: runnable ? undefined : X.notRunnable }),
    cmd("code-stop", X.stop, Square, () => codeButton(p, ctx.pos, /^Stop$/)?.click(), { edits: false }),
    cmd("code-lines", X.lineNumbers, ListOrdered, () => set({ lineNumbers: node?.attrs.lineNumbers === false }), { pressed: node?.attrs.lineNumbers !== false }),
  ];
  return { commands, tabs: [{ id: lean ? "lean" : "code", label: lean ? X.leanTab : X.codeTab, tip: "J", contextual: true, groups: [
    { id: "run", label: lean ? X.leanGroup : X.runGroup, icon: Play, items: [{ cmd: "code-run", short: lean ? X.checkShort : X.runShort, big: true }, { cmd: "code-stop", short: X.stop, row: true }] },
    { id: "language", label: X.language, icon: Code2, items: [{ menu: "code-lang", label: X.languageLong, short: CODE_LANGUAGES.find((l) => l.id === ctx.language)?.label ?? ctx.language, icon: Code2, big: true, edits: true,
      entries: () => CODE_LANGUAGES.map((l) => ({ label: l.label, checked: l.id === ctx.language, run: () => set({ language: l.id }) })) }] },
    { id: "show", label: X.show, icon: ListOrdered, items: [{ cmd: "code-lines", short: X.lineNumbers, check: true }] },
    { id: "safety", label: X.safety, icon: ShieldCheck, items: [{ custom: "code-safety", label: X.safetyLine, render: () => (
      <span className="fo-rb-status"><ShieldCheck size={16} aria-hidden="true" focusable="false" /><span>{X.safetyLine}</span></span>
    ) }] },
  ] }] };
}
