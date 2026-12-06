//! Numbers and SI units written the siunitx way, turned into plain LaTeX: `\num{12345.6}` →
//! `12\,345.6`, `\num{1.2e-3}` → `1.2 \times 10^{-3}`, `\si{m/s^2}` or
//! `\unit{\metre\per\second\squared}` → upright unit symbols a thin space apart,
//! `\SI{9.81}{m/s^2}` / `\qty{…}{…}` → the number, a thin space, the unit, `\ang{30}` → `30°`.
//! The editor's preview does the same (`ui/src/app/paper/sciTex.ts`), both held to
//! `tests/fixtures/sci-expand.json`.
//!
//! Each unit also carries its dimension in SI base units, so [`check`] can point out a sum or
//! an equality whose quantities have different dimensions (`\SI{5}{kg} + \SI{3}{m}`). That is a
//! suggestion for the student to look at; nothing is ever changed.

use crate::MathError;

/// Exponents of the seven SI base units: length (m), mass (kg), time (s), current (A),
/// temperature (K), amount (mol), luminous intensity (cd).
pub type Dim = [i8; 7];

const NONE: Dim = [0; 7];

/// Unit symbols: (symbol, LaTeX, dimension). Exact symbols are matched before a prefix is
/// tried, so `min`, `Pa`, `cd` and `T` (tesla) are not read as prefixed units.
const UNITS: &[(&str, &str, Dim)] = &[
    ("m", "\\mathrm{m}", [1, 0, 0, 0, 0, 0, 0]),
    ("g", "\\mathrm{g}", [0, 1, 0, 0, 0, 0, 0]),
    ("s", "\\mathrm{s}", [0, 0, 1, 0, 0, 0, 0]),
    ("A", "\\mathrm{A}", [0, 0, 0, 1, 0, 0, 0]),
    ("K", "\\mathrm{K}", [0, 0, 0, 0, 1, 0, 0]),
    ("mol", "\\mathrm{mol}", [0, 0, 0, 0, 0, 1, 0]),
    ("cd", "\\mathrm{cd}", [0, 0, 0, 0, 0, 0, 1]),
    ("Hz", "\\mathrm{Hz}", [0, 0, -1, 0, 0, 0, 0]),
    ("N", "\\mathrm{N}", [1, 1, -2, 0, 0, 0, 0]),
    ("Pa", "\\mathrm{Pa}", [-1, 1, -2, 0, 0, 0, 0]),
    ("J", "\\mathrm{J}", [2, 1, -2, 0, 0, 0, 0]),
    ("W", "\\mathrm{W}", [2, 1, -3, 0, 0, 0, 0]),
    ("C", "\\mathrm{C}", [0, 0, 1, 1, 0, 0, 0]),
    ("V", "\\mathrm{V}", [2, 1, -3, -1, 0, 0, 0]),
    ("F", "\\mathrm{F}", [-2, -1, 4, 2, 0, 0, 0]),
    ("Ω", "\\Omega", [2, 1, -3, -2, 0, 0, 0]),
    ("S", "\\mathrm{S}", [-2, -1, 3, 2, 0, 0, 0]),
    ("Wb", "\\mathrm{Wb}", [2, 1, -2, -1, 0, 0, 0]),
    ("T", "\\mathrm{T}", [0, 1, -2, -1, 0, 0, 0]),
    ("H", "\\mathrm{H}", [2, 1, -2, -2, 0, 0, 0]),
    ("lm", "\\mathrm{lm}", [0, 0, 0, 0, 0, 0, 1]),
    ("lx", "\\mathrm{lx}", [-2, 0, 0, 0, 0, 0, 1]),
    ("Bq", "\\mathrm{Bq}", [0, 0, -1, 0, 0, 0, 0]),
    ("Gy", "\\mathrm{Gy}", [2, 0, -2, 0, 0, 0, 0]),
    ("Sv", "\\mathrm{Sv}", [2, 0, -2, 0, 0, 0, 0]),
    ("kat", "\\mathrm{kat}", [0, 0, -1, 0, 0, 1, 0]),
    ("L", "\\mathrm{L}", [3, 0, 0, 0, 0, 0, 0]),
    ("l", "\\mathrm{l}", [3, 0, 0, 0, 0, 0, 0]),
    ("min", "\\mathrm{min}", [0, 0, 1, 0, 0, 0, 0]),
    ("h", "\\mathrm{h}", [0, 0, 1, 0, 0, 0, 0]),
    ("d", "\\mathrm{d}", [0, 0, 1, 0, 0, 0, 0]),
    ("eV", "\\mathrm{eV}", [2, 1, -2, 0, 0, 0, 0]),
    ("Da", "\\mathrm{Da}", [0, 1, 0, 0, 0, 0, 0]),
    ("u", "\\mathrm{u}", [0, 1, 0, 0, 0, 0, 0]),
    ("t", "\\mathrm{t}", [0, 1, 0, 0, 0, 0, 0]),
    ("bar", "\\mathrm{bar}", [-1, 1, -2, 0, 0, 0, 0]),
    ("atm", "\\mathrm{atm}", [-1, 1, -2, 0, 0, 0, 0]),
    ("mmHg", "\\mathrm{mmHg}", [-1, 1, -2, 0, 0, 0, 0]),
    ("M", "\\mathrm{M}", [-3, 0, 0, 0, 0, 1, 0]),
    ("cal", "\\mathrm{cal}", [2, 1, -2, 0, 0, 0, 0]),
    ("rad", "\\mathrm{rad}", NONE),
    ("sr", "\\mathrm{sr}", NONE),
    ("%", "\\%", NONE),
    ("°C", "{}^{\\circ}\\mathrm{C}", [0, 0, 0, 0, 1, 0, 0]),
    ("°", "^{\\circ}", NONE),
    ("′", "^{\\prime}", NONE),
    ("″", "^{\\prime\\prime}", NONE),
];

/// SI prefixes: symbol and LaTeX.
const PREFIXES: &[(&str, &str)] = &[
    ("Q", "Q"),
    ("R", "R"),
    ("Y", "Y"),
    ("Z", "Z"),
    ("E", "E"),
    ("P", "P"),
    ("T", "T"),
    ("G", "G"),
    ("M", "M"),
    ("k", "k"),
    ("h", "h"),
    ("da", "da"),
    ("d", "d"),
    ("c", "c"),
    ("m", "m"),
    ("µ", "\\mu"),
    ("μ", "\\mu"),
    ("u", "\\mu"),
    ("n", "n"),
    ("p", "p"),
    ("f", "f"),
    ("a", "a"),
    ("z", "z"),
    ("y", "y"),
];

/// siunitx's unit macros and the symbols they stand for.
const UNIT_MACROS: &[(&str, &str)] = &[
    ("metre", "m"),
    ("meter", "m"),
    ("gram", "g"),
    ("kilogram", "kg"),
    ("second", "s"),
    ("ampere", "A"),
    ("kelvin", "K"),
    ("mole", "mol"),
    ("candela", "cd"),
    ("hertz", "Hz"),
    ("newton", "N"),
    ("pascal", "Pa"),
    ("joule", "J"),
    ("watt", "W"),
    ("coulomb", "C"),
    ("volt", "V"),
    ("farad", "F"),
    ("ohm", "Ω"),
    ("siemens", "S"),
    ("weber", "Wb"),
    ("tesla", "T"),
    ("henry", "H"),
    ("lumen", "lm"),
    ("lux", "lx"),
    ("becquerel", "Bq"),
    ("gray", "Gy"),
    ("sievert", "Sv"),
    ("katal", "kat"),
    ("litre", "L"),
    ("liter", "L"),
    ("minute", "min"),
    ("hour", "h"),
    ("day", "d"),
    ("electronvolt", "eV"),
    ("dalton", "Da"),
    ("atomicmassunit", "u"),
    ("tonne", "t"),
    ("bar", "bar"),
    ("atmosphere", "atm"),
    ("mmHg", "mmHg"),
    ("molar", "M"),
    ("calorie", "cal"),
    ("radian", "rad"),
    ("steradian", "sr"),
    ("percent", "%"),
    ("celsius", "°C"),
    ("degreeCelsius", "°C"),
    ("degree", "°"),
    ("arcminute", "′"),
    ("arcsecond", "″"),
];

const PREFIX_MACROS: &[(&str, &str)] = &[
    ("quetta", "Q"),
    ("ronna", "R"),
    ("yotta", "Y"),
    ("zetta", "Z"),
    ("exa", "E"),
    ("peta", "P"),
    ("tera", "T"),
    ("giga", "G"),
    ("mega", "M"),
    ("kilo", "k"),
    ("hecto", "h"),
    ("deca", "da"),
    ("deka", "da"),
    ("deci", "d"),
    ("centi", "c"),
    ("milli", "m"),
    ("micro", "µ"),
    ("nano", "n"),
    ("pico", "p"),
    ("femto", "f"),
    ("atto", "a"),
    ("zepto", "z"),
    ("yocto", "y"),
];

fn err<T>(s: impl Into<String>) -> Result<T, MathError> {
    Err(MathError { summary: s.into() })
}

/// One unit symbol as LaTeX and its dimension: an exact symbol, or a prefix and a symbol.
pub fn symbol(sym: &str) -> Option<(String, Dim)> {
    if let Some((_, tex, dim)) = UNITS.iter().find(|(s, _, _)| *s == sym) {
        return Some((tex.to_string(), *dim));
    }
    for (p, ptex) in PREFIXES {
        if let Some(rest) = sym.strip_prefix(p) {
            if rest.is_empty() {
                continue;
            }
            if let Some((_, tex, dim)) = UNITS.iter().find(|(s, _, _)| *s == rest) {
                // Only plain symbols take a prefix (not °, % or °C).
                if !tex.starts_with("\\mathrm{") {
                    continue;
                }
                let inner = &tex["\\mathrm{".len()..tex.len() - 1];
                let t = if ptex.starts_with('\\') {
                    format!("{ptex}\\mathrm{{{inner}}}")
                } else {
                    format!("\\mathrm{{{ptex}{inner}}}")
                };
                return Some((t, *dim));
            }
        }
    }
    None
}

/// A unit as parsed: what it prints and its dimension (`None` when a symbol is unknown, which
/// prints as written and leaves the dimension unknown).
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub tex: String,
    pub dim: Option<Dim>,
}

fn scale(d: Dim, k: i8) -> Dim {
    d.map(|x| x.saturating_mul(k))
}

fn add(a: Dim, b: Dim) -> Dim {
    let mut o = a;
    for i in 0..7 {
        o[i] = a[i].saturating_add(b[i]);
    }
    o
}

fn power_tex(p: i32) -> String {
    if p == 1 {
        String::new()
    } else {
        format!("^{{{p}}}")
    }
}

/// Parse a unit written literally (`m/s^2`, `kg.m.s^-2`, `J/(kg K)`) or with siunitx macros
/// (`\kilo\metre\per\second\squared`).
pub fn unit(src: &str) -> Result<Unit, MathError> {
    let s: Vec<char> = src.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut dim: Option<Dim> = Some(NONE);
    // Pending state for macros.
    let mut prefix = String::new();
    let mut pre_power: i32 = 1;
    let mut per = false;
    // After a literal "/", the next unit or group is in the denominator.
    let mut slash_next = false;
    // The last unit pushed: its index in `out`, the symbol's LaTeX, power and dimension.
    let mut last: Option<(usize, String, i32, Option<Dim>, bool)> = None;
    let mut i = 0;
    let mut group_stack: Vec<(usize, bool, Option<Dim>)> = Vec::new();
    let push_unit = |out: &mut Vec<String>,
                     dim: &mut Option<Dim>,
                     last: &mut Option<(usize, String, i32, Option<Dim>, bool)>,
                     tex: String,
                     udim: Option<Dim>,
                     power: i32,
                     neg: bool| {
        let p = if neg { -power } else { power };
        out.push(format!("{tex}{}", power_tex(p)));
        *dim = match (*dim, udim) {
            (Some(d), Some(u)) => Some(add(d, scale(u, p as i8))),
            _ => None,
        };
        *last = Some((out.len() - 1, tex, p, udim, false));
    };
    while i < s.len() {
        let c = s[i];
        if c == '\\' {
            let mut j = i + 1;
            while j < s.len() && s[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j == i + 1 {
                // `\,` `\;` `\ ` `\%`: spacing is a product; `\%` is percent.
                if s.get(j) == Some(&'%') {
                    let (tex, d) = symbol("%").unwrap_or_default();
                    push_unit(&mut out, &mut dim, &mut last, tex, Some(d), 1, false);
                }
                i = (j + 1).min(s.len());
                continue;
            }
            let name: String = s[i + 1..j].iter().collect();
            i = j;
            match name.as_str() {
                "per" => per = true,
                "square" => pre_power = 2,
                "cubic" => pre_power = 3,
                "squared" | "cubed" | "tothe" => {
                    let k: i32 = match name.as_str() {
                        "squared" => 2,
                        "cubed" => 3,
                        _ => {
                            let (arg, nj) = brace_arg(&s, i);
                            i = nj;
                            arg.trim().parse().map_err(|_| MathError {
                                summary: format!("\\tothe{{{arg}}} needs a whole number."),
                            })?
                        }
                    };
                    let Some((idx, tex, p, udim, _)) = last.take() else {
                        return err(format!("\\{name} must follow a unit."));
                    };
                    // Undo the old power, apply the new one.
                    let np = p * k;
                    out[idx] = format!("{tex}{}", power_tex(np));
                    dim = match (dim, udim) {
                        (Some(d), Some(u)) => Some(add(d, scale(u, (np - p) as i8))),
                        _ => None,
                    };
                    last = Some((idx, tex, np, udim, false));
                }
                "raiseto" => {
                    let (arg, nj) = brace_arg(&s, i);
                    i = nj;
                    pre_power = arg.trim().parse().map_err(|_| MathError {
                        summary: format!("\\raiseto{{{arg}}} needs a whole number."),
                    })?;
                }
                "cdot" | "times" => {}
                n => {
                    if let Some((_, p)) = PREFIX_MACROS.iter().find(|(m, _)| *m == n) {
                        prefix.push_str(p);
                    } else if let Some((_, sym)) = UNIT_MACROS.iter().find(|(m, _)| *m == n) {
                        let full = format!("{prefix}{sym}");
                        let (tex, d) = symbol(&full)
                            .map_or((format!("\\mathrm{{{full}}}"), None), |(t, d)| (t, Some(d)));
                        push_unit(&mut out, &mut dim, &mut last, tex, d, pre_power, per);
                        prefix.clear();
                        pre_power = 1;
                        per = false;
                    } else {
                        return err(format!("\\{n} is not a unit Folio knows."));
                    }
                }
            }
            continue;
        }
        if c.is_alphabetic() || matches!(c, '%' | '°' | 'Ω' | 'µ' | 'μ' | '′' | '″') {
            let mut j = i + 1;
            if c == '°' && s.get(j) == Some(&'C') {
                j += 1;
            } else if c != '%' && c != '°' {
                while j < s.len() && (s[j].is_alphabetic() || matches!(s[j], 'Ω')) {
                    j += 1;
                }
            }
            let sym: String = s[i..j].iter().collect();
            i = j;
            let mut power = 1;
            if s.get(i) == Some(&'^') {
                let (arg, nj) = script(&s, i + 1);
                i = nj;
                power = arg.trim().parse().map_err(|_| MathError {
                    summary: format!("The power ^{arg} of a unit must be a whole number."),
                })?;
            }
            let (tex, d) = match symbol(&sym) {
                Some((t, d)) => (t, Some(d)),
                None => (format!("\\mathrm{{{sym}}}"), None),
            };
            let neg = slash_next;
            if slash_next {
                // Printed as written: the slash stays, the power keeps its sign.
                out.push(format!("{tex}{}", power_tex(power)));
                dim = match (dim, d) {
                    (Some(a), Some(u)) => Some(add(a, scale(u, -power as i8))),
                    _ => None,
                };
                last = Some((out.len() - 1, tex, power, d, true));
                slash_next = false;
            } else {
                push_unit(&mut out, &mut dim, &mut last, tex, d, power, neg);
            }
            continue;
        }
        match c {
            '/' => {
                out.push("/".into());
                slash_next = true;
            }
            '(' => {
                group_stack.push((out.len(), slash_next, dim));
                out.push("(".into());
                dim = Some(NONE);
                slash_next = false;
            }
            ')' => {
                out.push(")".into());
                if let Some((_, neg, before)) = group_stack.pop() {
                    dim = match (before, dim) {
                        (Some(b), Some(g)) => Some(add(b, if neg { scale(g, -1) } else { g })),
                        _ => None,
                    };
                }
                if s.get(i + 1) == Some(&'^') {
                    let (arg, nj) = script(&s, i + 2);
                    out.push(format!("^{{{}}}", arg.trim()));
                    i = nj;
                    continue;
                }
            }
            '1' if out.is_empty() => out.push("1".into()),
            '.' | '*' | '~' | ' ' | '\u{B7}' => {}
            _ => return err(format!("\"{c}\" cannot be read in a unit.")),
        }
        i += 1;
    }
    if !prefix.is_empty() || per {
        return err("A unit prefix or \\per has no unit after it.");
    }
    // Join with thin spaces, but not around a slash or inside parentheses' edges.
    let mut tex = String::new();
    for (k, part) in out.iter().enumerate() {
        let prev = if k > 0 { out[k - 1].as_str() } else { "" };
        let sep = k > 0 && part != "/" && part != ")" && prev != "/" && prev != "(" && !part.starts_with('^');
        if sep {
            tex.push_str("\\,");
        }
        tex.push_str(part);
    }
    Ok(Unit { tex, dim })
}

/// The content of a braced group at `i` and the index after it (spaces before it skipped).
fn brace_arg(s: &[char], mut i: usize) -> (String, usize) {
    while i < s.len() && s[i] == ' ' {
        i += 1;
    }
    if s.get(i) != Some(&'{') {
        return (String::new(), i);
    }
    let mut depth = 0;
    let start = i + 1;
    while i < s.len() {
        match s[i] {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (s[start..i].iter().collect(), i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (s[start..].iter().collect(), s.len())
}

/// A power after `^`: `{-2}`, `-2`, `2`.
fn script(s: &[char], i: usize) -> (String, usize) {
    if s.get(i) == Some(&'{') {
        return brace_arg(s, i);
    }
    let mut j = i;
    if matches!(s.get(j), Some('-' | '+')) {
        j += 1;
    }
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
    }
    (s[i..j].iter().collect(), j)
}

/// `\num{…}` as LaTeX: digits grouped in threes with thin spaces when a part has five or more,
/// a comma read as the decimal mark, `e`/`E` as a power of ten, `+-` or `\pm` as an
/// uncertainty, `(5)` kept as written.
pub fn num(src: &str) -> Result<String, MathError> {
    let t: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() {
        return err("\\num{} is empty.");
    }
    for sep in ["\\pm", "+-"] {
        if let Some((a, b)) = t.split_once(sep) {
            if !a.is_empty() {
                return Ok(format!("{} \\pm {}", num(a)?, num(b)?));
            }
        }
    }
    let (sign, rest) = match t.chars().next() {
        Some('-') => ("-", &t[1..]),
        Some('+') => ("+", &t[1..]),
        _ => ("", t.as_str()),
    };
    let (mant, exp) = match rest.find(['e', 'E']) {
        Some(k) => (&rest[..k], Some(&rest[k + 1..])),
        None => (rest, None),
    };
    // An uncertainty in parentheses at the end of the mantissa: 1.234(5).
    let (mant, unc) = match mant.find('(') {
        Some(k) if mant.ends_with(')') => (&mant[..k], Some(&mant[k + 1..mant.len() - 1])),
        _ => (mant, None),
    };
    let (int, frac) = match mant.find(['.', ',']) {
        Some(k) => (&mant[..k], Some(&mant[k + 1..])),
        None => (mant, None),
    };
    let digits = |x: &str| x.chars().all(|c| c.is_ascii_digit());
    let bad = || MathError {
        summary: format!("\\num{{{src}}} is not a number."),
    };
    if !digits(int) || !frac.is_none_or(digits) || !unc.is_none_or(|u| !u.is_empty() && digits(u)) {
        return Err(bad());
    }
    if int.is_empty() && frac.is_none_or(str::is_empty) && exp.is_none() {
        return Err(bad());
    }
    let mut m = String::new();
    m.push_str(sign);
    if !int.is_empty() || frac.is_some() {
        m.push_str(&group(if int.is_empty() { "0" } else { int }, false));
        if let Some(f) = frac {
            m.push('.');
            m.push_str(&group(f, true));
        }
    }
    if let Some(u) = unc {
        m.push_str(&format!("({u})"));
    }
    if let Some(e) = exp {
        let (es, ed) = match e.chars().next() {
            Some('-') => ("-", &e[1..]),
            Some('+') => ("", &e[1..]),
            _ => ("", e),
        };
        if ed.is_empty() || !digits(ed) {
            return Err(bad());
        }
        let ed = ed.trim_start_matches('0');
        let ed = if ed.is_empty() { "0" } else { ed };
        let power = format!("10^{{{es}{ed}}}");
        if m.is_empty() || m == "-" || m == "+" {
            return Ok(format!("{m}{power}"));
        }
        return Ok(format!("{m} \\times {power}"));
    }
    Ok(m)
}

/// Digits in threes with thin spaces when there are five or more (siunitx's default):
/// the integer part grouped from the right, the decimals from the left.
fn group(d: &str, from_left: bool) -> String {
    let n = d.chars().count();
    if n < 5 {
        return d.to_string();
    }
    let c: Vec<char> = d.chars().collect();
    let mut out = String::new();
    for (k, ch) in c.iter().enumerate() {
        let boundary = if from_left {
            k > 0 && k.is_multiple_of(3)
        } else {
            k > 0 && (n - k).is_multiple_of(3)
        };
        if boundary {
            out.push_str("\\,");
        }
        out.push(*ch);
    }
    out
}

/// Whether a unit is an angle in degrees, minutes or seconds (printed without a space).
fn is_arc(u: &str) -> bool {
    u.starts_with("^{\\circ}") || u.starts_with("^{\\prime")
}

/// `\SI{n}{u}` / `\qty{n}{u}` as LaTeX.
pub fn quantity(n: &str, u: &str) -> Result<String, MathError> {
    let n = num(n)?;
    let u = unit(u)?.tex;
    Ok(if is_arc(&u) {
        format!("{n}{u}")
    } else {
        format!("{n}\\,{u}")
    })
}

/// `\ang{30}` or `\ang{12;30;15}` (degrees; minutes; seconds).
pub fn ang(src: &str) -> Result<String, MathError> {
    let parts: Vec<&str> = src.split(';').collect();
    if parts.len() > 3 {
        return err("\\ang{…} takes degrees, minutes and seconds.");
    }
    let marks = ["^{\\circ}", "^{\\prime}", "^{\\prime\\prime}"];
    let mut out = String::new();
    for (k, p) in parts.iter().enumerate() {
        if p.trim().is_empty() {
            continue;
        }
        out.push_str(&num(p)?);
        out.push_str(marks[k]);
    }
    if out.is_empty() {
        return err("\\ang{} is empty.");
    }
    Ok(out)
}

/// A dimension in base units, as a reader sees it: "kg·m·s⁻²"; "no unit" is the empty string.
pub fn dim_text(d: &Dim) -> String {
    const NAMES: [&str; 7] = ["m", "kg", "s", "A", "K", "mol", "cd"];
    // Printed in the usual order: kg, m, s, A, K, mol, cd.
    const ORDER: [usize; 7] = [1, 0, 2, 3, 4, 5, 6];
    let sup = |n: i8| -> String {
        if n == 1 {
            return String::new();
        }
        n.to_string()
            .chars()
            .map(|c| match c {
                '-' => '⁻',
                '0' => '⁰',
                '1' => '¹',
                '2' => '²',
                '3' => '³',
                '4' => '⁴',
                '5' => '⁵',
                '6' => '⁶',
                '7' => '⁷',
                '8' => '⁸',
                _ => '⁹',
            })
            .collect()
    };
    ORDER
        .iter()
        .filter(|&&k| d[k] != 0)
        .map(|&k| format!("{}{}", NAMES[k], sup(d[k])))
        .collect::<Vec<_>>()
        .join("·")
}

// ---------------------------------------------------------------------------------------------
// The unit check

/// Two quantities that are added, subtracted or set equal but have different dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitIssue {
    /// The first term as written (LaTeX).
    pub a: String,
    /// Its dimension in base units ("" for a plain number).
    pub a_dim: String,
    pub b: String,
    pub b_dim: String,
}

/// Read the equation's sums and equalities; where two terms both have a known dimension (from
/// `\SI`/`\qty`/`\si`/`\unit` and plain numbers) and they differ, say so. Terms with symbols
/// (`m a`) have no known dimension and are not judged. At most three issues.
pub fn check(latex: &str) -> Vec<UnitIssue> {
    let s: Vec<char> = latex.chars().collect();
    let mut out: Vec<UnitIssue> = Vec::new();
    // Each chain of relations is one comparison: a = b + c = d.
    let mut terms: Vec<(String, Option<Dim>, bool)> = Vec::new();
    split_terms(&s, &mut terms);
    let known: Vec<&(String, Option<Dim>, bool)> = terms.iter().filter(|t| t.1.is_some()).collect();
    if !known.iter().any(|t| t.2) {
        return out;
    }
    for (i, a) in known.iter().enumerate() {
        for b in known.iter().skip(i + 1) {
            if a.1 != b.1 && (a.2 || b.2) {
                let issue = UnitIssue {
                    a: a.0.trim().to_string(),
                    a_dim: dim_text(&a.1.unwrap_or(NONE)),
                    b: b.0.trim().to_string(),
                    b_dim: dim_text(&b.1.unwrap_or(NONE)),
                };
                if !out
                    .iter()
                    .any(|o| o.a_dim == issue.a_dim && o.b_dim == issue.b_dim)
                {
                    out.push(issue);
                }
                if out.len() >= 3 {
                    return out;
                }
            }
        }
        // Compare each term with the first known one only after the first pass found nothing
        // more specific: one issue per pair of dimensions is enough.
    }
    out
}

const RELATIONS: &[&str] = &[
    "approx", "equiv", "le", "leq", "ge", "geq", "ne", "neq", "sim", "simeq", "cong", "lt", "gt", "pm", "mp",
];

/// Split at top-level relations and `+`/`-`; each term with its dimension (if known) and
/// whether it carries a unit.
fn split_terms(s: &[char], terms: &mut Vec<(String, Option<Dim>, bool)>) {
    let mut depth = 0i32;
    let mut start = 0;
    let mut i = 0;
    let cut = |a: usize, b: usize, terms: &mut Vec<(String, Option<Dim>, bool)>| {
        let t: String = s[a..b].iter().collect();
        if !t.trim().is_empty() {
            let (d, has) = term_dim(&t);
            terms.push((t, d, has));
        }
    };
    while i < s.len() {
        let c = s[i];
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '\\' => {
                let mut j = i + 1;
                while j < s.len() && s[j].is_ascii_alphabetic() {
                    j += 1;
                }
                if j == i + 1 {
                    j = (j + 1).min(s.len());
                }
                let name: String = s[i + 1..j].iter().collect();
                if depth == 0 && (RELATIONS.contains(&name.as_str()) || name == "\\") {
                    cut(start, i, terms);
                    start = j;
                } else if name == "left" || name == "right" {
                    // `\left(` … `\right)` counts as a group.
                    depth += if name == "left" { 1 } else { -1 };
                }
                i = j;
                continue;
            }
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '=' | '<' | '>' | '&' if depth == 0 => {
                cut(start, i, terms);
                start = i + 1;
            }
            '+' | '-' if depth == 0 => {
                // A sign at the start of a term is not a split.
                let before: String = s[start..i].iter().collect();
                if !before.trim().is_empty()
                    && !matches!(s.get(i.wrapping_sub(1)), Some('^' | '_' | 'e' | 'E'))
                {
                    cut(start, i, terms);
                    start = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    cut(start, s.len(), terms);
}

/// The dimension of a product/quotient term made of quantities and numbers, and whether it has
/// a unit. `None` for anything with a symbol or a command not understood here.
fn term_dim(t: &str) -> (Option<Dim>, bool) {
    let s: Vec<char> = t.chars().collect();
    let mut d = NONE;
    let mut has_unit = false;
    let mut divide = false;
    let mut i = 0;
    let mut any = false;
    let mut last: Option<Dim> = None;
    let apply = |d: &mut Dim, x: Dim, divide: &mut bool| {
        *d = add(*d, if *divide { scale(x, -1) } else { x });
        *divide = false;
    };
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() || c == '{' || c == '}' {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            while i < s.len() && (s[i].is_ascii_digit() || s[i] == '.') {
                i += 1;
            }
            any = true;
            last = Some(NONE);
            divide = false;
            continue;
        }
        if c == '/' {
            divide = true;
            i += 1;
            continue;
        }
        if c == '*' {
            i += 1;
            continue;
        }
        if c == '^' {
            let (arg, j) = script(&s, i + 1);
            let Ok(p) = arg.trim().parse::<i8>() else {
                return (None, has_unit);
            };
            if let Some(x) = last {
                // The factor was already applied once; apply it p - 1 more times.
                d = add(d, scale(x, p - 1));
            }
            i = j;
            continue;
        }
        if c == '\\' {
            let mut j = i + 1;
            while j < s.len() && s[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j == i + 1 {
                // \, \; \! \  spacing.
                i = (j + 1).min(s.len());
                continue;
            }
            let name: String = s[i + 1..j].iter().collect();
            i = j;
            match name.as_str() {
                "times" | "cdot" | "quad" | "qquad" | "left" | "right" => {}
                "begin" | "end" => {
                    // An environment's name (aligned rows are read as one chain).
                    i = brace_arg(&s, i).1;
                }
                "SI" | "qty" => {
                    let (_n, j1) = brace_arg_opt(&s, i);
                    let (u, j2) = brace_arg(&s, j1);
                    i = j2;
                    let Ok(un) = unit(&u) else { return (None, true) };
                    let Some(x) = un.dim else { return (None, true) };
                    apply(&mut d, x, &mut divide);
                    last = Some(x);
                    has_unit = true;
                    any = true;
                }
                "si" | "unit" => {
                    let (u, j1) = brace_arg_opt(&s, i);
                    i = j1;
                    let Ok(un) = unit(&u) else { return (None, true) };
                    let Some(x) = un.dim else { return (None, true) };
                    apply(&mut d, x, &mut divide);
                    last = Some(x);
                    has_unit = true;
                    any = true;
                }
                "num" => {
                    let (_n, j1) = brace_arg_opt(&s, i);
                    i = j1;
                    last = Some(NONE);
                    divide = false;
                    any = true;
                }
                "frac" | "dfrac" | "tfrac" => {
                    let (a, j1) = brace_arg(&s, i);
                    let (b, j2) = brace_arg(&s, j1);
                    i = j2;
                    let (da, ha) = term_dim(&a);
                    let (db, hb) = term_dim(&b);
                    let (Some(da), Some(db)) = (da, db) else {
                        return (None, has_unit || ha || hb);
                    };
                    let x = add(da, scale(db, -1));
                    apply(&mut d, x, &mut divide);
                    last = Some(x);
                    has_unit |= ha || hb;
                    any = true;
                }
                _ => return (None, has_unit),
            }
            continue;
        }
        if c == '(' {
            // A parenthesised sum: every term must agree; its dimension is theirs.
            let mut depth = 0;
            let mut j = i;
            while j < s.len() {
                match s[j] {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let inner: Vec<char> = s[i + 1..j.min(s.len())].to_vec();
            let mut sub = Vec::new();
            split_terms(&inner, &mut sub);
            let dims: Vec<Option<Dim>> = sub.iter().map(|t| t.1).collect();
            let first = dims.first().copied().flatten();
            if first.is_none() || dims.iter().any(|x| *x != first) {
                return (None, has_unit || sub.iter().any(|t| t.2));
            }
            let x = first.unwrap_or(NONE);
            apply(&mut d, x, &mut divide);
            last = Some(x);
            has_unit |= sub.iter().any(|t| t.2);
            any = true;
            i = (j + 1).min(s.len());
            continue;
        }
        return (None, has_unit);
    }
    if any {
        (Some(d), has_unit)
    } else {
        (None, has_unit)
    }
}

/// Like [`brace_arg`], skipping an optional `[options]` first.
fn brace_arg_opt(s: &[char], mut i: usize) -> (String, usize) {
    while i < s.len() && s[i] == ' ' {
        i += 1;
    }
    if s.get(i) == Some(&'[') {
        while i < s.len() && s[i] != ']' {
            i += 1;
        }
        i += 1;
    }
    brace_arg(s, i)
}
