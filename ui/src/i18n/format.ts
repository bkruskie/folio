// A small ICU MessageFormat subset, enough for Folio's interface (ADR-0062):
//
//   Hello {name}                       a value, put in as it is
//   {count, number}                    a number in the interface's language (Intl.NumberFormat)
//   {count, plural, one {# source} other {# sources}}
//                                      plural categories from Intl.PluralRules, `=0` exact
//                                      matches, `#` is the number in the interface's language
//   {kind, select, quote {…} other {…}} one branch by value
//
// Braces cannot appear as literal text, and apostrophes are always literal (unlike full ICU,
// where '{' quotes a brace): Folio's messages need neither, and "Folio's" stays readable.
// Parsed messages are cached; a malformed message is shown as written rather than thrown, and
// `parse` throws so the catalogue tests catch it.

export type Node =
  | { t: "text"; v: string }
  | { t: "arg"; name: string; fmt?: "number" }
  | { t: "pound" }
  | { t: "plural"; name: string; branches: Record<string, Node[]> }
  | { t: "select"; name: string; branches: Record<string, Node[]> };

export type Params = Record<string, string | number | null | undefined>;

export function parse(src: string): Node[] {
  let i = 0;
  const fail = (why: string): never => { throw new Error(`${why} at ${i} in message: ${src}`); };
  const ws = () => { while (i < src.length && /\s/.test(src[i]!)) i++; };
  const word = () => { ws(); const s = i; while (i < src.length && /[^\s,{}]/.test(src[i]!)) i++; if (s === i) fail("expected a name"); return src.slice(s, i); };
  const nodes = (inPlural: boolean, nested: boolean): Node[] => {
    const out: Node[] = [];
    let text = "";
    const flush = () => { if (text) { out.push({ t: "text", v: text }); text = ""; } };
    while (i < src.length) {
      const c = src[i]!;
      if (c === "}") { if (!nested) fail("unexpected }"); break; }
      if (c === "#" && inPlural) { flush(); out.push({ t: "pound" }); i++; continue; }
      if (c !== "{") { text += c; i++; continue; }
      flush();
      i++;
      const name = word();
      ws();
      if (src[i] === "}") { i++; out.push({ t: "arg", name }); continue; }
      if (src[i] !== ",") fail("expected , or }");
      i++;
      const kind = word();
      ws();
      if (kind === "number" && src[i] === "}") { i++; out.push({ t: "arg", name, fmt: "number" }); continue; }
      if (kind !== "plural" && kind !== "select") fail(`unknown format ${kind}`);
      if (src[i] !== ",") fail("expected ,");
      i++;
      const branches: Record<string, Node[]> = {};
      for (;;) {
        ws();
        if (src[i] === "}") { i++; break; }
        const key = word();
        ws();
        if (src[i] !== "{") fail("expected { after branch key");
        i++;
        branches[key] = nodes(kind === "plural" || inPlural, true);
        if (src[i] !== "}") fail("unclosed branch");
        i++;
      }
      if (!branches.other) fail("a plural or select needs an other branch");
      out.push({ t: kind as "plural" | "select", name, branches });
    }
    flush();
    return out;
  };
  const out = nodes(false, false);
  if (i < src.length) fail("unexpected }");
  return out;
}

/** The names of the values a message uses, with how it uses them (for the catalogue tests). */
export function argNames(src: string): string[] {
  const names = new Set<string>();
  const walk = (ns: Node[]) => {
    for (const n of ns) {
      if (n.t === "arg") names.add(n.name);
      else if (n.t === "plural" || n.t === "select") { names.add(n.name); Object.values(n.branches).forEach(walk); }
    }
  };
  walk(parse(src));
  return [...names].sort();
}

export interface FormatContext {
  /** BCP 47 tag for Intl (plural rules and numbers). */
  intl: string;
  /** Applied to the message's own words (never to values): the pseudo-locales use it. */
  literal?: (s: string) => string;
}

const cache = new Map<string, Node[] | null>();
const plurals = new Map<string, Intl.PluralRules>();
const numbers = new Map<string, Intl.NumberFormat>();

function rules(tag: string) {
  let r = plurals.get(tag);
  if (!r) { r = new Intl.PluralRules(tag); plurals.set(tag, r); }
  return r;
}
export function numberFormat(tag: string) {
  let r = numbers.get(tag);
  if (!r) { r = new Intl.NumberFormat(tag); numbers.set(tag, r); }
  return r;
}

export function format(src: string, params: Params | undefined, ctx: FormatContext): string {
  let ast = cache.get(src);
  if (ast === undefined) {
    try { ast = parse(src); } catch { ast = null; }
    cache.set(src, ast);
  }
  if (!ast) return src;
  const lit = ctx.literal ?? ((s: string) => s);
  const render = (ns: Node[], n: number | null): string => {
    let out = "";
    for (const node of ns) {
      switch (node.t) {
        case "text": out += lit(node.v); break;
        case "pound": out += n == null ? "#" : numberFormat(ctx.intl).format(n); break;
        case "arg": {
          const v = params?.[node.name];
          out += v == null ? "" : node.fmt === "number" && typeof v === "number" ? numberFormat(ctx.intl).format(v) : String(v);
          break;
        }
        case "plural": {
          const v = Number(params?.[node.name] ?? 0);
          const b = node.branches[`=${v}`] ?? node.branches[rules(ctx.intl).select(v)] ?? node.branches.other!;
          out += render(b, v);
          break;
        }
        case "select": {
          const v = String(params?.[node.name] ?? "other");
          out += render(node.branches[v] ?? node.branches.other!, n);
          break;
        }
      }
    }
    return out;
  };
  return render(ast, null);
}
