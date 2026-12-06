// Contextual tabs (ADR-0065), as Word's: a coloured tab at the end of the tab row while the cursor
// is in an equation, a code block, a Lean proof or a table, gone when it leaves. Each kind is a
// function from the paper and where the cursor is to commands (so the palette lists them too) and
// a tab; a new kind is one more entry in `KINDS`.
import { useEditorState } from "@tiptap/react";
import { NodeSelection } from "@tiptap/pm/state";
import {
  ArrowDownToLine, ArrowLeftToLine, ArrowRightToLine, ArrowUpToLine, Columns3, Hash, Link2, ListOrdered, Merge, Pencil, Play, Rows3, ShieldCheck,
  Sigma, Split, Square, TableProperties, Trash2, Code2, Radical, Omega, type LucideIcon,
  TextWrap, AlignLeft, AlignCenter, AlignRight, Scaling, RectangleHorizontal, AlignVerticalSpaceAround, Image as ImageIcon,
} from "lucide-react";
import type { Command } from "../commands.ts";
import { CODE_LANGUAGES, mathStorage } from "../paper/mathcode.ts";
import { ALIGNS, WIDTHS, WRAPS, arrangePicture, type Align, type Wrap } from "../paper/insertObjects.ts";
import { t } from "../../i18n/index.ts";
import type { PaperChrome } from "./paperBridge.ts";
import type { RibbonTab } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";

export type ObjectContext =
  | { kind: "table" }
  | { kind: "equation"; pos: number; display: boolean }
  | { kind: "code" | "lean"; pos: number; language: string }
  | { kind: "picture"; pos: number; wrap: Wrap; align: Align; width: number | null }
  | null;

/** What kind of object the cursor is in. */
export function useObjectContext(p: PaperChrome | null): ObjectContext {
  return useEditorState({
    editor: p?.editor ?? null,
    selector: ({ editor: e }): ObjectContext => {
      if (!e) return null;
      const sel = e.state.selection;
      if (sel instanceof NodeSelection && (sel.node.type.name === "mathBlock" || sel.node.type.name === "math")) return { kind: "equation", pos: sel.from, display: sel.node.type.name === "mathBlock" };
      if (sel instanceof NodeSelection && sel.node.type.name === "image") {
        const a = sel.node.attrs;
        return { kind: "picture", pos: sel.from, wrap: (a.wrap as Wrap | null) ?? "inline", align: (a.align as Align | null) ?? "center", width: (a.width as number | null) ?? null };
      }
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
  if (ctx.kind === "picture") return pictureTab(p, ctx, cmd);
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
        gallery("eq-frac", X.fraction, X.fractionShort, Radical, [[RS.eqn.fraction, "\\frac{a}{b}"], [RS.eqn.inlineFraction, "a/b"], [RS.eqn.binomial, "\\binom{n}{k}"]]),
        gallery("eq-script", X.script, X.scriptShort, Hash, [[RS.eqn.superscript, "x^{2}"], [RS.eqn.subscript, "x_{i}"], [RS.eqn.both, "x_{i}^{2}"]]),
        gallery("eq-radical", X.radical, X.radicalShort, Radical, [[RS.eqn.sqrt, "\\sqrt{x}"], [RS.eqn.nthRoot, "\\sqrt[n]{x}"]]),
        gallery("eq-integral", X.integral, X.integralShort, Sigma, [[RS.eqn.integral, "\\int_{a}^{b} f(x)\\,dx"], [RS.eqn.doubleIntegral, "\\iint_{D} f\\,dA"], [RS.eqn.contour, "\\oint_{C} f\\,ds"]]),
        gallery("eq-large", X.large, X.largeShort, Sigma, [[RS.eqn.sum, "\\sum_{i=1}^{n}"], [RS.eqn.product, "\\prod_{i=1}^{n}"], [RS.eqn.union, "\\bigcup_{i}"]]),
        gallery("eq-brackets", X.brackets, X.bracketsShort, Code2, [[RS.eqn.parens, "\\left( x \\right)"], [RS.eqn.square, "\\left[ x \\right]"], [RS.eqn.abs, "\\left| x \\right|"], [RS.eqn.cases, "\\begin{cases} a & x > 0 \\\\ b & x \\le 0 \\end{cases}"]]),
        gallery("eq-func", X.functions, X.functionsShort, Sigma, [[RS.eqn.sine, "\\sin\\theta"], [RS.eqn.ln, "\\ln x"], [RS.eqn.limit, "\\lim_{x \\to \\infty}"], [RS.eqn.exp, "e^{x}"]]),
        gallery("eq-accent", X.accents, X.accentsShort, Pencil, [[RS.eqn.bar, "\\bar{x}"], [RS.eqn.hat, "\\hat{x}"], [RS.eqn.vector, "\\vec{v}"], [RS.eqn.dot, "\\dot{x}"]]),
        gallery("eq-matrix", X.matrix, X.matrixShort, TableProperties, [[RS.eqn.matrix22, "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}"], [RS.eqn.vector31, "\\begin{pmatrix} x \\\\ y \\\\ z \\end{pmatrix}"]]),
      ] },
      { id: "symbols", label: X.symbols, icon: Omega, items: [gallery("eq-symbols", X.symbolsLong, X.symbolsShort, Omega, [
        [RS.sym.alpha, "\\alpha"], [RS.sym.beta, "\\beta"], [RS.sym.theta, "\\theta"], [RS.sym.lambda, "\\lambda"], [RS.sym.sigma, "\\sigma"], [RS.sym.pi, "\\pi"],
        [RS.sym.pm, "\\pm"], [RS.sym.times, "\\times"], [RS.sym.le, "\\le"], [RS.sym.ge, "\\ge"], [RS.sym.ne, "\\ne"], [RS.sym.approx, "\\approx"],
        [RS.sym.rightarrow, "\\rightarrow"], [RS.sym.implies, "\\Rightarrow"], [RS.sym.infinity, "\\infty"], [RS.sym.partial, "\\partial"], [RS.sym.in, "\\in"], [RS.sym.forall, "\\forall"],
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

/** Picture Format (ADR-0074), as Word's contextual tab while a picture is selected: Arrange (how
 *  words wrap around it and which side it sits on), Size (its width, as a share of the column)
 *  and its caption. Kept as the picture's attributes; DOCX, PDF and HTML keep what they can. */
function pictureTab(p: PaperChrome, ctx: Extract<ObjectContext, { kind: "picture" }>,
  cmd: (id: string, label: string, icon: LucideIcon, run: () => void, extra?: Partial<Command>) => Command): { commands: Command[]; tabs: RibbonTab[] } {
  const ed = p.editor;
  const wrapIcon: Record<Wrap, LucideIcon> = { inline: RectangleHorizontal, square: TextWrap, topBottom: AlignVerticalSpaceAround };
  const alignIcon: Record<Align, LucideIcon> = { left: AlignLeft, center: AlignCenter, right: AlignRight };
  const commands = [
    ...WRAPS.map((w) => cmd(`pic-wrap-${w}`, t(`insert.arrange.wrap.${w}`), wrapIcon[w], () => arrangePicture(ed, ctx.pos, { wrap: w === "inline" ? null : w }),
      { pressed: ctx.wrap === w, keywords: t("insert.kw.wrap") })),
    ...ALIGNS.map((a) => cmd(`pic-align-${a}`, t(`insert.arrange.align.${a}`), alignIcon[a], () => arrangePicture(ed, ctx.pos, { align: a === "center" ? null : a }),
      { pressed: ctx.align === a, keywords: t("insert.kw.align") })),
  ];
  const width = (w: number | null) => (w == null ? t("insert.arrange.widthFit") : t("insert.arrange.widthPct", { n: w }));
  return { commands, tabs: [{ id: "picture", label: t("insert.arrange.tab"), tip: "J", contextual: true, groups: [
    { id: "arrange", label: t("insert.arrange.group"), icon: TextWrap, items: [
      { menu: "pic-wrap", label: t("insert.arrange.wrapLong"), short: t("insert.arrange.wrapShort"), icon: wrapIcon[ctx.wrap], big: true, edits: true,
        entries: () => WRAPS.map((w) => ({ label: t(`insert.arrange.wrap.${w}`), icon: wrapIcon[w], checked: ctx.wrap === w, run: () => arrangePicture(ed, ctx.pos, { wrap: w === "inline" ? null : w }) })) },
      { cmd: "pic-align-left", short: t("insert.arrange.align.leftShort"), row: true },
      { cmd: "pic-align-center", short: t("insert.arrange.align.centerShort"), row: true },
      { cmd: "pic-align-right", short: t("insert.arrange.align.rightShort"), row: true },
    ] },
    { id: "size", label: t("insert.arrange.sizeGroup"), icon: Scaling, items: [
      { menu: "pic-width", label: t("insert.arrange.widthLong"), short: width(ctx.width), icon: Scaling, big: true, edits: true,
        entries: () => WIDTHS.map((w) => ({ label: width(w), checked: ctx.width === w, run: () => arrangePicture(ed, ctx.pos, { width: w }) })) },
    ] },
    { id: "caption", label: t("insert.arrange.captionGroup"), icon: ImageIcon, items: [{ cmd: "p-caption", short: t("insert.caption.short"), big: true }] },
  ] }] };
}
