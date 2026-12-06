// Chemistry (mhchem's \ce{…}, \pu{…}) and numbers with SI units (siunitx's \SI, \qty, \num, \si,
// \unit, \ang) turned into the plain LaTeX KaTeX and Folio's exporter both read. This is the
// editor's half of `crates/math/src/{chem,units}.rs` (`math::expand`): the two are held to one
// list of examples, `crates/math/tests/fixtures/sci-expand.json`, so the preview shows what the
// exports print.

export class SciTexError extends Error {}

// ---- Chemistry -----------------------------------------------------------------------------------

const ARROWS: [string, string][] = [
  ["<-->", "\\longleftrightarrow"],
  ["<=>>", "\\rightleftharpoons"],
  ["<<=>", "\\rightleftharpoons"],
  ["<=>", "\\rightleftharpoons"],
  ["<->", "\\longleftrightarrow"],
  ["->", "\\longrightarrow"],
  ["<-", "\\longleftarrow"],
];

function arrowAt(s: string[], i: number): [string, string] | null {
  for (const [pat, tex] of ARROWS) {
    const p = [...pat];
    if (s.length >= i + p.length && p.every((c, k) => s[i + k] === c)) return [pat, tex];
  }
  return null;
}

function closeOf(s: string[], i: number, open: string, close: string): number {
  let depth = 0;
  let j = i;
  while (j < s.length) {
    if (s[j] === "\\") { j += 2; continue; }
    if (s[j] === open) depth += 1;
    else if (s[j] === close) {
      depth = Math.max(0, depth - 1);
      if (depth === 0) return j + 1;
    }
    j += 1;
  }
  return s.length;
}

const inner = (s: string[], i: number, end: number) => s.slice(i + 1, Math.max(end - 1, i + 1)).join("");
const isUpper = (c: string | undefined) => !!c && c >= "A" && c <= "Z";
const isLower = (c: string | undefined) => !!c && c >= "a" && c <= "z";
const isDigit = (c: string | undefined) => !!c && c >= "0" && c <= "9";
const isAlpha = (c: string | undefined) => isUpper(c) || isLower(c);
const isSpace = (c: string | undefined) => !!c && /\s/.test(c);

/** `\ce{…}`'s content as plain LaTeX. */
export function ce(src: string): string {
  const s = [...src];
  const parts: string[] = [];
  let i = 0;
  while (i < s.length) {
    if (isSpace(s[i])) { i += 1; continue; }
    const a = arrowAt(s, i);
    if (a) {
      i += [...a[0]].length;
      const conds: string[] = [];
      while (i < s.length && s[i] === "[" && conds.length < 2) {
        const end = closeOf(s, i, "[", "]");
        conds.push(condition(inner(s, i, end)));
        i = end;
      }
      parts.push(arrow(a[1], conds));
      continue;
    }
    const start = i;
    let depth = 0;
    let math = false;
    while (i < s.length) {
      const c = s[i]!;
      if (c === "\\") { i += 2; continue; }
      if (c === "$") math = !math;
      else if (!math && c === "{") depth += 1;
      else if (!math && c === "}") depth -= 1;
      else if (!math && depth <= 0 && (isSpace(c) || (i > start && arrowAt(s, i)))) break;
      i += 1;
    }
    parts.push(token(s.slice(start, Math.min(i, s.length)).join("")));
  }
  return parts.join(" ");
}

function arrow(tex: string, conds: string[]): string {
  const above = conds[0] || null;
  const below = conds[1] || null;
  if (above && below) return `\\underset{${below}}{\\overset{${above}}{${tex}}}`;
  if (above) return `\\overset{${above}}{${tex}}`;
  if (below) return `\\underset{${below}}{${tex}}`;
  return tex;
}

function condition(c: string): string {
  const t = c.trim();
  if (!t) return "";
  if ([...t].every((ch) => ch === " " || (ch.toLowerCase() === ch && ch.toUpperCase() !== ch))) return `\\text{${t}}`;
  return ce(t);
}

function isNumber(t: string): boolean {
  let digits = 0;
  for (const c of t) {
    if (isDigit(c)) digits += 1;
    else if (c !== "." && c !== "/") return false;
  }
  return digits > 0;
}

function token(t: string): string {
  if (t === "+") return "+";
  if (t === "^") return "\\uparrow";
  if (t === "v") return "\\downarrow";
  if (isNumber(t)) return `${chemNumber(t)}\\,`;
  if ([...t].length <= 2 && [...t].every(isLower) && t !== "e") return `${t}\\,`;
  return species(t);
}

function chemNumber(t: string): string {
  const k = t.indexOf("/");
  if (k > 0 && k < t.length - 1) return `\\tfrac{${t.slice(0, k)}}{${t.slice(k + 1)}}`;
  return t;
}

type Last = "start" | "atom" | "dot" | "other";

function species(t: string): string {
  const s = [...t];
  let out = "";
  let i = 0;
  let last: Last = "start";
  if (s[0] === "^") {
    const [sup, j] = scriptArg(s, 1, false);
    out += `{}^{${sup}}`;
    i = j;
    if (s[i] === "_") {
      const [sub, j2] = scriptArg(s, i + 1, false);
      out += `_{${sub}}`;
      i = j2;
    }
  }
  while (i < s.length) {
    const c = s[i]!;
    if (isUpper(c)) {
      let j = i + 1;
      while (j < s.length && isLower(s[j])) j += 1;
      out += `\\mathrm{${s.slice(i, j).join("")}}`;
      last = "atom";
      i = j;
    } else if (isDigit(c)) {
      let j = i;
      while (j < s.length && (isDigit(s[j]) || (last !== "atom" && (s[j] === "." || s[j] === "/")))) j += 1;
      const d = s.slice(i, j).join("");
      if (last === "atom") {
        out += `_{${d}}`;
      } else {
        out += chemNumber(d);
        if (last === "start" && j < s.length) out += "\\,";
      }
      last = "other";
      i = j;
    } else if (c === "(" || c === "[") {
      const close = c === "(" ? ")" : "]";
      const end = closeOf(s, i, c, close);
      const inn = inner(s, i, end);
      if (c === "(" && isState(inn)) {
        out += `\\mathrm{(${inn})}`;
        last = "other";
      } else {
        out += `${c}${species(inn)}${close}`;
        last = "atom";
      }
      i = end;
    } else if (c === "^") {
      const [sup, j] = scriptArg(s, i + 1, true);
      out += `^{${sup}}`;
      last = "other";
      i = j;
    } else if (c === "_") {
      const [sub, j] = scriptArg(s, i + 1, false);
      out += `_{${sub}}`;
      last = "other";
      i = j;
    } else if ((c === "+" || c === "-") && s.slice(i).every((x) => x === "+" || x === "-")) {
      out += `^{${s.slice(i).join("")}}`;
      break;
    } else if (c === "-") {
      out += "{-}"; last = "other"; i += 1;
    } else if (c === "=") {
      out += "{=}"; last = "other"; i += 1;
    } else if (c === "#") {
      out += "{\\equiv}"; last = "other"; i += 1;
    } else if (c === "*" || (c === "." && last !== "start")) {
      out += "\\cdot "; last = "dot"; i += 1;
    } else if (c === "{") {
      const end = closeOf(s, i, "{", "}");
      out += `\\text{${inner(s, i, end)}}`;
      last = "other";
      i = end;
    } else if (c === "$") {
      let j = i + 1;
      while (j < s.length && s[j] !== "$") j += 1;
      out += `{${s.slice(i + 1, Math.min(j, s.length)).join("")}}`;
      last = "other";
      i = Math.min(j + 1, s.length);
    } else if (c === "\\") {
      let j = i + 1;
      while (j < s.length && isAlpha(s[j])) j += 1;
      if (j === i + 1 && j < s.length) j += 1;
      if (s[j] === "{") j = closeOf(s, j, "{", "}");
      out += `${s.slice(i, j).join("")} `;
      last = "atom";
      i = j;
    } else if (c === "e" && last === "start" && (s[i + 1] === undefined || s[i + 1] === "-" || s[i + 1] === "^")) {
      out += "\\mathrm{e}"; last = "other"; i += 1;
    } else if (isLower(c)) {
      out += c; last = "other"; i += 1;
    } else {
      out += c === "%" || c === "&" ? `\\${c}` : c;
      last = "other";
      i += 1;
    }
  }
  return out;
}

function isState(x: string): boolean {
  const n = [...x].length;
  return n >= 1 && n <= 3 && [...x].every(isLower);
}

function scriptArg(s: string[], i: number, charge: boolean): [string, number] {
  if (s[i] === "{") {
    const end = closeOf(s, i, "{", "}");
    return [inner(s, i, end), end];
  }
  if (s[i] === undefined) return ["", i];
  let j = i;
  while (j < s.length && isDigit(s[j])) j += 1;
  if (charge) {
    while (j < s.length && (s[j] === "+" || s[j] === "-")) j += 1;
    if (j < s.length && j === i && s[j] === ".") return ["\\bullet", j + 1];
  }
  if (j === i) j = i + 1;
  return [s.slice(i, j).join(""), j];
}

// ---- Units ---------------------------------------------------------------------------------------

/** Exponents of m, kg, s, A, K, mol, cd. */
export type Dim = number[];
const NONE: Dim = [0, 0, 0, 0, 0, 0, 0];
const D = (...x: number[]): Dim => x;

const UNITS: [string, string, Dim][] = [
  ["m", "\\mathrm{m}", D(1, 0, 0, 0, 0, 0, 0)], ["g", "\\mathrm{g}", D(0, 1, 0, 0, 0, 0, 0)], ["s", "\\mathrm{s}", D(0, 0, 1, 0, 0, 0, 0)],
  ["A", "\\mathrm{A}", D(0, 0, 0, 1, 0, 0, 0)], ["K", "\\mathrm{K}", D(0, 0, 0, 0, 1, 0, 0)], ["mol", "\\mathrm{mol}", D(0, 0, 0, 0, 0, 1, 0)],
  ["cd", "\\mathrm{cd}", D(0, 0, 0, 0, 0, 0, 1)], ["Hz", "\\mathrm{Hz}", D(0, 0, -1, 0, 0, 0, 0)], ["N", "\\mathrm{N}", D(1, 1, -2, 0, 0, 0, 0)],
  ["Pa", "\\mathrm{Pa}", D(-1, 1, -2, 0, 0, 0, 0)], ["J", "\\mathrm{J}", D(2, 1, -2, 0, 0, 0, 0)], ["W", "\\mathrm{W}", D(2, 1, -3, 0, 0, 0, 0)],
  ["C", "\\mathrm{C}", D(0, 0, 1, 1, 0, 0, 0)], ["V", "\\mathrm{V}", D(2, 1, -3, -1, 0, 0, 0)], ["F", "\\mathrm{F}", D(-2, -1, 4, 2, 0, 0, 0)],
  ["Ω", "\\Omega", D(2, 1, -3, -2, 0, 0, 0)], ["S", "\\mathrm{S}", D(-2, -1, 3, 2, 0, 0, 0)], ["Wb", "\\mathrm{Wb}", D(2, 1, -2, -1, 0, 0, 0)],
  ["T", "\\mathrm{T}", D(0, 1, -2, -1, 0, 0, 0)], ["H", "\\mathrm{H}", D(2, 1, -2, -2, 0, 0, 0)], ["lm", "\\mathrm{lm}", D(0, 0, 0, 0, 0, 0, 1)],
  ["lx", "\\mathrm{lx}", D(-2, 0, 0, 0, 0, 0, 1)], ["Bq", "\\mathrm{Bq}", D(0, 0, -1, 0, 0, 0, 0)], ["Gy", "\\mathrm{Gy}", D(2, 0, -2, 0, 0, 0, 0)],
  ["Sv", "\\mathrm{Sv}", D(2, 0, -2, 0, 0, 0, 0)], ["kat", "\\mathrm{kat}", D(0, 0, -1, 0, 0, 1, 0)], ["L", "\\mathrm{L}", D(3, 0, 0, 0, 0, 0, 0)],
  ["l", "\\mathrm{l}", D(3, 0, 0, 0, 0, 0, 0)], ["min", "\\mathrm{min}", D(0, 0, 1, 0, 0, 0, 0)], ["h", "\\mathrm{h}", D(0, 0, 1, 0, 0, 0, 0)],
  ["d", "\\mathrm{d}", D(0, 0, 1, 0, 0, 0, 0)], ["eV", "\\mathrm{eV}", D(2, 1, -2, 0, 0, 0, 0)], ["Da", "\\mathrm{Da}", D(0, 1, 0, 0, 0, 0, 0)],
  ["u", "\\mathrm{u}", D(0, 1, 0, 0, 0, 0, 0)], ["t", "\\mathrm{t}", D(0, 1, 0, 0, 0, 0, 0)], ["bar", "\\mathrm{bar}", D(-1, 1, -2, 0, 0, 0, 0)],
  ["atm", "\\mathrm{atm}", D(-1, 1, -2, 0, 0, 0, 0)], ["mmHg", "\\mathrm{mmHg}", D(-1, 1, -2, 0, 0, 0, 0)], ["M", "\\mathrm{M}", D(-3, 0, 0, 0, 0, 1, 0)],
  ["cal", "\\mathrm{cal}", D(2, 1, -2, 0, 0, 0, 0)], ["rad", "\\mathrm{rad}", NONE], ["sr", "\\mathrm{sr}", NONE], ["%", "\\%", NONE],
  ["°C", "{}^{\\circ}\\mathrm{C}", D(0, 0, 0, 0, 1, 0, 0)], ["°", "^{\\circ}", NONE], ["′", "^{\\prime}", NONE], ["″", "^{\\prime\\prime}", NONE],
];

const PREFIXES: [string, string][] = [
  ["Q", "Q"], ["R", "R"], ["Y", "Y"], ["Z", "Z"], ["E", "E"], ["P", "P"], ["T", "T"], ["G", "G"], ["M", "M"], ["k", "k"], ["h", "h"],
  ["da", "da"], ["d", "d"], ["c", "c"], ["m", "m"], ["µ", "\\mu"], ["μ", "\\mu"], ["u", "\\mu"], ["n", "n"], ["p", "p"], ["f", "f"],
  ["a", "a"], ["z", "z"], ["y", "y"],
];

const UNIT_MACROS: Record<string, string> = {
  metre: "m", meter: "m", gram: "g", kilogram: "kg", second: "s", ampere: "A", kelvin: "K", mole: "mol", candela: "cd", hertz: "Hz",
  newton: "N", pascal: "Pa", joule: "J", watt: "W", coulomb: "C", volt: "V", farad: "F", ohm: "Ω", siemens: "S", weber: "Wb", tesla: "T",
  henry: "H", lumen: "lm", lux: "lx", becquerel: "Bq", gray: "Gy", sievert: "Sv", katal: "kat", litre: "L", liter: "L", minute: "min",
  hour: "h", day: "d", electronvolt: "eV", dalton: "Da", atomicmassunit: "u", tonne: "t", bar: "bar", atmosphere: "atm", mmHg: "mmHg",
  molar: "M", calorie: "cal", radian: "rad", steradian: "sr", percent: "%", celsius: "°C", degreeCelsius: "°C", degree: "°",
  arcminute: "′", arcsecond: "″",
};

const PREFIX_MACROS: Record<string, string> = {
  quetta: "Q", ronna: "R", yotta: "Y", zetta: "Z", exa: "E", peta: "P", tera: "T", giga: "G", mega: "M", kilo: "k", hecto: "h",
  deca: "da", deka: "da", deci: "d", centi: "c", milli: "m", micro: "µ", nano: "n", pico: "p", femto: "f", atto: "a", zepto: "z", yocto: "y",
};

export function unitSymbol(sym: string): [string, Dim] | null {
  const exact = UNITS.find(([s]) => s === sym);
  if (exact) return [exact[1], exact[2]];
  for (const [p, ptex] of PREFIXES) {
    if (!sym.startsWith(p)) continue;
    const rest = sym.slice(p.length);
    if (!rest) continue;
    const u = UNITS.find(([s]) => s === rest);
    if (!u || !u[1].startsWith("\\mathrm{")) continue;
    const inn = u[1].slice("\\mathrm{".length, -1);
    return [ptex.startsWith("\\") ? `${ptex}\\mathrm{${inn}}` : `\\mathrm{${ptex}${inn}}`, u[2]];
  }
  return null;
}

const addDim = (a: Dim, b: Dim): Dim => a.map((x, k) => x + b[k]!);
const scaleDim = (a: Dim, k: number): Dim => a.map((x) => x * k);
const powerTex = (p: number) => (p === 1 ? "" : `^{${p}}`);

function braceArg(s: string[], i: number): [string, number] {
  while (i < s.length && s[i] === " ") i += 1;
  if (s[i] !== "{") return ["", i];
  let depth = 0;
  const start = i + 1;
  while (i < s.length) {
    if (s[i] === "{") depth += 1;
    else if (s[i] === "}") {
      depth -= 1;
      if (depth === 0) return [s.slice(start, i).join(""), i + 1];
    }
    i += 1;
  }
  return [s.slice(start).join(""), s.length];
}

function script(s: string[], i: number): [string, number] {
  if (s[i] === "{") return braceArg(s, i);
  let j = i;
  if (s[j] === "-" || s[j] === "+") j += 1;
  while (j < s.length && isDigit(s[j])) j += 1;
  return [s.slice(i, j).join(""), j];
}

const whole = (x: string, what: string): number => {
  const t = x.trim();
  if (!/^[+-]?\d+$/.test(t)) throw new SciTexError(what);
  return Number(t);
};

export interface Unit { tex: string; dim: Dim | null }

/** A unit written literally (`m/s^2`) or with siunitx macros (`\kilo\metre\per\hour`). */
export function unit(src: string): Unit {
  const s = [...src];
  const out: string[] = [];
  let dim: Dim | null = NONE;
  let prefix = "";
  let prePower = 1;
  let per = false;
  let slashNext = false;
  let last: { idx: number; tex: string; p: number; udim: Dim | null } | null = null;
  const groups: { neg: boolean; before: Dim | null }[] = [];
  const pushUnit = (tex: string, udim: Dim | null, power: number, neg: boolean) => {
    const p = neg ? -power : power;
    out.push(`${tex}${powerTex(p)}`);
    dim = dim && udim ? addDim(dim, scaleDim(udim, p)) : null;
    last = { idx: out.length - 1, tex, p, udim };
  };
  let i = 0;
  while (i < s.length) {
    const c = s[i]!;
    if (c === "\\") {
      let j = i + 1;
      while (j < s.length && isAlpha(s[j])) j += 1;
      if (j === i + 1) {
        if (s[j] === "%") { const u = unitSymbol("%")!; pushUnit(u[0], u[1], 1, false); }
        i = Math.min(j + 1, s.length);
        continue;
      }
      const name = s.slice(i + 1, j).join("");
      i = j;
      if (name === "per") per = true;
      else if (name === "square") prePower = 2;
      else if (name === "cubic") prePower = 3;
      else if (name === "squared" || name === "cubed" || name === "tothe") {
        let k: number;
        if (name === "squared") k = 2;
        else if (name === "cubed") k = 3;
        else { const [arg, nj] = braceArg(s, i); i = nj; k = whole(arg, `\\tothe{${arg}} needs a whole number.`); }
        const l = last as { idx: number; tex: string; p: number; udim: Dim | null } | null;
        if (!l) throw new SciTexError(`\\${name} must follow a unit.`);
        const np = l.p * k;
        out[l.idx] = `${l.tex}${powerTex(np)}`;
        dim = dim && l.udim ? addDim(dim, scaleDim(l.udim, np - l.p)) : null;
        last = { ...l, p: np };
      } else if (name === "raiseto") {
        const [arg, nj] = braceArg(s, i);
        i = nj;
        prePower = whole(arg, `\\raiseto{${arg}} needs a whole number.`);
      } else if (name === "cdot" || name === "times") {
        // a product
      } else if (name in PREFIX_MACROS) {
        prefix += PREFIX_MACROS[name];
      } else if (name in UNIT_MACROS) {
        const full = `${prefix}${UNIT_MACROS[name]}`;
        const u = unitSymbol(full);
        pushUnit(u ? u[0] : `\\mathrm{${full}}`, u ? u[1] : null, prePower, per);
        prefix = ""; prePower = 1; per = false;
      } else {
        throw new SciTexError(`\\${name} is not a unit Folio knows.`);
      }
      continue;
    }
    if (/\p{L}/u.test(c) || "%°Ωµμ′″".includes(c)) {
      let j = i + 1;
      if (c === "°" && s[j] === "C") j += 1;
      else if (c !== "%" && c !== "°") while (j < s.length && (/\p{L}/u.test(s[j]!) || s[j] === "Ω")) j += 1;
      const sym = s.slice(i, j).join("");
      i = j;
      let power = 1;
      if (s[i] === "^") {
        const [arg, nj] = script(s, i + 1);
        i = nj;
        power = whole(arg, `The power ^${arg} of a unit must be a whole number.`);
      }
      const u = unitSymbol(sym);
      const tex = u ? u[0] : `\\mathrm{${sym}}`;
      const d = u ? u[1] : null;
      if (slashNext) {
        out.push(`${tex}${powerTex(power)}`);
        dim = dim && d ? addDim(dim, scaleDim(d, -power)) : null;
        last = { idx: out.length - 1, tex, p: power, udim: d };
        slashNext = false;
      } else {
        pushUnit(tex, d, power, false);
      }
      continue;
    }
    if (c === "/") { out.push("/"); slashNext = true; }
    else if (c === "(") { groups.push({ neg: slashNext, before: dim }); out.push("("); dim = NONE; slashNext = false; }
    else if (c === ")") {
      out.push(")");
      const g = groups.pop();
      if (g) dim = g.before && dim ? addDim(g.before, g.neg ? scaleDim(dim, -1) : dim) : null;
      if (s[i + 1] === "^") {
        const [arg, nj] = script(s, i + 2);
        out.push(`^{${arg.trim()}}`);
        i = nj;
        continue;
      }
    } else if (c === "1" && out.length === 0) out.push("1");
    else if (".*~ ·".includes(c)) { /* a product */ }
    else throw new SciTexError(`"${c}" cannot be read in a unit.`);
    i += 1;
  }
  if (prefix || per) throw new SciTexError("A unit prefix or \\per has no unit after it.");
  let tex = "";
  out.forEach((part, k) => {
    const prev = k > 0 ? out[k - 1]! : "";
    if (k > 0 && part !== "/" && part !== ")" && prev !== "/" && prev !== "(" && !part.startsWith("^")) tex += "\\,";
    tex += part;
  });
  return { tex, dim };
}

function group(d: string, fromLeft: boolean): string {
  const c = [...d];
  const n = c.length;
  if (n < 5) return d;
  return c.map((ch, k) => ((fromLeft ? k > 0 && k % 3 === 0 : k > 0 && (n - k) % 3 === 0) ? `\\,${ch}` : ch)).join("");
}

/** `\num{…}`: digits grouped in threes, `e` as a power of ten, `+-` as an uncertainty. */
export function num(src: string): string {
  const t = src.replace(/\s+/g, "");
  if (!t) throw new SciTexError("\\num{} is empty.");
  for (const sep of ["\\pm", "+-"]) {
    const k = t.indexOf(sep);
    if (k > 0) return `${num(t.slice(0, k))} \\pm ${num(t.slice(k + sep.length))}`;
  }
  let sign = "";
  let rest = t;
  if (t[0] === "-" || t[0] === "+") { sign = t[0]; rest = t.slice(1); }
  const ek = rest.search(/[eE]/);
  let mant = ek >= 0 ? rest.slice(0, ek) : rest;
  const exp = ek >= 0 ? rest.slice(ek + 1) : null;
  let unc: string | null = null;
  const pk = mant.indexOf("(");
  if (pk >= 0 && mant.endsWith(")")) { unc = mant.slice(pk + 1, -1); mant = mant.slice(0, pk); }
  const dk = mant.search(/[.,]/);
  const int = dk >= 0 ? mant.slice(0, dk) : mant;
  const frac = dk >= 0 ? mant.slice(dk + 1) : null;
  const digits = (x: string) => /^\d*$/.test(x);
  const bad = () => new SciTexError(`\\num{${src}} is not a number.`);
  if (!digits(int) || (frac !== null && !digits(frac)) || (unc !== null && !/^\d+$/.test(unc))) throw bad();
  if (!int && !frac && exp === null) throw bad();
  let m = sign;
  if (int || frac !== null) {
    m += group(int || "0", false);
    if (frac !== null) m += `.${group(frac, true)}`;
  }
  if (unc !== null) m += `(${unc})`;
  if (exp !== null) {
    let es = "";
    let ed = exp;
    if (exp[0] === "-") { es = "-"; ed = exp.slice(1); } else if (exp[0] === "+") ed = exp.slice(1);
    if (!ed || !/^\d+$/.test(ed)) throw bad();
    ed = ed.replace(/^0+/, "") || "0";
    const power = `10^{${es}${ed}}`;
    if (!m || m === "-" || m === "+") return `${m}${power}`;
    return `${m} \\times ${power}`;
  }
  return m;
}

const isArc = (u: string) => u.startsWith("^{\\circ}") || u.startsWith("^{\\prime");

export function quantity(n: string, u: string): string {
  const nn = num(n);
  const ut = unit(u).tex;
  return isArc(ut) ? `${nn}${ut}` : `${nn}\\,${ut}`;
}

export function ang(src: string): string {
  const parts = src.split(";");
  if (parts.length > 3) throw new SciTexError("\\ang{…} takes degrees, minutes and seconds.");
  const marks = ["^{\\circ}", "^{\\prime}", "^{\\prime\\prime}"];
  let out = "";
  parts.forEach((p, k) => { if (p.trim()) out += num(p) + marks[k]; });
  if (!out) throw new SciTexError("\\ang{} is empty.");
  return out;
}

// ---- Expansion -----------------------------------------------------------------------------------

function groupAt(s: string[], i: number): [string, number] | null {
  if (s[i] !== "{") return null;
  let depth = 0;
  let j = i;
  while (j < s.length) {
    if (s[j] === "\\") { j += 2; continue; }
    if (s[j] === "{") depth += 1;
    else if (s[j] === "}") {
      depth -= 1;
      if (depth === 0) return [s.slice(i + 1, j).join(""), j + 1];
    }
    j += 1;
  }
  return null;
}

const ARGS: Record<string, number> = { ce: 1, pu: 1, num: 1, si: 1, unit: 1, ang: 1, SI: 2, qty: 2 };

/** LaTeX with \ce, \pu, \SI, \qty, \num, \si, \unit and \ang written out; throws `SciTexError`. */
export function expandSci(latex: string): string {
  if (!latex.includes("\\")) return latex;
  const s = [...latex];
  let out = "";
  let i = 0;
  const skip = (k: number) => { while (k < s.length && isSpace(s[k])) k += 1; return k; };
  while (i < s.length) {
    if (s[i] !== "\\") { out += s[i]; i += 1; continue; }
    let j = i + 1;
    while (j < s.length && isAlpha(s[j])) j += 1;
    if (j === i + 1) { out += s.slice(i, i + 2).join(""); i += 2; continue; }
    const name = s.slice(i + 1, j).join("");
    const args = ARGS[name] ?? 0;
    if (!args) { out += s.slice(i, j).join(""); i = j; continue; }
    let k = skip(j);
    if (s[k] === "[") { while (k < s.length && s[k] !== "]") k += 1; k = skip(k + 1); }
    const got: string[] = [];
    for (let n = 0; n < args; n += 1) {
      k = skip(k);
      const g = groupAt(s, k);
      if (!g) throw new SciTexError(`\\${name} needs its argument in braces.`);
      got.push(g[0]);
      k = g[1];
    }
    let tex: string;
    switch (name) {
      case "ce": tex = ce(got[0]!); break;
      case "pu": {
        const tt = got[0]!.trim();
        const sp = tt.indexOf(" ");
        const n0 = sp > 0 ? tt.slice(0, sp) : "";
        tex = sp > 0 && (isDigit(n0[0]) || n0[0] === "-") ? quantity(n0, tt.slice(sp + 1)) : unit(tt).tex;
        break;
      }
      case "num": tex = num(got[0]!); break;
      case "si": case "unit": tex = unit(got[0]!).tex; break;
      case "ang": tex = ang(got[0]!); break;
      default: tex = quantity(got[0]!, got[1]!);
    }
    out += `{${tex}}`;
    if (out.length > 32000) throw new SciTexError("The equation is too long once its chemistry and units are written out.");
    i = k;
  }
  return out;
}

/** Whether the LaTeX uses chemistry or unit commands (the preview then expands it first). */
export function usesSci(latex: string): boolean {
  return /\\(ce|pu|SI|qty|num|si|unit|ang)(?![A-Za-z])/.test(latex);
}
