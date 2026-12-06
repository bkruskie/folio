// Contextual tabs (ADR-0065), as Word's: a coloured tab at the end of the tab row while the cursor
// is in an equation, a code block, a Lean proof or a table, gone when it leaves. Each kind is a
// function from the paper and where the cursor is to commands (so the palette lists them too) and
// a tab; a new kind is one more entry in `KINDS`.
import { useEditorState } from "@tiptap/react";
import { NodeSelection } from "@tiptap/pm/state";
import {
  ArrowDownToLine, ArrowLeftToLine, ArrowRightToLine, ArrowUpToLine, Columns3, Hash, Link2, ListOrdered, Merge, Pencil, Play, Rows3, ShieldCheck,
  Sigma, Split, Square, TableProperties, Trash2, Code2, Radical, Omega, type LucideIcon,
  TextWrap, AlignLeft, AlignCenter, AlignRight, Scaling, RectangleHorizontal, AlignVerticalSpaceAround, Image as ImageIcon, ScanText, BadgeCheck, Table2,
} from "lucide-react";
import type { Command } from "../commands.ts";
import { CODE_LANGUAGES, mathStorage } from "../paper/mathcode.ts";
import { ALIGNS, WIDTHS, WRAPS, arrangePicture, type Align, type Wrap } from "../paper/insertObjects.ts";
import { flipPicture, resetPicture, rotatePicture, transformed } from "../paper/pictureTransform.ts";
import { setCropping } from "../paper/review.ts";
import { PictureWidthField } from "../paper/PictureDialogs.tsx";
import { Crop, FlipHorizontal2, FlipVertical2, RotateCcw, RotateCcwSquare, RotateCw } from "lucide-react";
import { t } from "../../i18n/index.ts";
import type { PaperChrome } from "./paperBridge.ts";
import type { RibbonTab } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";
import { CHEM_ICON, CHEMISTRY, COMMON, STRUCTURES, UNITS, UNITS_ICON, galleryMenu } from "./equationGallery.tsx";
import { BarChart3 } from "lucide-react";
import { CHART_KINDS, type ChartKind } from "../paper/chart.ts";
import { KIND_ICONS, chartStorage } from "../paper/ChartView.tsx";
import type { Editor } from "@tiptap/core";

/** Put a chart of the table holding the cursor right after that table, as a figure titled like
 *  the table, and select it. */
export function insertChart(ed: Editor, kind: ChartKind): boolean {
  const $f = ed.state.selection.$from;
  for (let d = $f.depth; d > 0; d -= 1) {
    const n = $f.node(d);
    if (n.type.name !== "table") continue;
    const seg = n.attrs.segmentId as string | null;
    const type = ed.schema.nodes.chart;
    if (!seg || !type) return false;
    const at = $f.after(d);
    const title = ((n.attrs.tableTitle as string | null) ?? "").trim() || null;
    ed.view.dispatch(ed.state.tr.insert(at, type.create({ table: seg, kind, figureTitle: title })).scrollIntoView());
    return true;
  }
  return false;
}

export type ObjectContext =
  | { kind: "table" }
  | { kind: "equation"; pos: number; display: boolean }
  | { kind: "code" | "lean"; pos: number; language: string }
  | { kind: "picture"; pos: number; wrap: Wrap; align: Align; width: number | null; figure?: boolean; changed?: boolean }
  | { kind: "chart"; pos: number; chart: ChartKind; alt: boolean }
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
        return { kind: "picture", pos: sel.from, wrap: (a.wrap as Wrap | null) ?? "inline", align: (a.align as Align | null) ?? "center", width: (a.width as number | null) ?? null, figure: !!a.figure,
          changed: transformed(a) || a.width != null };
      }
      if (sel instanceof NodeSelection && sel.node.type.name === "chart") {
        return { kind: "chart", pos: sel.from, chart: (sel.node.attrs.kind as ChartKind | null) ?? "bar", alt: !!String(sel.node.attrs.alt ?? "").trim() };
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
      // A chart drawn from this table's numbers, kept up to date as the table changes (ADR-0075).
      { id: "chart", label: t("mathsci.chart.group"), icon: BarChart3, items: [{ menu: "t-chart", label: t("mathsci.chart.insertLong"), short: t("mathsci.chart.insert"), icon: BarChart3, big: true, edits: true,
        entries: () => CHART_KINDS.map((k) => ({ label: t(`mathsci.chart.${k}`), icon: KIND_ICONS[k], run: () => insertChart(ed, k) })) }] },
    ] }] };
  }
  if (ctx.kind === "picture") return pictureTab(p, ctx, cmd);
  if (ctx.kind === "chart") return chartTab(p, ctx, cmd);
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
    // Word's Structures: one button per kind, each showing its picture and opening tiles.
    const structures = STRUCTURES.map((sg) => galleryMenu(sg, append));
    return { commands, tabs: [{ id: "equation", label: X.equationTab, tip: "J", contextual: true, groups: [
      { id: "edit", label: X.eqGroup, icon: Radical, items: [{ cmd: "eq-edit", short: X.editEqShort, big: true }, { cmd: "eq-number", short: X.numberShort, row: true }, { cmd: "eq-ref", short: X.refShort, row: true }] },
      // Common equations go in as a new equation (checked in the editor first), as Word's Equation ▾.
      { id: "common", label: t("mathsci.g.common"), icon: Sigma, items: [galleryMenu(COMMON, (tex) => p.act.formula(tex), { columns: 2 })] },
      { id: "structures", label: X.structures, icon: Sigma, items: structures },
      { id: "chemistry", label: t("mathsci.g.chemistry"), icon: CHEM_ICON, items: [galleryMenu(CHEMISTRY, append, { icon: CHEM_ICON, picture: false, columns: 3 })] },
      { id: "units", label: t("mathsci.g.units"), icon: UNITS_ICON, items: [galleryMenu(UNITS, append, { icon: UNITS_ICON, picture: false, columns: 3 })] },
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
    // The figure's words are edited here, not on the page (wave 16): its title (the Caption
    // dialog), its alt text and the source it credits.
    // Size, Crop and Rotate (wave 17): attributes of the picture; the file itself never changes.
    cmd("pic-crop", t("insert.crop.drag"), Crop, () => setCropping(ed, ctx.pos), { keywords: t("insert.kw.crop") }),
    cmd("pic-crop-margins", t("insert.crop.margins"), Crop, () => p.act.crop?.(), { keywords: t("insert.kw.crop") }),
    cmd("pic-rotate-right", t("insert.rotate.right"), RotateCw, () => rotatePicture(ed, ctx.pos, "right"), { keywords: t("insert.kw.rotate") }),
    cmd("pic-rotate-left", t("insert.rotate.left"), RotateCcw, () => rotatePicture(ed, ctx.pos, "left"), { keywords: t("insert.kw.rotate") }),
    cmd("pic-flip-v", t("insert.rotate.flipV"), FlipVertical2, () => flipPicture(ed, ctx.pos, "v"), { keywords: t("insert.kw.rotate") }),
    cmd("pic-flip-h", t("insert.rotate.flipH"), FlipHorizontal2, () => flipPicture(ed, ctx.pos, "h"), { keywords: t("insert.kw.rotate") }),
    cmd("pic-reset", t("insert.reset.long"), RotateCcwSquare, () => resetPicture(ed, ctx.pos), { keywords: t("insert.kw.size"),
      unavailable: ctx.changed ? undefined : t("insert.reset.nothing") }),
    cmd("pic-alt", t("insert.figure.altCmd"), ScanText, () => p.act.altText?.(), { keywords: t("insert.kw.alt"), edits: true }),
    cmd("pic-credit", t("insert.figure.creditCmd"), BadgeCheck, () => p.act.credit?.(), { keywords: t("insert.kw.credit"), edits: true }),
  ];
  const width = (w: number | null) => (w == null ? t("insert.arrange.widthFit") : t("insert.arrange.widthPct", { n: w }));
  return { commands, tabs: [{ id: "picture", label: t("insert.arrange.tab"), tip: "J", contextual: true, groups: [
    { id: "arrange", label: t("insert.arrange.group"), icon: TextWrap, items: [
      { menu: "pic-wrap", label: t("insert.arrange.wrapLong"), short: t("insert.arrange.wrapShort"), icon: wrapIcon[ctx.wrap], big: true, edits: true,
        entries: () => WRAPS.map((w) => ({ label: t(`insert.arrange.wrap.${w}`), icon: wrapIcon[w], checked: ctx.wrap === w, run: () => arrangePicture(ed, ctx.pos, { wrap: w === "inline" ? null : w }) })) },
      { cmd: "pic-align-left", short: t("insert.arrange.align.leftShort"), row: true },
      { cmd: "pic-align-center", short: t("insert.arrange.align.centerShort"), row: true },
      { cmd: "pic-align-right", short: t("insert.arrange.align.rightShort"), row: true },
      { menu: "pic-rotate", label: t("insert.rotate.long"), short: t("insert.rotate.short"), icon: RotateCw, big: true, edits: true,
        entries: () => [
          { label: t("insert.rotate.right"), icon: RotateCw, run: () => rotatePicture(ed, ctx.pos, "right") },
          { label: t("insert.rotate.left"), icon: RotateCcw, run: () => rotatePicture(ed, ctx.pos, "left") },
          { label: t("insert.rotate.flipV"), icon: FlipVertical2, run: () => flipPicture(ed, ctx.pos, "v") },
          { label: t("insert.rotate.flipH"), icon: FlipHorizontal2, run: () => flipPicture(ed, ctx.pos, "h") },
        ] },
    ] },
    { id: "size", label: t("insert.arrange.sizeGroup"), icon: Scaling, items: [
      { menu: "pic-width", label: t("insert.arrange.widthLong"), short: width(ctx.width), icon: Scaling, big: true, edits: true,
        entries: () => WIDTHS.map((w) => ({ label: width(w), checked: ctx.width === w, run: () => arrangePicture(ed, ctx.pos, { width: w }) })) },
      { custom: "pic-width-field", label: t("insert.size.fieldLong"), edits: true, render: () => <PictureWidthField key={ctx.pos} editor={ed} pos={ctx.pos} /> },
      { menu: "pic-crop-menu", label: t("insert.crop.long"), short: t("insert.crop.short"), icon: Crop, big: true, edits: true,
        entries: () => [
          { label: t("insert.crop.drag"), icon: Crop, run: () => setCropping(ed, ctx.pos) },
          { label: t("insert.crop.margins"), icon: Crop, run: () => p.act.crop?.() },
        ] },
      { cmd: "pic-reset", short: t("insert.reset.short"), row: true },
    ] },
    { id: "caption", label: t("insert.arrange.figureGroup"), icon: ImageIcon, items: [
      { cmd: "p-caption", short: ctx.figure ? t("insert.figure.editTitle") : t("insert.caption.short"), big: true },
      { cmd: "pic-alt", short: t("insert.figure.altShort"), row: true },
      { cmd: "pic-credit", short: t("insert.figure.creditShort"), row: true },
    ] },
  ] }] };
}

/** Chart (ADR-0077), as Word's Chart Design tab while a chart is selected: Chart data (the dialog
 *  that chooses columns, kind, titles and alt text), the chart type, and its alt text. */
function chartTab(p: PaperChrome, ctx: Extract<ObjectContext, { kind: "chart" }>,
  cmd: (id: string, label: string, icon: LucideIcon, run: () => void, extra?: Partial<Command>) => Command): { commands: Command[]; tabs: RibbonTab[] } {
  const ed = p.editor;
  const setKind = (k: ChartKind) => {
    if (ed.state.doc.nodeAt(ctx.pos)?.type.name !== "chart") return;
    const tr = ed.state.tr.setNodeAttribute(ctx.pos, "kind", k);
    tr.setSelection(NodeSelection.create(tr.doc, ctx.pos));
    ed.view.dispatch(tr);
  };
  const commands = [
    cmd("chart-data", t("mathsci.chart.data"), Table2, () => chartStorage(ed).editChart(ctx.pos), { keywords: t("mathsci.chart.dataTip") }),
    cmd("chart-alt", t("mathsci.chart.alt"), ScanText, () => chartStorage(ed).editChart(ctx.pos, "alt"), { keywords: t("insert.kw.alt") }),
    ...CHART_KINDS.map((k) => cmd(`chart-kind-${k}`, t(`mathsci.chart.${k}`), KIND_ICONS[k], () => setKind(k), { pressed: ctx.chart === k })),
  ];
  return { commands, tabs: [{ id: "chart", label: t("mathsci.chart.tab"), tip: "J", contextual: true, groups: [
    { id: "data", label: t("mathsci.chart.groupData"), icon: Table2, items: [{ cmd: "chart-data", short: t("mathsci.chart.data"), big: true }] },
    { id: "type", label: t("mathsci.chart.groupType"), icon: KIND_ICONS[ctx.chart], items: [
      { menu: "chart-type", label: t("mathsci.chart.typeLong"), short: t("mathsci.chart.typeShort"), icon: KIND_ICONS[ctx.chart], big: true, edits: true,
        entries: () => CHART_KINDS.map((k) => ({ label: t(`mathsci.chart.${k}`), icon: KIND_ICONS[k], checked: ctx.chart === k, run: () => setKind(k) })) },
    ] },
    { id: "access", label: t("mathsci.chart.groupAccess"), icon: ScanText, items: [
      { cmd: "chart-alt", short: ctx.alt ? t("mathsci.chart.altShort") : t("mathsci.chart.altNeeded"), big: true },
    ] },
  ] }] };
}
