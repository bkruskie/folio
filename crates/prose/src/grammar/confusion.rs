//! Real-word errors from context statistics (ADR-0050 §11): a word of a confusion set (from/form,
//! were/where, of/off, then/than…) that the words around it fit much worse than another word of
//! its set. The counts (`data/confusion.tsv`, built by `data/build_confusion.py`) are how often
//! each word follows and precedes each of the 1,500 commonest words (or a word class) in
//! permissively licensed prose; the score is naive Bayes over the two words on each side.
//!
//! Conservative by design: the other word must have been seen in this context, the written one
//! must not have been, and the difference must be large. A finding is "worth a look" unless the
//! difference is very large. The statistics are small (about 430,000 words), so rare words of a
//! set are never suggested.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use super::S;
use crate::lexicon::tag as L;
use crate::rules::{match_case, Ctx};
use crate::tagger::Tag;

const DATA: &str = include_str!("../../data/confusion.tsv");

/// Smoothing (add-α over about `K` context values) and feature weights.
const ALPHA: f64 = 0.5;
const K: f64 = 300.0;
const W_NEAR: f64 = 1.0;
const W_FAR: f64 = 0.5;
/// A suggested word must have been seen at least this often.
const MIN_SEEN: u32 = 30;
/// Log-odds needed: "worth a look", and shown as a problem.
const MAYBE: f64 = 4.5;
const SURE: f64 = 9.0;

struct Model {
    /// Singular nouns: (times seen ending a noun phrase, times without a determiner).
    bare: HashMap<String, (u32, u32)>,
    alts: HashMap<String, Vec<String>>,
    vocab: HashSet<String>,
    total: HashMap<String, u32>,
    counts: HashMap<String, HashMap<String, u32>>,
}

static MODEL: OnceLock<Model> = OnceLock::new();

fn model() -> &'static Model {
    MODEL.get_or_init(|| {
        let mut m = Model {
            bare: HashMap::new(),
            alts: HashMap::new(),
            vocab: HashSet::new(),
            total: HashMap::new(),
            counts: HashMap::new(),
        };
        for line in DATA.lines() {
            if line.starts_with('#') {
                continue;
            }
            let p: Vec<&str> = line.split('\t').collect();
            match p.as_slice() {
                ["set", words] => {
                    let ws: Vec<&str> = words.split(' ').collect();
                    for w in &ws {
                        let e = m.alts.entry((*w).to_string()).or_default();
                        for o in &ws {
                            if o != w && !e.iter().any(|x| x == o) {
                                e.push((*o).to_string());
                            }
                        }
                    }
                }
                ["vocab", words] => m.vocab = words.split(' ').map(str::to_string).collect(),
                ["bare", w, n, b] => {
                    m.bare
                        .insert((*w).to_string(), (n.parse().unwrap_or(0), b.parse().unwrap_or(0)));
                }
                ["word", w, n] => {
                    m.total.insert((*w).to_string(), n.parse().unwrap_or(0));
                }
                [w, k, n] => {
                    m.counts
                        .entry((*w).to_string())
                        .or_default()
                        .insert((*k).to_string(), n.parse().unwrap_or(0));
                }
                _ => {}
            }
        }
        m
    })
}

/// The class of a word outside the vocabulary (the same mapping as `build_confusion.py`).
fn class(s: &S<'_>, w: &str) -> &'static str {
    let Some(c) = w.chars().next() else {
        return "<SYM>";
    };
    if c.is_ascii_digit() {
        return "<NUM>";
    }
    if !c.is_alphabetic() {
        return "<SYM>";
    }
    let b = s.lex.bits_lower(w);
    if b & L::PLURAL != 0 && b & L::NOUN == 0 {
        "<PL>"
    } else if b & L::NOUN != 0 && b & (L::VERB | L::VERB_S) != 0 {
        "<NV>"
    } else if b & L::NOUN != 0 {
        "<N>"
    } else if b & L::ING != 0 {
        "<ING>"
    } else if b & (L::PAST | L::PART) != 0 {
        "<ED>"
    } else if b & L::VERB_S != 0 {
        "<Z>"
    } else if b & L::VERB != 0 {
        "<V>"
    } else if b & L::ADJ != 0 {
        "<J>"
    } else if b & L::ADV != 0 {
        "<R>"
    } else {
        "<UNK>"
    }
}

fn norm(w: &str) -> String {
    w.replace('\u{2019}', "'")
}

/// The context value of the token at `i` (which may lie outside the sentence).
fn ctx(s: &S<'_>, m: &Model, i: isize) -> String {
    if i < 0 {
        return "<S>".into();
    }
    let i = i as usize;
    if i >= s.len() {
        return "</S>".into();
    }
    if i > 0 && s.word(i) && s.surface(i).chars().next().is_some_and(char::is_uppercase) {
        return "<CAP>".into();
    }
    let w = norm(s.w(i));
    if m.vocab.contains(&w) {
        w
    } else {
        class(s, &w).into()
    }
}

fn score(m: &Model, x: &str, feats: &[(&str, String, f64)]) -> f64 {
    let n = f64::from(*m.total.get(x).unwrap_or(&0));
    let c = m.counts.get(x);
    let mut sc = (n + 1.0).ln();
    for (k, v, wt) in feats {
        let key = format!("{k}={v}");
        let k = f64::from(c.and_then(|c| c.get(&key)).copied().unwrap_or(0));
        sc += wt * ((k + ALPHA) / (n + ALPHA * K)).ln();
    }
    sc
}

fn seen(m: &Model, x: &str, k: &str, v: &str) -> u32 {
    m.counts
        .get(x)
        .and_then(|c| c.get(&format!("{k}={v}")))
        .copied()
        .unwrap_or(0)
}

/// The rule a pair belongs to (so the explanation fits).
fn rule_for(a: &str, b: &str) -> &'static str {
    let pair = |x: &[&str]| x.contains(&a) && x.contains(&b);
    if pair(&["its", "it's"]) {
        "its_its"
    } else if pair(&["your", "you're"]) {
        "your_youre"
    } else if pair(&["their", "there"]) {
        "there_their"
    } else if pair(&["then", "than"]) {
        "then_than"
    } else if pair(&["affect", "effect", "affects", "effects"]) {
        "affect_effect"
    } else {
        "confusable"
    }
}

pub(super) fn run(cx: &mut Ctx<'_>, s: &S<'_>) {
    let m = model();
    for i in 0..s.len() {
        if !s.word(i) {
            continue;
        }
        let w = norm(s.w(i));
        let Some(alts) = m.alts.get(&w) else { continue };
        // A capitalised word inside a sentence is a name or a title ("Lead", "Witch").
        if i > 0 && s.surface(i).chars().next().is_some_and(char::is_uppercase) {
            continue;
        }
        let ii = i as isize;
        let feats = [
            ("L1", ctx(s, m, ii - 1), W_NEAR),
            ("R1", ctx(s, m, ii + 1), W_NEAR),
            ("L2", ctx(s, m, ii - 2), W_FAR),
            ("R2", ctx(s, m, ii + 2), W_FAR),
        ];
        let base = score(m, &w, &feats);
        let mut best: Option<(f64, &str)> = None;
        for a in alts {
            if m.total.get(a).copied().unwrap_or(0) < MIN_SEEN || !allowed(s, i, &w, a) {
                continue;
            }
            // The other word was seen next to these words; the written one was not.
            let a_seen = seen(m, a, "L1", &feats[0].1) + seen(m, a, "R1", &feats[1].1);
            let w_seen = seen(m, &w, "L1", &feats[0].1).min(seen(m, &w, "R1", &feats[1].1));
            if a_seen == 0 || w_seen > 0 {
                continue;
            }
            let d = score(m, a, &feats) - base;
            if d >= MAYBE && best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, a.as_str()));
            }
        }
        let Some((d, a)) = best else { continue };
        let (x, y) = s.span(i);
        let sur = s.surface(i);
        let msg = format!(
            "\"{sur}\" may be a slip for \"{a}\": in writing like this, the words around it almost always go with \"{a}\"."
        );
        let sug = vec![match_case(&sur, a)];
        let rule = rule_for(&w, a);
        if d >= SURE {
            cx.push(rule, x, y, msg, sug);
        } else {
            cx.push_maybe(rule, x, y, msg, sug);
        }
    }
}

/// Pairs that the statistics cannot tell apart in some positions.
fn allowed(s: &S<'_>, i: usize, w: &str, a: &str) -> bool {
    let next_nounish = s.word(i + 1)
        && (s.bits(i + 1) & L::NOMINAL != 0 || matches!(s.tag(i + 1), Tag::Noun | Tag::Plural | Tag::Adj));
    let next_verbish = matches!(
        s.tag(i + 1),
        Tag::Ing | Tag::Part | Tag::Past | Tag::Adv | Tag::Adj
    ) || (s.word(i + 1)
        && s.bits(i + 1) & (L::ING | L::PART | L::ADJ | L::ADV) != 0
        && s.bits(i + 1) & L::NOMINAL == 0);
    match (w, a) {
        // "an" only before a vowel sound, "a…" never here.
        (_, "an") => s.word(i + 1) && crate::sound::vowel_sound(&s.surface(i + 1)).unwrap_or(false),
        ("an", _) => true,
        // "if those snakes looked identical": "if" opens a clause too often to be read as "of".
        ("if", _) => false,
        // "it's robust", "you're saying": a contraction before an adjective or a verb is right.
        ("it's", "its") | ("you're", "your") => {
            !next_verbish && next_nounish && !s.is(i + 1, &["a", "an", "the"])
        }
        // "that our regulatory system": a possessive before a noun phrase.
        ("our" | "your" | "their" | "its", _) => !next_nounish,
        // "too many", "too late"
        ("too", "to") => {
            !matches!(s.tag(i + 1), Tag::Adj | Tag::Adv)
                && !s.is(
                    i + 1,
                    &[
                        "many", "much", "few", "little", "late", "early", "far", "often", "long",
                    ],
                )
        }
        // "lay off workers", "off road": a particle after a verb.
        ("off", "of") => {
            !(i > 0
                && matches!(
                    s.tag(i - 1),
                    Tag::Verb | Tag::VerbS | Tag::Past | Tag::Part | Tag::Ing
                ))
        }
        _ => true,
    }
}

/// Words after which a singular countable noun phrase needs an article.
const ARTICLE_CONTEXT: &[&str] = &[
    "as", "with", "is", "was", "become", "became", "becomes", "for", "into", "provide", "provides",
    "provided", "create", "creates", "created", "has", "had", "of", "by", "in", "on", "from", "without",
    "like", "than", "use", "uses", "used", "include", "includes", "included",
];
/// "a kind of outlier": no article after these.
const KIND_OF: &[&str] = &[
    "kind", "kinds", "type", "types", "sort", "sorts", "form", "forms", "variety", "class", "category",
    "genre", "species", "brand", "model", "version", "lack", "sense", "piece", "part", "rest", "matter",
    "question", "means", "mode", "manner",
];

/// A singular countable noun with no article ("the value is outlier", "as way of"): the noun
/// must nearly always have "a", "an" or "the" in the statistics (seen at least 5 times, without
/// one in at most 1 of 8), and the phrase must end after it.
pub(super) fn missing_article(cx: &mut Ctx<'_>, s: &S<'_>) {
    let m = model();
    for c in 0..s.len() {
        if !s.is(c, ARTICLE_CONTEXT) {
            continue;
        }
        if s.is(c, &["of"]) && c > 0 && s.is(c - 1, KIND_OF) {
            continue;
        }
        if s.is(c, &["is", "was"]) && c > 0 && s.is(c - 1, &["there", "here", "what", "which", "who"]) {
            continue;
        }
        let first = c + 1;
        let mut n = first;
        while s.word(n) && s.tag(n) == Tag::Adj && s.bits(n) & (L::NOMINAL | L::VERBAL) == 0 && n < first + 3
        {
            n += 1;
        }
        if !s.word(n) || !matches!(s.tag(n), Tag::Noun) {
            continue;
        }
        let w = s.w(n);
        let b = s.bits(n);
        if !s.surface(n).chars().next().is_some_and(char::is_lowercase)
            || b & L::NOUN == 0
            || b & (L::PLURAL | L::VERBAL | L::ADJ | L::ADV) != 0
            || super::MASS.contains(&w)
            || super::mass_like(w)
            || super::NOT_MISSING_ARTICLE.contains(&w)
            || w.contains(['-', '\'', '\u{2019}'])
        {
            continue;
        }
        let Some(&(total, bare)) = m.bare.get(w) else {
            continue;
        };
        if total < 5 || bare * 8 > total {
            continue;
        }
        let nx = n + 1;
        let ends = (s.punct(nx) && !s.is(nx, &["-", "'", "\u{2019}", "/"]))
            || s.is(
                nx,
                &[
                    "of", "for", "that", "which", "who", "to", "in", "with", "on", "at", "from", "by", "as",
                    "because", "when", "where", "than",
                ],
            );
        if !ends {
            continue;
        }
        let (a, _) = s.span(first);
        let (_, e) = s.span(n);
        let phrase = s.t.slice(a, e);
        let art = if crate::sound::vowel_sound(&phrase).unwrap_or(false) {
            "an"
        } else {
            "a"
        };
        let msg = format!(
            "A singular countable noun such as \"{}\" usually needs \"a\", \"an\" or \"the\" (or \"this\", \"their\"…) before it.",
            s.surface(n)
        );
        let sugs = vec![format!("{art} {phrase}"), format!("the {phrase}")];
        // Always "worth a look": many nouns are also used as uncountable ("all communication
        // is language").
        let _ = bare;
        cx.push_maybe("article", a, e, msg, sugs);
    }
}
