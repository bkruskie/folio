//! Chemical formulas and reactions written the mhchem way (`\ce{2H2 + O2 -> 2H2O}`), turned into
//! the plain LaTeX the rest of this crate reads: element symbols upright, counts as subscripts,
//! charges as superscripts, states in parentheses upright, reaction arrows with conditions above
//! and below. The editor's preview does the same in `ui/src/app/paper/sciTex.ts`; both are held
//! to one list of examples (`tests/fixtures/sci-expand.json`).
//!
//! The subset: species with coefficients (`2H2O`, `1/2O2`), groups `(…)`/`[…]` with counts,
//! charges (`Na+`, `SO4^2-`, `^{3+}`), states (`(aq)`, `(s)`, `(l)`, `(g)`), isotopes
//! (`^{14}_{6}C`), hydrates (`CuSO4*5H2O`, `CuSO4.5H2O`), bonds inside a formula (`-`, `=`, `#`),
//! the electron (`e-`), gas and precipitate marks (` ^`, ` v`), `+` between species, arrows
//! `->`, `<-`, `<->`, `<-->`, `<=>`, `<=>>`, `<<=>` with `[above][below]`, `{text}` kept as
//! text, `$…$` kept as math and commands such as `\alpha` or `\Delta` passed through.

/// Arrows, longest first, and what they print.
const ARROWS: &[(&str, &str)] = &[
    ("<-->", "\\longleftrightarrow"),
    ("<=>>", "\\rightleftharpoons"),
    ("<<=>", "\\rightleftharpoons"),
    ("<=>", "\\rightleftharpoons"),
    ("<->", "\\longleftrightarrow"),
    ("->", "\\longrightarrow"),
    ("<-", "\\longleftarrow"),
];

fn arrow_at(s: &[char], i: usize) -> Option<(&'static str, &'static str)> {
    ARROWS.iter().copied().find(|(pat, _)| {
        let p: Vec<char> = pat.chars().collect();
        s.len() >= i + p.len() && s[i..i + p.len()] == p[..]
    })
}

/// The index just after the group that opens at `i` (`open`…`close`, nested), or the end.
fn close_of(s: &[char], i: usize, open: char, close: char) -> usize {
    let mut depth = 0usize;
    let mut j = i;
    while j < s.len() {
        if s[j] == '\\' {
            j += 2;
            continue;
        }
        if s[j] == open {
            depth += 1;
        } else if s[j] == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return j + 1;
            }
        }
        j += 1;
    }
    s.len()
}

/// `\ce{…}`'s content as plain LaTeX.
pub fn ce(src: &str) -> String {
    let s: Vec<char> = src.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i].is_whitespace() {
            i += 1;
            continue;
        }
        if let Some((pat, tex)) = arrow_at(&s, i) {
            i += pat.chars().count();
            let mut conds: Vec<String> = Vec::new();
            while i < s.len() && s[i] == '[' && conds.len() < 2 {
                let end = close_of(&s, i, '[', ']');
                let inner: String = s[i + 1..end.saturating_sub(1).max(i + 1)].iter().collect();
                conds.push(condition(&inner));
                i = end;
            }
            parts.push(arrow(tex, &conds));
            continue;
        }
        // One token: up to whitespace (outside braces and math) or an arrow.
        let start = i;
        let mut depth = 0i32;
        let mut math = false;
        while i < s.len() {
            let c = s[i];
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '$' {
                math = !math;
            } else if !math && c == '{' {
                depth += 1;
            } else if !math && c == '}' {
                depth -= 1;
            } else if !math && depth <= 0 && (c.is_whitespace() || (i > start && arrow_at(&s, i).is_some())) {
                break;
            }
            i += 1;
        }
        let tok: String = s[start..i.min(s.len())].iter().collect();
        parts.push(token(&tok));
    }
    parts.join(" ")
}

fn arrow(tex: &str, conds: &[String]) -> String {
    let above = conds.first().filter(|c| !c.is_empty());
    let below = conds.get(1).filter(|c| !c.is_empty());
    match (above, below) {
        (None, None) => tex.to_string(),
        (Some(a), None) => format!("\\overset{{{a}}}{{{tex}}}"),
        (None, Some(b)) => format!("\\underset{{{b}}}{{{tex}}}"),
        (Some(a), Some(b)) => format!("\\underset{{{b}}}{{\\overset{{{a}}}{{{tex}}}}}"),
    }
}

/// An arrow's condition: words in lower case print as text (`[heat]`), anything else as a
/// formula (`[H2O]`, `[$\Delta$]`).
fn condition(c: &str) -> String {
    let t = c.trim();
    if t.is_empty() {
        return String::new();
    }
    if t.chars().all(|ch| ch.is_lowercase() || ch == ' ') {
        return format!("\\text{{{t}}}");
    }
    ce(t)
}

fn is_number(t: &str) -> bool {
    let mut digits = 0;
    for c in t.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else if !matches!(c, '.' | '/') {
            return false;
        }
    }
    digits > 0
}

fn token(t: &str) -> String {
    match t {
        "+" => return "+".into(),
        "^" => return "\\uparrow".into(),
        "v" => return "\\downarrow".into(),
        _ => {}
    }
    if is_number(t) {
        return format!("{}\\,", number(t));
    }
    // A lone lower-case letter or two is a coefficient written as a variable (`n H2O`).
    if t.chars().count() <= 2 && t.chars().all(|c| c.is_ascii_lowercase()) && t != "e" {
        return format!("{t}\\,");
    }
    species(t)
}

/// `1/2` as a small fraction; other numbers as written.
fn number(t: &str) -> String {
    match t.split_once('/') {
        Some((a, b)) if !a.is_empty() && !b.is_empty() => format!("\\tfrac{{{a}}}{{{b}}}"),
        _ => t.to_string(),
    }
}

/// What came last, to know whether digits are a count (after an element or a group) or a
/// coefficient (at the start, or after a hydrate dot).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    Start,
    Atom,
    Dot,
    Other,
}

fn species(t: &str) -> String {
    let s: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut last = Last::Start;
    // An isotope written before its element: ^{14}_{6}C or ^14C.
    if s.first() == Some(&'^') {
        let (sup, j) = script_arg(&s, 1, false);
        out.push_str(&format!("{{}}^{{{sup}}}"));
        i = j;
        if s.get(i) == Some(&'_') {
            let (sub, j) = script_arg(&s, i + 1, false);
            out.push_str(&format!("_{{{sub}}}"));
            i = j;
        }
    }
    while i < s.len() {
        let c = s[i];
        if c.is_ascii_uppercase() {
            let mut j = i + 1;
            while j < s.len() && s[j].is_ascii_lowercase() {
                j += 1;
            }
            let el: String = s[i..j].iter().collect();
            out.push_str(&format!("\\mathrm{{{el}}}"));
            last = Last::Atom;
            i = j;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < s.len() && (s[j].is_ascii_digit() || (last != Last::Atom && matches!(s[j], '.' | '/')))
            {
                j += 1;
            }
            let d: String = s[i..j].iter().collect();
            if last == Last::Atom {
                out.push_str(&format!("_{{{d}}}"));
                last = Last::Other;
            } else {
                out.push_str(&number(&d));
                // A coefficient stands a thin space from its formula (IUPAC's "2 H2O").
                if last == Last::Start && j < s.len() {
                    out.push_str("\\,");
                }
                last = Last::Other;
            }
            i = j;
        } else if c == '(' || c == '[' {
            let close = if c == '(' { ')' } else { ']' };
            let end = close_of(&s, i, c, close);
            let inner: String = s[i + 1..end.saturating_sub(1).max(i + 1)].iter().collect();
            if c == '(' && is_state(&inner) {
                out.push_str(&format!("\\mathrm{{({inner})}}"));
                last = Last::Other;
            } else {
                let (o, cl) = if c == '(' { ("(", ")") } else { ("[", "]") };
                out.push_str(&format!("{o}{}{cl}", species(&inner)));
                last = Last::Atom;
            }
            i = end;
        } else if c == '^' {
            let (sup, j) = script_arg(&s, i + 1, true);
            out.push_str(&format!("^{{{sup}}}"));
            last = Last::Other;
            i = j;
        } else if c == '_' {
            let (sub, j) = script_arg(&s, i + 1, false);
            out.push_str(&format!("_{{{sub}}}"));
            last = Last::Other;
            i = j;
        } else if (c == '+' || c == '-') && s[i..].iter().all(|x| *x == '+' || *x == '-') {
            // A charge at the end: Na+, Cl-, O2^2- written as O2--.
            let charge: String = s[i..].iter().map(|x| if *x == '-' { '-' } else { '+' }).collect();
            out.push_str(&format!("^{{{charge}}}"));
            break;
        } else if c == '-' {
            out.push_str("{-}");
            last = Last::Other;
            i += 1;
        } else if c == '=' {
            out.push_str("{=}");
            last = Last::Other;
            i += 1;
        } else if c == '#' {
            out.push_str("{\\equiv}");
            last = Last::Other;
            i += 1;
        } else if c == '*' || (c == '.' && last != Last::Start) {
            out.push_str("\\cdot ");
            last = Last::Dot;
            i += 1;
        } else if c == '{' {
            let end = close_of(&s, i, '{', '}');
            let inner: String = s[i + 1..end.saturating_sub(1).max(i + 1)].iter().collect();
            out.push_str(&format!("\\text{{{inner}}}"));
            last = Last::Other;
            i = end;
        } else if c == '$' {
            let mut j = i + 1;
            while j < s.len() && s[j] != '$' {
                j += 1;
            }
            let inner: String = s[i + 1..j.min(s.len())].iter().collect();
            out.push_str(&format!("{{{inner}}}"));
            last = Last::Other;
            i = (j + 1).min(s.len());
        } else if c == '\\' {
            let mut j = i + 1;
            while j < s.len() && s[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j == i + 1 && j < s.len() {
                j += 1;
            }
            // A command keeps its braced argument as written (`\text{cat.}`).
            if s.get(j) == Some(&'{') {
                j = close_of(&s, j, '{', '}');
            }
            let cmd: String = s[i..j].iter().collect();
            out.push_str(&cmd);
            out.push(' ');
            last = Last::Atom;
            i = j;
        } else if c == 'e' && last == Last::Start && s.get(i + 1).is_none_or(|x| matches!(x, '-' | '^')) {
            // The electron.
            out.push_str("\\mathrm{e}");
            last = Last::Other;
            i += 1;
        } else if c.is_ascii_lowercase() {
            out.push(c);
            last = Last::Other;
            i += 1;
        } else {
            match c {
                '%' | '&' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
            last = Last::Other;
            i += 1;
        }
    }
    out
}

/// A state of matter in parentheses: (s), (l), (g), (aq), (cr), (sln)…
fn is_state(inner: &str) -> bool {
    let n = inner.chars().count();
    (1..=3).contains(&n) && inner.chars().all(|c| c.is_ascii_lowercase())
}

/// The argument of `^` or `_`: a braced group, or (for a charge) digits then signs, or one
/// character. Returns the LaTeX and the index after it.
fn script_arg(s: &[char], i: usize, charge: bool) -> (String, usize) {
    match s.get(i) {
        Some('{') => {
            let end = close_of(s, i, '{', '}');
            let inner: String = s[i + 1..end.saturating_sub(1).max(i + 1)].iter().collect();
            (inner, end)
        }
        Some(_) => {
            let mut j = i;
            while j < s.len() && s[j].is_ascii_digit() {
                j += 1;
            }
            if charge {
                while j < s.len() && matches!(s[j], '+' | '-') {
                    j += 1;
                }
                if j < s.len() && j == i && s[j] == '.' {
                    // A radical dot.
                    return ("\\bullet".into(), j + 1);
                }
            }
            if j == i {
                j = i + 1;
            }
            (s[i..j].iter().collect(), j)
        }
        None => (String::new(), i),
    }
}
