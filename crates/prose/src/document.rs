//! Checks across the whole paper: one variety of English, one way of writing each term, number
//! and quotation-mark conventions, abbreviations defined at first use, heading capitalisation,
//! and block quotations with their citations. Each passage contributes facts (cached with it);
//! this pass reads the facts in paper order.

use std::collections::{HashMap, HashSet};

use csm::{DocumentStyle, WritingBlockKind as K, WritingDialect};

use crate::lists::{KNOWN_ABBREVIATIONS, MINOR_WORDS_SHORT, PREPOSITIONS_LONG};
use crate::rules::match_case;
use crate::spell::DialectWord;
use crate::text::{Text, Tk};
use crate::Found;

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub dialect_words: Vec<DialectWord>,
    pub acronyms: Vec<Acronym>,
    /// (start, end, uses the % sign)
    pub percents: Vec<(usize, usize, bool)>,
    /// (start, end, has a comma)
    pub thousands: Vec<(usize, usize, bool)>,
    /// Quotation marks: (position, straight?, opening?)
    pub quote_marks: Vec<(usize, bool, bool)>,
    /// US punctuation candidates: (start, end, replacement)
    pub quote_punct: Vec<(usize, usize, String)>,
    pub heading: Option<Heading>,
    pub cited: bool,
    pub last_sentence_cited: bool,
    pub len: usize,
}

#[derive(Debug, Clone)]
pub struct Acronym {
    pub start: usize,
    pub end: usize,
    pub base: String,
    pub defined: bool,
}

#[derive(Debug, Clone)]
pub struct Heading {
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub title_case: bool,
    pub sentence_case: bool,
    pub apa: String,
    pub headline: String,
    pub sentence: String,
}

pub fn facts(t: &Text, kind: K, style: DocumentStyle) -> Facts {
    let mut f = Facts {
        len: t.chars.len(),
        ..Default::default()
    };
    f.cited = t.sentences.iter().any(|s| s.cited) || !crate::rules::typed_citations(t, style).is_empty();
    f.last_sentence_cited = t.sentences.last().is_some_and(|s| s.cited);
    let in_q = |a: usize, b: usize| t.in_quote(a, b);
    for (i, k) in t.toks.iter().enumerate() {
        match k.kind {
            Tk::Word => {
                let w = t.slice(k.start, k.end);
                let core = w
                    .strip_suffix('s')
                    .filter(|b| b.chars().count() >= 2 && b.chars().all(|c| c.is_ascii_uppercase()))
                    .unwrap_or(&w);
                let n = core.chars().count();
                if (2..=6).contains(&n)
                    && core.chars().all(|c| c.is_ascii_uppercase())
                    && !KNOWN_ABBREVIATIONS.contains(&core)
                    && !in_q(k.start, k.end)
                    && !roman(core)
                {
                    let prev = t.prev_solid(i).map(|p| t.toks[p].kind);
                    let next = t.next_solid(i).map(|p| t.toks[p].kind);
                    // "(WHO)" after the full name, or "WHO (World Health Organization)".
                    let defined = matches!(prev, Some(Tk::Punct('(')))
                        && matches!(next, Some(Tk::Punct(')' | ';' | ',')))
                        || matches!(next, Some(Tk::Punct('(')))
                            && t.next_solid(i).and_then(|p| t.next_solid(p)).is_some_and(|q| {
                                t.toks[q].kind == Tk::Word && t.chars[t.toks[q].start].is_uppercase()
                            });
                    f.acronyms.push(Acronym {
                        start: k.start,
                        end: k.end,
                        base: core.to_string(),
                        defined,
                    });
                }
                let lw = t.tok_lower(i);
                if (lw == "percent" || lw == "per")
                    && t.prev_solid(i).is_some_and(|p| t.toks[p].kind == Tk::Number)
                {
                    let end = if lw == "per" {
                        match t.next_solid(i) {
                            Some(j) if t.tok_lower(j) == "cent" => t.toks[j].end,
                            _ => continue,
                        }
                    } else {
                        k.end
                    };
                    if !in_q(k.start, end) {
                        f.percents.push((k.start, end, false));
                    }
                }
            }
            Tk::Number => {
                let n = t.slice(k.start, k.end);
                if n.ends_with('%') && !in_q(k.start, k.end) {
                    f.percents.push((k.start, k.end, true));
                }
                let digits = n.trim_end_matches('%');
                if !digits.contains('.') && !in_q(k.start, k.end) {
                    let plain: String = digits.chars().filter(|c| c.is_ascii_digit()).collect();
                    let after_page = t.prev_solid(i).is_some_and(|p| {
                        matches!(t.tok_lower(p).as_str(), "p" | "pp" | "page" | "pages" | "no")
                    }) || t
                        .prev_solid(i)
                        .and_then(|p| t.prev_solid(p))
                        .is_some_and(|p| matches!(t.tok_lower(p).as_str(), "p" | "pp"));
                    if digits.contains(',') && plain.len() >= 4 {
                        f.thousands
                            .push((k.start, k.end - usize::from(n.ends_with('%')), true));
                    } else if plain.len() >= 5 && !after_page && !digits.contains(',') {
                        f.thousands
                            .push((k.start, k.end - usize::from(n.ends_with('%')), false));
                    }
                }
            }
            _ => {}
        }
    }
    for q in &t.quotes {
        if q.open_char == '\u{2018}' {
            continue;
        }
        let straight = q.open_char == '"';
        f.quote_marks.push((q.start, straight, true));
        f.quote_marks.push((q.end - 1, straight, false));
        // ”. → .”  (US convention), not when a citation or bracket follows.
        if let Some(&p @ ('.' | ',')) = t.chars.get(q.end) {
            let (ia, ib) = q.inner();
            let words = t
                .toks
                .iter()
                .filter(|k| k.kind == Tk::Word && k.start >= ia && k.end <= ib)
                .count();
            if words >= 1 && !matches!(t.chars.get(q.end - 2), Some('.' | ',' | '?' | '!')) {
                f.quote_punct
                    .push((q.end - 1, q.end + 1, format!("{p}{}", q.close_char)));
            }
        }
    }
    if kind == K::Heading {
        f.heading = heading(t);
    }
    f
}

fn roman(s: &str) -> bool {
    s.chars()
        .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | 'M' | 'D'))
}

fn heading(t: &Text) -> Option<Heading> {
    let words: Vec<(usize, usize)> = t
        .toks
        .iter()
        .filter(|k| k.kind == Tk::Word)
        .map(|k| (k.start, k.end))
        .collect();
    if words.is_empty() {
        return None;
    }
    let start = t
        .toks
        .iter()
        .find(|k| !matches!(k.kind, Tk::Space | Tk::Break))?
        .start;
    let end = t
        .toks
        .iter()
        .rev()
        .find(|k| !matches!(k.kind, Tk::Space | Tk::Break))?
        .end;
    let text = t.slice(start, end);
    let after_colon = |ws: usize| -> bool {
        let before: String = t.chars[start..ws].iter().collect();
        before.trim_end().ends_with(':')
    };
    let mut apa = t.chars.clone();
    let mut headline = t.chars.clone();
    let mut sentence = t.chars.clone();
    let mut title_case = true;
    let mut sentence_case = true;
    let last = words.len() - 1;
    for (n, &(a, b)) in words.iter().enumerate() {
        let w: String = t.slice(a, b);
        let special = w.chars().skip(1).any(char::is_uppercase)
            || w.chars().filter(|c| c.is_alphabetic()).count() <= 1 && w.chars().all(char::is_uppercase);
        if special {
            continue;
        }
        let lw = w.to_lowercase();
        let edge = n == 0 || n == last || after_colon(a);
        // Each part of a hyphenated word is treated as a word.
        let mut offset = a;
        for part in lw.split('-') {
            let len = part.chars().count();
            let first_part = offset == a;
            let short_minor = MINOR_WORDS_SHORT.contains(&part);
            let long_prep = PREPOSITIONS_LONG.contains(&part);
            let cap = |v: &mut Vec<char>, up: bool| {
                if let Some(c) = v.get_mut(offset) {
                    *c = if up {
                        c.to_uppercase().next().unwrap_or(*c)
                    } else {
                        c.to_lowercase().next().unwrap_or(*c)
                    };
                }
            };
            let apa_up = edge && first_part || !short_minor;
            let head_up = edge && first_part || !(short_minor || long_prep);
            cap(&mut apa, apa_up);
            cap(&mut headline, head_up);
            let is_up = t.chars.get(offset).is_some_and(|c| c.is_uppercase());
            if head_up != is_up && apa_up != is_up {
                title_case = false;
            }
            if !(n == 0 && first_part) && is_up {
                sentence_case = false;
            }
            if n == 0 && first_part {
                cap(&mut sentence, true);
            } else if !is_proper_like(&w) {
                cap(&mut sentence, false);
            }
            offset += len + 1;
        }
    }
    // A one-word heading is both.
    let slice = |v: &Vec<char>| v[start..end].iter().collect::<String>();
    Some(Heading {
        text,
        start,
        end,
        title_case,
        sentence_case,
        apa: slice(&apa),
        headline: slice(&headline),
        sentence: slice(&sentence),
    })
}

fn is_proper_like(w: &str) -> bool {
    // Words that stay capitalised in sentence case: I, and words written in capitals.
    w == "I" || w.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase) && w.chars().count() > 1
}

pub struct Seg<'a> {
    pub kind: K,
    pub facts: &'a Facts,
    pub text: &'a Text,
}

/// The variety of English the paper shows, if it shows one.
pub fn resolve_dialect(chosen: WritingDialect, segs: &[Seg<'_>]) -> WritingDialect {
    if chosen != WritingDialect::Auto {
        return chosen;
    }
    let (mut uk, mut us) = (0, 0);
    for s in segs {
        for d in &s.facts.dialect_words {
            if d.uk {
                uk += 1
            } else {
                us += 1
            }
        }
    }
    match uk.cmp(&us) {
        std::cmp::Ordering::Greater => WritingDialect::Uk,
        std::cmp::Ordering::Less => WritingDialect::Us,
        std::cmp::Ordering::Equal => WritingDialect::Auto,
    }
}

/// Paper-wide issues, per passage index.
pub fn run(
    segs: &[Seg<'_>],
    style: DocumentStyle,
    chosen: WritingDialect,
    resolved: WritingDialect,
) -> Vec<Vec<Found>> {
    let mut out: Vec<Vec<Found>> = vec![Vec::new(); segs.len()];
    let push = |out: &mut Vec<Vec<Found>>,
                i: usize,
                rule: &str,
                a: usize,
                b: usize,
                msg: String,
                sugs: Vec<String>| {
        out[i].push(Found {
            start: a,
            end: b,
            rule: rule.into(),
            message: msg,
            suggestions: sugs,
            ..Default::default()
        });
    };

    // One variety of English.
    for (i, s) in segs.iter().enumerate() {
        for d in &s.facts.dialect_words {
            let other = match resolved {
                WritingDialect::Us => d.uk,
                WritingDialect::Uk => !d.uk,
                WritingDialect::Auto => false,
            };
            if other {
                let (rule, msg) = if chosen == WritingDialect::Auto {
                    (
                        "dialect_mix",
                        format!(
                            "\"{}\" is {} spelling; most of this paper uses {} spelling.",
                            d.word,
                            if d.uk { "UK" } else { "US" },
                            if d.uk { "US" } else { "UK" }
                        ),
                    )
                } else {
                    (
                        "dialect_spelling",
                        format!(
                            "\"{}\" is {} spelling; this paper is set to {} English.",
                            d.word,
                            if d.uk { "UK" } else { "US" },
                            if d.uk { "US" } else { "UK" }
                        ),
                    )
                };
                push(
                    &mut out,
                    i,
                    rule,
                    d.start,
                    d.end,
                    msg,
                    d.counterpart.iter().cloned().collect(),
                );
            }
        }
    }

    // US punctuation with quotations.
    if resolved == WritingDialect::Us {
        for (i, s) in segs.iter().enumerate() {
            for (a, b, fix) in &s.facts.quote_punct {
                push(
                    &mut out,
                    i,
                    "quote_punct",
                    *a,
                    *b,
                    "In US English the full stop or comma goes inside the closing quotation mark.".into(),
                    vec![fix.clone()],
                );
            }
        }
    }

    // One way of writing each compound term.
    compounds(segs, &mut out);

    // Abbreviations defined at first use (headings neither define nor count as first use).
    let mut defined: HashSet<String> = HashSet::new();
    let mut flagged: HashSet<String> = HashSet::new();
    for (i, s) in segs.iter().enumerate() {
        if s.kind == K::Heading || s.kind == K::Blockquote {
            continue;
        }
        for a in &s.facts.acronyms {
            if a.defined {
                defined.insert(a.base.clone());
            } else if !defined.contains(&a.base) && flagged.insert(a.base.clone()) {
                push(
                    &mut out,
                    i,
                    "abbreviation",
                    a.start,
                    a.end,
                    format!("\"{}\" is used here before it is defined.", a.base),
                    vec![],
                );
            }
        }
    }

    // % and percent; 1,500 and 1500; straight and curly quotation marks.
    minority(
        segs,
        &mut out,
        "percent_mix",
        |f| f.percents.iter().map(|&(a, b, s)| (a, b, s)).collect(),
        |sym| {
            if sym {
                (
                    "Most of this paper writes \"percent\"; this uses \"%\".".into(),
                    None,
                )
            } else {
                (
                    "Most of this paper uses \"%\"; this writes the word.".into(),
                    None,
                )
            }
        },
    );
    minority(
        segs,
        &mut out,
        "thousands_mix",
        |f| f.thousands.iter().map(|&(a, b, c)| (a, b, c)).collect(),
        |comma| {
            if comma {
                ("Most large numbers in this paper have no comma.".into(), None)
            } else {
                (
                    "Most large numbers in this paper have a thousands comma.".into(),
                    None,
                )
            }
        },
    );
    quote_marks(segs, &mut out);

    // Headings.
    headings(segs, style, &mut out);

    // Block quotations need a citation in the quotation or the sentence introducing it.
    let mut i = 0;
    while i < segs.len() {
        if segs[i].kind != K::Blockquote {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut cited = false;
        while j < segs.len() && segs[j].kind == K::Blockquote {
            cited |= segs[j].facts.cited;
            j += 1;
        }
        let lead_in = i > 0 && segs[i - 1].facts.last_sentence_cited;
        if !cited && !lead_in && segs[i].facts.len > 0 {
            let words = segs[i].text.toks.iter().filter(|k| k.kind == Tk::Word).count();
            if words >= 4 {
                let end = segs[i].text.chars.len();
                push(
                    &mut out,
                    i,
                    "blockquote_uncited",
                    0,
                    end,
                    "A block quotation with no citation.".into(),
                    vec![],
                );
            }
        }
        i = j;
    }
    out
}

fn minority(
    segs: &[Seg<'_>],
    out: &mut [Vec<Found>],
    rule: &str,
    get: impl Fn(&Facts) -> Vec<(usize, usize, bool)>,
    msg: impl Fn(bool) -> (String, Option<String>),
) {
    let all: Vec<(usize, usize, usize, bool)> = segs
        .iter()
        .enumerate()
        .flat_map(|(i, s)| get(s.facts).into_iter().map(move |(a, b, f)| (i, a, b, f)))
        .collect();
    let yes = all.iter().filter(|x| x.3).count();
    let no = all.len() - yes;
    if yes == 0 || no == 0 || yes == no {
        return;
    }
    let minority_flag = yes < no;
    for (i, a, b, f) in all {
        if f == minority_flag {
            let (m, _) = msg(f);
            out[i].push(Found {
                start: a,
                end: b,
                rule: rule.into(),
                message: m,
                suggestions: vec![],
                ..Default::default()
            });
        }
    }
}

fn quote_marks(segs: &[Seg<'_>], out: &mut [Vec<Found>]) {
    let all: Vec<(usize, usize, bool, bool)> = segs
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.facts.quote_marks.iter().map(move |&(p, st, op)| (i, p, st, op)))
        .collect();
    let straight = all.iter().filter(|x| x.2).count();
    let curly = all.len() - straight;
    if straight == 0 || curly == 0 || straight == curly {
        return;
    }
    let to_curly = straight < curly;
    for (i, p, st, op) in all {
        if st == to_curly {
            let fix = if to_curly {
                if op {
                    "\u{201C}"
                } else {
                    "\u{201D}"
                }
            } else {
                "\""
            };
            out[i].push(Found {
                start: p,
                end: p + 1,
                rule: "quote_style_mix".into(),
                message: if to_curly {
                    "Most quotation marks in this paper are curly."
                } else {
                    "Most quotation marks in this paper are straight."
                }
                .into(),
                suggestions: vec![fix.into()],
                ..Default::default()
            });
        }
    }
}

fn headings(segs: &[Seg<'_>], style: DocumentStyle, out: &mut [Vec<Found>]) {
    let hs: Vec<(usize, &Heading)> = segs
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.facts.heading.as_ref().map(|h| (i, h)))
        .collect();
    if style == DocumentStyle::Apa7 {
        for (i, h) in hs {
            if h.apa != h.text {
                out[i].push(Found {
                    start: h.start,
                    end: h.end,
                    rule: "heading_case".into(),
                    message: "APA 7 headings are in title case.".into(),
                    suggestions: vec![h.apa.clone()],
                    ..Default::default()
                });
            }
        }
        return;
    }
    // Other styles: one pattern throughout. Headings that fit both (one word) do not count.
    let title = hs
        .iter()
        .filter(|(_, h)| h.title_case && !h.sentence_case)
        .count();
    let sentence = hs
        .iter()
        .filter(|(_, h)| h.sentence_case && !h.title_case)
        .count();
    if title == 0 || sentence == 0 || title == sentence {
        return;
    }
    let want_title = title > sentence;
    for (i, h) in hs {
        if want_title && h.sentence_case && !h.title_case {
            out[i].push(Found {
                start: h.start,
                end: h.end,
                rule: "heading_case".into(),
                message: "Most headings in this paper are in title case; this one is in sentence case."
                    .into(),
                suggestions: vec![h.headline.clone()],
                ..Default::default()
            });
        } else if !want_title && h.title_case && !h.sentence_case {
            out[i].push(Found {
                start: h.start,
                end: h.end,
                rule: "heading_case".into(),
                message: "Most headings in this paper are in sentence case; this one is in title case."
                    .into(),
                suggestions: vec![h.sentence.clone()],
                ..Default::default()
            });
        }
    }
}

/// (passage, start, end, form: 0 hyphenated, 1 closed, 2 open, surface)
type Occurrence = (usize, usize, usize, u8, String);

/// well-being / wellbeing / well being: the paper's majority form wins.
fn compounds(segs: &[Seg<'_>], out: &mut [Vec<Found>]) {
    // Hyphenated words anywhere in the paper define the terms to watch.
    let mut terms: HashMap<String, Vec<String>> = HashMap::new();
    for s in segs {
        for k in &s.text.toks {
            if k.kind == Tk::Word {
                let w: String = s.text.lower[k.start..k.end].iter().collect();
                if w.contains('-') && !s.text.in_quote(k.start, k.end) {
                    let parts: Vec<String> = w.split('-').map(str::to_string).collect();
                    if parts.len() == 2 && parts.iter().all(|p| p.chars().count() >= 2) {
                        terms.entry(parts.concat()).or_insert(parts);
                    }
                }
            }
        }
    }
    if terms.is_empty() {
        return;
    }
    // Occurrences: (seg, start, end, form 0=hyphen 1=closed 2=open, surface)
    let mut occ: HashMap<String, Vec<Occurrence>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        let t = s.text;
        let words: Vec<usize> = (0..t.toks.len())
            .filter(|&j| t.toks[j].kind == Tk::Word)
            .collect();
        for (n, &j) in words.iter().enumerate() {
            let k = t.toks[j];
            if t.in_quote(k.start, k.end) {
                continue;
            }
            let w: String = t.lower[k.start..k.end].iter().collect();
            let joined = w.replace('-', "");
            if let Some(parts) = terms.get(&joined) {
                let form = if w.contains('-') { 0 } else { 1 };
                occ.entry(joined.clone()).or_default().push((
                    i,
                    k.start,
                    k.end,
                    form,
                    t.slice(k.start, k.end),
                ));
                let _ = parts;
            }
            // open form: two words separated by one space
            if let Some(&j2) = words.get(n + 1) {
                let k2 = t.toks[j2];
                if k2.start == k.end + 1 && t.chars[k.end] == ' ' {
                    let w2: String = t.lower[k2.start..k2.end].iter().collect();
                    let key = format!("{w}{w2}");
                    if let Some(parts) = terms.get(&key) {
                        if parts[0] == w && parts[1] == w2 {
                            occ.entry(key).or_default().push((
                                i,
                                k.start,
                                k2.end,
                                2,
                                t.slice(k.start, k2.end),
                            ));
                        }
                    }
                }
            }
        }
    }
    for (_key, list) in occ {
        let mut counts = [0usize; 3];
        for o in &list {
            counts[o.3 as usize] += 1;
        }
        if counts.iter().filter(|&&c| c > 0).count() < 2 {
            continue;
        }
        let best = (0..3)
            .max_by_key(|&f| (counts[f], usize::from(f == 0)))
            .unwrap_or(0) as u8;
        let Some(model) = list.iter().find(|o| o.3 == best).map(|o| o.4.to_lowercase()) else {
            continue;
        };
        for (i, a, b, f, surface) in list {
            if f != best {
                out[i].push(Found {
                    start: a,
                    end: b,
                    rule: "hyphen_mix".into(),
                    message: format!("\"{surface}\" is written \"{model}\" elsewhere in this paper."),
                    suggestions: vec![match_case(&surface, &model)],
                    ..Default::default()
                });
            }
        }
    }
}
