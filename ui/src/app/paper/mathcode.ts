// Equations and code in the paper (ADR-0049), as TipTap nodes on the core's document contract:
// - `math` (inline) and `mathBlock` (display): the LaTeX the student typed, drawn with KaTeX (MIT);
//   display equations are numbered in order unless numbering is off or `\tag{…}` names one;
// - `eqref`: a reference to an equation's label, drawn as its number, "(??)" when no numbered
//   equation carries the label (never a guessed number);
// - `codeBlock`: plain text with a language, a caption ("Listing N") and line numbers, coloured
//   by Prism's tokenizer (MIT) with Folio's own small grammars;
// - `computedOutput`: an output of a recorded run, shown as it was produced and marked computed.
import { captionNumbers, numberText } from "./captionNumbers.ts";
import type { CaptionSetup } from "../../contracts/CaptionSetup";
import { Node, mergeAttributes } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/core";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { ReactNodeViewRenderer } from "@tiptap/react";
import katex from "katex";
import Prism from "prismjs";
import { prismLanguages } from "./prismLanguages.ts";
import { CodeBlockView, ComputedOutputView, MathBlockView } from "./MathCodeViews.tsx";
import { SciTexError, expandSci, usesSci } from "./sciTex.ts";
import { Chart } from "./ChartView.tsx";

export const CODE_LANGUAGES: { id: string; label: string; runnable: boolean }[] = [
  { id: "python", label: "Python", runnable: true },
  { id: "r", label: "R", runnable: true },
  { id: "julia", label: "Julia", runnable: true },
  { id: "javascript", label: "JavaScript", runnable: true },
  { id: "lean", label: "Lean 4", runnable: true },
  { id: "plain", label: "Plain text", runnable: false },
  { id: "bash", label: "Shell", runnable: false },
  { id: "c", label: "C", runnable: false },
  { id: "cpp", label: "C++", runnable: false },
  { id: "java", label: "Java", runnable: false },
  { id: "rust", label: "Rust", runnable: false },
  { id: "sql", label: "SQL", runnable: false },
  { id: "matlab", label: "MATLAB", runnable: false },
  { id: "latex", label: "LaTeX", runnable: false },
  { id: "json", label: "JSON", runnable: false },
  { id: "typescript", label: "TypeScript", runnable: false },
  { id: "haskell", label: "Haskell", runnable: false },
  { id: "go", label: "Go", runnable: false },
  { id: "html", label: "HTML", runnable: false },
  { id: "css", label: "CSS", runnable: false },
];

/** KaTeX to an HTML string; an error is shown, never thrown. Chemistry (`\\ce`) and units
 *  (`\\SI`, `\\num`…) are written out first, exactly as the exporter does (`sciTex.ts`). */
export function renderTex(latex: string, display: boolean): { html: string; error: string | null } {
  try {
    if (usesSci(latex)) latex = expandSci(latex);
  } catch (e) {
    const msg = e instanceof SciTexError ? e.message : String(e);
    return { html: katex.renderToString(latex || "\\;", { displayMode: display, throwOnError: false, strict: "ignore" }), error: msg };
  }
  try {
    return { html: katex.renderToString(latex || "\\;", { displayMode: display, throwOnError: true, strict: "ignore", output: "htmlAndMathml" }), error: null };
  } catch (e) {
    const msg = e instanceof Error ? e.message.replace(/^KaTeX parse error: /, "") : String(e);
    return { html: katex.renderToString(latex || "\\;", { displayMode: display, throwOnError: false, strict: "ignore" }), error: msg };
  }
}

/** `\label{…}` or `\tag{…}` written inside the LaTeX. */
function texCommand(latex: string, cmd: "label" | "tag"): string | null {
  return new RegExp(`\\\\${cmd}\\*?\\{([^}]*)\\}`).exec(latex)?.[1]?.trim() ?? null;
}

export interface Numbering {
  /** Equation number by segment id: "(3)". */
  bySegment: Map<string, string>;
  byLabel: Map<string, string>;
  /** Listing number by segment id ("1-2" when listings are numbered with chapters). */
  listings: Map<string, number | string>;
}

/** Number display equations and captioned listings in document order (as the exports do). */
export function numberDocument(doc: PMNode, captions: CaptionSetup = {}): Numbering {
  const n: Numbering = { bySegment: new Map(), byLabel: new Map(), listings: new Map() };
  // Listings follow the paper's caption numbering (with chapters, wave 17).
  const chaptered = captions.listing ? captionNumbers(doc, captions) : null;
  let eq = 0;
  let listing = 0;
  doc.descendants((node, pos) => {
    const seg = node.attrs.segmentId as string | null;
    if (node.type.name === "mathBlock") {
      const latex = (node.attrs.latex as string) ?? "";
      const tag = texCommand(latex, "tag");
      const numbered = node.attrs.numbered !== false;
      const number = tag ? `(${tag})` : numbered ? `(${(eq += 1)})` : null;
      if (number && seg) {
        n.bySegment.set(seg, number);
        const label = (node.attrs.label as string | null) ?? texCommand(latex, "label");
        if (label) n.byLabel.set(label, number);
      }
      return false;
    }
    if (node.type.name === "codeBlock") {
      if (seg && ((node.attrs.caption as string | null) ?? "").trim()) {
        listing += 1;
        const c = chaptered?.get(pos);
        n.listings.set(seg, c ? numberText(c) : listing);
      }
      return false;
    }
    return true;
  });
  return n;
}

export interface MathCodeStorage {
  numbering: Numbering;
  views: Set<() => void>;
  /** Set by the paper: open the equation editor for a node (position) or a new one. */
  editEquation: (at: { pos: number; display: boolean } | null) => void;
  /** Set by the paper: the open paper and project, and a way to save before running. */
  context: { projectId: string; documentId: string; flush: () => Promise<boolean> } | null;
}

export function mathStorage(editor: { storage: unknown }): MathCodeStorage {
  return (editor.storage as { mathBlock: MathCodeStorage }).mathBlock;
}

const numberingKey = new PluginKey("folioNumbering");

export const MathInline = Node.create({
  name: "math",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addAttributes() {
    return { latex: { default: "", parseHTML: (el) => el.getAttribute("data-latex") ?? "", renderHTML: (a) => ({ "data-latex": a.latex }) } };
  },
  parseHTML() {
    return [{ tag: "span[data-math-inline]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["span", mergeAttributes(HTMLAttributes, { "data-math-inline": "" })];
  },
  renderText({ node }) {
    return `$${node.attrs.latex as string}$`;
  },
  addNodeView() {
    return ({ node, getPos, editor }) => {
      const dom = document.createElement("span");
      dom.className = "fo-math-inline";
      dom.setAttribute("data-math-inline", "");
      dom.setAttribute("role", "button");
      dom.setAttribute("tabindex", "-1");
      const r = renderTex(node.attrs.latex as string, false);
      dom.innerHTML = r.html;
      if (r.error) dom.classList.add("fo-math-error");
      dom.title = r.error ? `Cannot be drawn: ${r.error}` : "Edit equation";
      dom.addEventListener("dblclick", () => {
        const pos = typeof getPos === "function" ? getPos() : null;
        if (typeof pos === "number") mathStorage(editor).editEquation({ pos, display: false });
      });
      return { dom };
    };
  },
});

export const EqRef = Node.create({
  name: "eqref",
  group: "inline",
  inline: true,
  atom: true,
  addAttributes() {
    return { label: { default: "", parseHTML: (el) => el.getAttribute("data-eqref") ?? "", renderHTML: (a) => ({ "data-eqref": a.label }) } };
  },
  parseHTML() {
    return [{ tag: "span[data-eqref]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["span", mergeAttributes(HTMLAttributes, { class: "fo-eqref" })];
  },
  renderText({ node }) {
    return `(${node.attrs.label as string})`;
  },
  addNodeView() {
    return ({ node, editor }) => {
      const dom = document.createElement("span");
      dom.className = "fo-eqref";
      const s = mathStorage(editor);
      const paint = () => {
        const n = s.numbering.byLabel.get(node.attrs.label as string);
        dom.textContent = n ?? "(??)";
        dom.title = n ? `Equation ${node.attrs.label as string}` : `No numbered equation has the label "${node.attrs.label as string}"`;
        dom.classList.toggle("fo-eqref-missing", !n);
      };
      paint();
      s.views.add(paint);
      return { dom, destroy: () => { s.views.delete(paint); } };
    };
  },
});

export const MathBlock = Node.create<object, MathCodeStorage>({
  name: "mathBlock",
  group: "block",
  atom: true,
  selectable: true,
  draggable: true,
  addStorage() {
    return { numbering: { bySegment: new Map(), byLabel: new Map(), listings: new Map() }, views: new Set(), editEquation: () => {}, context: null };
  },
  addAttributes() {
    return {
      latex: { default: "", parseHTML: (el) => el.getAttribute("data-latex") ?? "", renderHTML: (a) => ({ "data-latex": a.latex }) },
      label: { default: null, parseHTML: (el) => el.getAttribute("data-label"), renderHTML: (a) => (a.label ? { "data-label": a.label } : {}) },
      numbered: { default: true, parseHTML: (el) => el.getAttribute("data-numbered") !== "false", renderHTML: (a) => ({ "data-numbered": String(a.numbered) }) },
    };
  },
  parseHTML() {
    return [{ tag: "div[data-math-block]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { "data-math-block": "" })];
  },
  renderText({ node }) {
    return `$$${node.attrs.latex as string}$$`;
  },
  addNodeView() {
    return ReactNodeViewRenderer(MathBlockView);
  },
  // Equation and listing numbers follow the document: recomputed after every change.
  addProseMirrorPlugins() {
    const storage = this.storage;
    const editor = this.editor;
    const captions = () => (editor.storage as unknown as { crossRef?: { captions?: CaptionSetup } }).crossRef?.captions ?? {};
    let counted = "";
    const recount = (doc: PMNode) => {
      counted = JSON.stringify(captions());
      storage.numbering = numberDocument(doc, captions());
      for (const v of storage.views) v();
    };
    return [new Plugin({
      key: numberingKey,
      view: (view) => {
        recount(view.state.doc);
        // A change of caption numbering (a settings change) recounts too.
        return { update: (v, prev) => { if (!v.state.doc.eq(prev.doc) || JSON.stringify(captions()) !== counted) recount(v.state.doc); } };
      },
    })];
  },
});

export const CodeBlock = Node.create({
  name: "codeBlock",
  group: "block",
  content: "text*",
  marks: "",
  code: true,
  defining: true,
  addAttributes() {
    return {
      language: { default: "python", parseHTML: (el) => el.getAttribute("data-language") ?? "plain", renderHTML: (a) => ({ "data-language": a.language }) },
      caption: { default: null, parseHTML: (el) => el.getAttribute("data-caption"), renderHTML: (a) => (a.caption ? { "data-caption": a.caption } : {}) },
      lineNumbers: { default: true, parseHTML: (el) => el.getAttribute("data-line-numbers") !== "false", renderHTML: (a) => ({ "data-line-numbers": String(a.lineNumbers) }) },
    };
  },
  parseHTML() {
    return [{ tag: "pre", preserveWhitespace: "full" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["pre", mergeAttributes(HTMLAttributes), ["code", 0]];
  },
  addKeyboardShortcuts() {
    return {
      // Tab indents inside code instead of leaving the editor.
      Tab: () => (this.editor.isActive("codeBlock") ? this.editor.commands.insertContent("    ") : false),
      // Three Enters at the end leave the block, as in a word processor's code style.
      "Mod-Enter": () => (this.editor.isActive("codeBlock") ? this.editor.commands.exitCode() : false),
    };
  },
  addNodeView() {
    return ReactNodeViewRenderer(CodeBlockView);
  },
  addProseMirrorPlugins() {
    return [highlightPlugin()];
  },
});

export const ComputedOutput = Node.create({
  name: "computedOutput",
  group: "block",
  atom: true,
  selectable: true,
  draggable: true,
  addAttributes() {
    return {
      runId: { default: null, parseHTML: (el) => el.getAttribute("data-run"), renderHTML: (a) => ({ "data-run": a.runId }) },
      output: { default: 0, parseHTML: (el) => Number(el.getAttribute("data-output") ?? 0), renderHTML: (a) => ({ "data-output": String(a.output) }) },
    };
  },
  parseHTML() {
    return [{ tag: "div[data-run]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { class: "fo-computed" })];
  },
  addNodeView() {
    return ReactNodeViewRenderer(ComputedOutputView);
  },
});

/** Insert a block (a display equation) at the caret and leave the caret in the text after it,
 *  as a word processor does. The text after the caret moves below the block; at the end of a
 *  paragraph an empty one follows it to type in. (TipTap's insertContent left the new block
 *  selected, so the next key typed replaced the equation.) */
export function insertBlockAtCaret(editor: Editor, type: string, attrs: Record<string, unknown>): boolean {
  const { state } = editor;
  const nodeType = state.schema.nodes[type];
  const para = state.schema.nodes.paragraph;
  if (!nodeType || !para) return false;
  const block = nodeType.create(attrs);
  try {
    const tr = state.tr.deleteSelection();
    const $p = tr.selection.$from;
    let caret: number;
    if (!$p.parent.isTextblock) {
      const at = tr.selection.from;
      tr.insert(at, [block, para.create()]);
      caret = at + block.nodeSize + 1;
    } else if ($p.parentOffset === 0) {
      // At the start (or in an empty paragraph): the block goes before it, the caret stays in it.
      const at = $p.before();
      tr.insert(at, block);
      caret = at + block.nodeSize + 1;
    } else if ($p.parentOffset === $p.parent.content.size) {
      const at = $p.after();
      tr.insert(at, [block, para.create()]);
      caret = at + block.nodeSize + 1;
    } else {
      // In the middle: split (the first half keeps its passage id), the block goes between.
      const at = $p.pos;
      tr.split(at);
      tr.insert(at + 1, block);
      caret = at + 1 + block.nodeSize + 1;
    }
    editor.view.dispatch(tr.setSelection(TextSelection.create(tr.doc, caret)).scrollIntoView());
    editor.commands.focus();
    return true;
  } catch {
    // Not allowed here (the schema refused): insert it as before.
    return editor.chain().focus().insertContent({ type, attrs }).run();
  }
}

/** The editor extensions for equations, code and computed outputs. */
export function mathCodeExtensions() {
  return [MathInline, MathBlock, EqRef, CodeBlock, ComputedOutput, Chart];
}

// ---- Syntax highlighting -----------------------------------------------------------------------

type Grammar = Prism.Grammar;
const kw = (words: string) => new RegExp(`\\b(?:${words.trim().split(/\s+/).join("|")})\\b`);
const common = {
  number: /\b0x[\da-f]+\b|(?:\b\d+(?:\.\d*)?|\B\.\d+)(?:e[+-]?\d+)?/i,
  operator: /[-+*/%=<>!&|^~]+|\.\.\./,
  punctuation: /[{}[\];(),.:]/,
};

export const GRAMMARS: Record<string, Grammar> = {
  python: {
    comment: { pattern: /#.*/, greedy: true },
    string: { pattern: /(?:[rubf]{0,2})(?:"""[\s\S]*?"""|'''[\s\S]*?'''|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')/i, greedy: true },
    keyword: kw("and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield None True False match case"),
    builtin: kw("print len range sum min max abs int float str list dict set tuple open enumerate zip map filter sorted"),
    function: /\b[a-z_]\w*(?=\s*\()/i,
    ...common,
  },
  r: {
    comment: { pattern: /#.*/, greedy: true },
    string: { pattern: /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/, greedy: true },
    keyword: kw("if else repeat while function for in next break TRUE FALSE NULL Inf NaN NA library require return"),
    function: /\b[a-z.][\w.]*(?=\s*\()/i,
    operator: /<-|->|%[^%\s]*%|[-+*/^<>=!&|~$@]+/,
    number: common.number,
    punctuation: common.punctuation,
  },
  julia: {
    comment: { pattern: /#=[\s\S]*?=#|#.*/, greedy: true },
    string: { pattern: /"""[\s\S]*?"""|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'/, greedy: true },
    keyword: kw("function end if elseif else for while in return using import module struct mutable begin let local global const do try catch finally true false nothing"),
    function: /\b[a-z_]\w*!?(?=\s*\()/i,
    ...common,
  },
  lean: {
    comment: { pattern: /\/-[\s\S]*?-\/|--.*/, greedy: true },
    string: { pattern: /"(?:\\.|[^"\\])*"/, greedy: true },
    keyword: kw("theorem lemma def example axiom instance structure class inductive where fun by have show from at with match calc let in if then else open namespace section end variable import universe sorry rfl simp intro intros apply exact rw induction cases omega decide norm_num ring linarith"),
    builtin: /\b(?:Nat|Int|Real|Prop|Type|Bool|List|True|False)\b|[ℕℤℝℚ]/,
    operator: /[→←↔∀∃λ∧∨¬≤≥≠⊢∘×]|:=|[-+*/=<>|&^]+/,
    number: /\b\d+\b/,
    punctuation: /[{}[\]();,.:⟨⟩]/,
  },
  // Prism's own grammars for the rest (prismLanguages.ts); a missing one falls back to none.
  javascript: prismLanguages.javascript ?? {},
  typescript: prismLanguages.typescript ?? {},
  json: prismLanguages.json ?? {},
  bash: prismLanguages.bash ?? {},
  sql: prismLanguages.sql ?? {},
  c: prismLanguages.c ?? {},
  cpp: prismLanguages.cpp ?? {},
  java: prismLanguages.java ?? {},
  rust: prismLanguages.rust ?? {},
  go: prismLanguages.go ?? {},
  matlab: prismLanguages.matlab ?? {},
  haskell: prismLanguages.haskell ?? {},
  latex: prismLanguages.latex ?? {},
  html: prismLanguages.markup ?? {},
  css: prismLanguages.css ?? {},
};

/** Prism tokens as flat ranges [from, to, className] over the text. */
export function tokenRanges(text: string, language: string): [number, number, string][] {
  const g = GRAMMARS[language];
  if (!g || !text) return [];
  const out: [number, number, string][] = [];
  const walk = (tokens: (string | Prism.Token)[], at: number, outer: string | null): number => {
    for (const t of tokens) {
      if (typeof t === "string") { at += t.length; continue; }
      const cls = outer ?? t.type;
      const content = Array.isArray(t.content) ? t.content : [t.content];
      const len = content.reduce<number>((n, c) => n + (typeof c === "string" ? c.length : (c.length ?? String(c.content).length)), 0);
      if (Array.isArray(t.content) && !outer) walk(t.content as (string | Prism.Token)[], at, cls);
      out.push([at, at + len, cls]);
      at += len;
    }
    return at;
  };
  walk(Prism.tokenize(text, g), 0, null);
  return out;
}

function highlightPlugin() {
  const decorate = (doc: PMNode) => {
    const decos: Decoration[] = [];
    doc.descendants((node, pos) => {
      if (node.type.name !== "codeBlock") return true;
      for (const [a, b, cls] of tokenRanges(node.textContent, node.attrs.language as string)) {
        if (b > a) decos.push(Decoration.inline(pos + 1 + a, pos + 1 + b, { class: `fo-tok fo-tok-${cls}` }));
      }
      return false;
    });
    return DecorationSet.create(doc, decos);
  };
  return new Plugin({
    key: new PluginKey("folioHighlight"),
    state: {
      init: (_c, s) => decorate(s.doc),
      apply: (tr, old) => (tr.docChanged ? decorate(tr.doc) : old),
    },
    props: { decorations(state) { return this.getState(state); } },
  });
}

// ---- Symbols for the equation editor ----------------------------------------------------------

export const SYMBOLS: { group: string; items: [string, string][] }[] = [
  { group: "Structures", items: [["\\frac{a}{b}", "a/b"], ["x^{2}", "xⁿ"], ["x_{i}", "xᵢ"], ["\\sqrt{x}", "√"], ["\\sqrt[n]{x}", "ⁿ√"], ["\\left( x \\right)", "( )"], ["\\binom{n}{k}", "(n k)"], ["\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}", "matrix"], ["\\begin{cases} a & x > 0 \\\\ b & \\text{otherwise} \\end{cases}", "cases"], ["\\begin{aligned} a &= b \\\\ &= c \\end{aligned}", "aligned"]] },
  { group: "Operators", items: [["\\sum_{i=1}^{n}", "∑"], ["\\prod_{i=1}^{n}", "∏"], ["\\int_{a}^{b}", "∫"], ["\\oint", "∮"], ["\\lim_{x \\to 0}", "lim"], ["\\partial", "∂"], ["\\nabla", "∇"], ["\\cdot", "·"], ["\\times", "×"], ["\\pm", "±"]] },
  { group: "Relations", items: [["\\leq", "≤"], ["\\geq", "≥"], ["\\neq", "≠"], ["\\approx", "≈"], ["\\equiv", "≡"], ["\\propto", "∝"], ["\\in", "∈"], ["\\subseteq", "⊆"], ["\\to", "→"], ["\\Rightarrow", "⇒"], ["\\iff", "⟺"]] },
  { group: "Greek", items: [["\\alpha", "α"], ["\\beta", "β"], ["\\gamma", "γ"], ["\\delta", "δ"], ["\\epsilon", "ϵ"], ["\\theta", "θ"], ["\\lambda", "λ"], ["\\mu", "μ"], ["\\pi", "π"], ["\\sigma", "σ"], ["\\phi", "ϕ"], ["\\omega", "ω"], ["\\Delta", "Δ"], ["\\Sigma", "Σ"], ["\\Omega", "Ω"]] },
  { group: "Sets and logic", items: [["\\mathbb{R}", "ℝ"], ["\\mathbb{N}", "ℕ"], ["\\mathbb{Z}", "ℤ"], ["\\forall", "∀"], ["\\exists", "∃"], ["\\neg", "¬"], ["\\land", "∧"], ["\\lor", "∨"], ["\\cup", "∪"], ["\\cap", "∩"], ["\\emptyset", "∅"], ["\\infty", "∞"]] },
  { group: "Accents and text", items: [["\\hat{x}", "x̂"], ["\\bar{x}", "x̄"], ["\\vec{v}", "v⃗"], ["\\dot{x}", "ẋ"], ["\\overline{AB}", "AB̅"], ["\\mathbf{v}", "𝐯"], ["\\text{ if }", "text"], ["\\quad", "space"]] },
];
