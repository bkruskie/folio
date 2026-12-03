// Finds interface text written straight into components instead of the catalogue (ADR-0063).
// Used by hardcoded.test.ts; run on its own to list what is left in a file:
//   node --experimental-strip-types src/i18n/hardcoded.ts src/app/App.tsx
import ts from "typescript";

/** Attributes whose string value a person reads or hears. */
export const TEXT_ATTRIBUTES = new Set([
  "aria-label", "aria-description", "aria-roledescription", "aria-valuetext", "aria-placeholder",
  "title", "placeholder", "alt", "label", "help", "hint", "description", "heading",
]);

/**
 * Text that is the same in every language: Folio's name, file formats, citation styles, keys,
 * symbols, units, and examples that are data rather than interface.
 */
export const SAME_IN_EVERY_LANGUAGE = new Set([
  "Folio", "APA", "APA 7", "MLA", "MLA 9", "Chicago", "IEEE", "DOI", "ISBN", "URL", "PDF", "DOCX", "HTML", "Markdown", "LaTeX", "TeX",
  "OCR", "Ctrl", "Shift", "Alt", "Esc", "Enter", "Tab", "F6", "Wikipedia", "Wiktionary", "Lean", "Python", "R", "Julia", "Ed25519",
  "Lucide", "Glass Screen", "Folio Capture", "ZIM", "UTF-8", "px", "pt", "cm", "in", "mm", "×", "·", "—", "…", "OK",
  // A sample of underlined text in the writing check's legend, and an example of a label's syntax.
  "ab", "eq:energy",
]);

export interface Finding { line: number; text: string; where: "text" | "attribute" | "expression" }

const hasWords = (s: string) => /[A-Za-z]{2}/.test(s);
const allowed = (s: string) => {
  const v = s.replace(/\s+/g, " ").trim();
  return !hasWords(v) || SAME_IN_EVERY_LANGUAGE.has(v) || /^[\s\d.,:;·•—–()[\]/+\-×%…]*$/.test(v);
};

/** Interface text written into a component's JSX: text nodes, text attributes and string literals shown as children. */
export function findHardcoded(fileName: string, source: string): Finding[] {
  const sf = ts.createSourceFile(fileName, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const out: Finding[] = [];
  const line = (n: ts.Node) => sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1;
  const shownLiteral = (n: ts.Node): boolean => {
    // A string literal whose value ends up as a JSX child: {"…"}, {a ? "…" : "…"}, {x ?? "…"}.
    for (let p = n.parent; p; p = p.parent) {
      if (ts.isJsxExpression(p)) return ts.isJsxElement(p.parent) || ts.isJsxFragment(p.parent);
      if (ts.isConditionalExpression(p)) { if (p.condition === n) return false; n = p; continue; }
      if (ts.isParenthesizedExpression(p)) { n = p; continue; }
      if (ts.isBinaryExpression(p) && (p.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken || p.operatorToken.kind === ts.SyntaxKind.BarBarToken || p.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken)) { n = p; continue; }
      return false;
    }
    return false;
  };
  const visit = (n: ts.Node) => {
    if (ts.isJsxText(n)) {
      if (!allowed(n.text)) out.push({ line: line(n), text: n.text.replace(/\s+/g, " ").trim(), where: "text" });
    } else if (ts.isJsxAttribute(n) && TEXT_ATTRIBUTES.has(n.name.getText(sf)) && n.initializer) {
      const init = n.initializer;
      const lit = ts.isStringLiteral(init) ? init : ts.isJsxExpression(init) && init.expression && (ts.isStringLiteral(init.expression) || ts.isNoSubstitutionTemplateLiteral(init.expression)) ? init.expression : null;
      if (lit && !allowed(lit.text)) out.push({ line: line(n), text: lit.text, where: "attribute" });
    } else if ((ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) && !ts.isJsxAttribute(n.parent) && shownLiteral(n) && !allowed(n.text)) {
      out.push({ line: line(n), text: n.text, where: "expression" });
    }
    ts.forEachChild(n, visit);
  };
  visit(sf);
  return out;
}

const argv = typeof process !== "undefined" ? process.argv : [];
if (argv[1]?.endsWith("hardcoded.ts")) {
  const fs = await import("node:fs");
  for (const f of argv.slice(2)) for (const x of findHardcoded(f, fs.readFileSync(f, "utf8"))) console.log(`${f}:${x.line} [${x.where}] ${x.text}`);
}
