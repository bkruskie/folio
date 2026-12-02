//! Spelling against Harper's curated English dictionary (Apache-2.0, bundled in the binary), the
//! project's own words, and US/UK variants.

use std::collections::HashSet;

use harper_core::spell::{suggest_correct_spelling_str, Dictionary, FstDictionary};
use harper_core::Dialect;

use crate::rules::match_case;
use crate::text::{Text, Tk};
use crate::Found;

/// A word that belongs to one variety of English only.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialectWord {
    pub start: usize,
    pub end: usize,
    pub word: String,
    pub uk: bool,
    pub counterpart: Option<String>,
}

pub fn normal(w: &str) -> String {
    w.replace('\u{2019}', "'")
}

fn known(dict: &FstDictionary, words: &HashSet<String>, w: &str) -> bool {
    let lw = w.to_lowercase();
    words.contains(&lw) || dict.contains_word_str(w) || dict.contains_word_str(&lw)
}

/// Strip a possessive ending.
fn base(w: &str) -> &str {
    if let Some(b) = w.strip_suffix("'s") {
        b
    } else if w.ends_with("s'") {
        &w[..w.len() - 1]
    } else {
        w
    }
}

pub fn check(
    t: &Text,
    dict: &FstDictionary,
    words: &HashSet<String>,
    out: &mut Vec<Found>,
    dialect_words: &mut Vec<DialectWord>,
) {
    for (i, k) in t.toks.iter().enumerate() {
        if k.kind != Tk::Word {
            continue;
        }
        let raw = normal(&t.slice(k.start, k.end));
        if raw.chars().any(|c| c.is_ascii_digit()) {
            continue;
        }
        let letters: Vec<char> = raw.chars().filter(|c| c.is_alphabetic()).collect();
        // Acronyms and forms like "iPhone" or "McDonald" are not checked.
        if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
            continue;
        }
        if letters.iter().skip(1).any(|c| c.is_uppercase()) && !letters.iter().all(|c| c.is_uppercase()) {
            continue;
        }
        // A word right after a dot without a space (a file name, "e.g") is not a word to check.
        if k.start > 0 && t.chars[k.start - 1] == '.' {
            continue;
        }
        let w = base(&raw);
        if known(dict, words, w) || known(dict, words, &raw) {
            dialect_of(t, dict, k.start, k.end, w, dialect_words);
            continue;
        }
        // Hyphenated words: each part on its own.
        if w.contains('-') {
            let mut offset = k.start;
            for part in w.split('-') {
                let len = part.chars().count();
                if !part.is_empty() && !known(dict, words, part) && !part.chars().all(|c| c.is_uppercase()) {
                    report(t, dict, offset, offset + len, part, out);
                }
                offset += len + 1;
            }
            continue;
        }
        let _ = i;
        report(t, dict, k.start, k.start + w.chars().count(), w, out);
    }
}

fn report(t: &Text, dict: &FstDictionary, a: usize, b: usize, w: &str, out: &mut Vec<Found>) {
    let mut sugs: Vec<String> = Vec::new();
    for s in suggest_correct_spelling_str(w.to_lowercase(), 6, 2, dict) {
        let s = match_case(w, &s);
        if !sugs.contains(&s) && s != w {
            sugs.push(s);
        }
        if sugs.len() == 3 {
            break;
        }
    }
    let capital = w.chars().next().is_some_and(char::is_uppercase) && !t.starts_sentence_at(a);
    let message = if capital {
        format!("Folio does not know \"{w}\". If it is a name, add it to the project's dictionary.")
    } else {
        format!("\"{w}\" is not in Folio's dictionary.")
    };
    out.push(Found {
        start: a,
        end: b,
        rule: "spelling".into(),
        message,
        suggestions: sugs,
        ..Default::default()
    });
}

const PAIRS: &[(&str, &str)] = &[
    ("our", "or"),
    ("isation", "ization"),
    ("ise", "ize"),
    ("ising", "izing"),
    ("ised", "ized"),
    ("yse", "yze"),
    ("ysed", "yzed"),
    ("ysing", "yzing"),
    ("tre", "ter"),
    ("ence", "ense"),
    ("lled", "led"),
    ("lling", "ling"),
    ("ller", "ler"),
    ("ogue", "og"),
    ("grey", "gray"),
    ("programme", "program"),
    ("aluminium", "aluminum"),
    ("ae", "e"),
    ("oe", "e"),
    ("judgement", "judgment"),
    ("ageing", "aging"),
    ("cheque", "check"),
    ("tyre", "tire"),
    ("mould", "mold"),
    ("plough", "plow"),
    ("sceptic", "skeptic"),
    ("enrol", "enroll"),
    ("fulfil", "fulfill"),
];

fn counterpart(dict: &FstDictionary, w: &str, uk: bool) -> Option<String> {
    let lw = w.to_lowercase();
    let want = if uk { Dialect::American } else { Dialect::British };
    for (gb, us) in PAIRS {
        let (from, to) = if uk { (gb, us) } else { (us, gb) };
        if let Some(pos) = lw.rfind(from) {
            let cand = format!("{}{}{}", &lw[..pos], to, &lw[pos + from.len()..]);
            if let Some(m) = dict.get_word_metadata_str(&cand) {
                if m.dialects.is_dialect_enabled(want) {
                    return Some(match_case(w, &cand));
                }
            }
        }
    }
    None
}

fn dialect_of(t: &Text, dict: &FstDictionary, a: usize, b: usize, w: &str, out: &mut Vec<DialectWord>) {
    if t.in_quote(a, b) {
        return;
    }
    let Some(m) = dict.get_word_metadata_str(w) else {
        return;
    };
    let us = m.dialects.is_dialect_enabled(Dialect::American);
    let gb = m.dialects.is_dialect_enabled(Dialect::British);
    if us == gb {
        return;
    }
    let uk = gb;
    // Only words with a known counterpart count: a word used in one country only (a place, an
    // institution) is not a spelling choice.
    if let Some(c) = counterpart(dict, w, uk) {
        out.push(DialectWord {
            start: a,
            end: a + w.chars().count().min(b - a),
            word: w.to_string(),
            uk,
            counterpart: Some(c),
        });
    }
}
