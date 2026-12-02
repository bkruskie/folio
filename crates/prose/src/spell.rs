//! Spelling: Folio's own word list (SCOWL with WordNet parts of speech, see `lexicon`), or
//! Harper's curated dictionary when the Harper engine is chosen; plus the project's own words,
//! word-formation rules (prefixes, suffixes, possessives) and US/UK variants.

use std::collections::HashSet;

use crate::lexicon::{self, tag, Lexicon};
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

/// What spelling needs from a dictionary.
pub trait Dict: Sync {
    fn contains(&self, w: &str) -> bool;
    /// Some(true) for British-only words, Some(false) for American-only, None otherwise.
    fn variety(&self, w: &str) -> Option<bool>;
    /// Whether `w` is a word of the given variety (true = British).
    fn is_variety(&self, w: &str, uk: bool) -> bool;
    fn suggest(&self, w: &str, max: usize) -> Vec<String>;
}

/// Folio's own dictionary.
pub struct Own(pub &'static Lexicon);

impl Own {
    pub fn get() -> Own {
        Own(lexicon::get())
    }
}

const PREFIXES: &[&str] = &[
    "re", "un", "non", "pre", "post", "anti", "inter", "intra", "multi", "sub", "super", "over", "under",
    "counter", "co", "semi", "socio", "neuro", "micro", "macro", "meta", "pseudo", "quasi", "mis", "hyper",
    "hypo", "mid", "trans", "bio", "eco", "geo", "psycho", "cyber", "de", "dis", "out", "cross", "auto",
];

impl Own {
    fn base_known(&self, w: &str) -> bool {
        if self.0.lookup(w).is_some() {
            return true;
        }
        let lw = w.to_lowercase();
        if crate::lists::CONTRACTIONS.iter().any(|(c, _)| *c == lw) {
            return true;
        }
        false
    }

    /// Word formation the list does not spell out: a known word with a common prefix
    /// ("reanalyse", "nonlinear"), or with "-ly", "-ness", "-less", "-like" on a known word.
    fn formed(&self, w: &str) -> bool {
        let lw = w.to_lowercase();
        for p in PREFIXES {
            if let Some(rest) = lw.strip_prefix(p) {
                // "un" makes adjectives and participles ("unweighted"), "re" and "mis" verbs
                // ("reanalysed"); others attach to any content word ("nonlinear").
                let need = match *p {
                    "un" => tag::ADJ | tag::PART | tag::ING | tag::ADV,
                    "re" | "mis" | "de" | "dis" => tag::VERBAL,
                    _ => tag::VERBAL | tag::NOMINAL | tag::ADJ,
                };
                if rest.chars().count() >= 4 && self.0.exact(rest).is_some_and(|e| e.has(need)) {
                    return true;
                }
            }
        }
        for (suf, need) in [
            ("ly", tag::ADJ),
            ("ness", tag::ADJ),
            ("less", tag::NOMINAL),
            ("like", tag::NOMINAL),
        ] {
            if let Some(stem) = lw.strip_suffix(suf) {
                if stem.chars().count() >= 3 && self.0.exact(stem).is_some_and(|e| e.has(need)) {
                    return true;
                }
            }
        }
        false
    }
}

impl Dict for Own {
    fn contains(&self, w: &str) -> bool {
        self.base_known(w) || self.formed(w)
    }
    fn variety(&self, w: &str) -> Option<bool> {
        let e = self.0.lookup(w)?;
        match (e.has(tag::US), e.has(tag::UK)) {
            (true, false) => Some(false),
            (false, true) => Some(true),
            _ => None,
        }
    }
    fn is_variety(&self, w: &str, uk: bool) -> bool {
        self.0
            .lookup(w)
            .is_some_and(|e| if uk { !e.has(tag::US) } else { !e.has(tag::UK) })
    }
    fn suggest(&self, w: &str, max: usize) -> Vec<String> {
        let lw = w.to_lowercase();
        let mut out = Vec::new();
        if let Some((past, _)) = crate::grammar::overregular(&lw) {
            out.push(past.to_string());
        }
        if let Some(c) = self.0.capitalised(&lw) {
            out.push(c.to_string());
        }
        for s in self.0.suggest(&lw, None, max + 2) {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out.truncate(max);
        out
    }
}

#[cfg(feature = "harper")]
pub mod harper {
    use harper_core::spell::{suggest_correct_spelling_str, Dictionary, FstDictionary};
    use harper_core::Dialect;
    use std::sync::Arc;

    /// Harper's curated dictionary (Apache-2.0).
    pub struct HarperDict(pub Arc<FstDictionary>);

    impl super::Dict for HarperDict {
        fn contains(&self, w: &str) -> bool {
            self.0.contains_word_str(w) || self.0.contains_word_str(&w.to_lowercase())
        }
        fn variety(&self, w: &str) -> Option<bool> {
            let m = self.0.get_word_metadata_str(w)?;
            let us = m.dialects.is_dialect_enabled(Dialect::American);
            let gb = m.dialects.is_dialect_enabled(Dialect::British);
            (us != gb).then_some(gb)
        }
        fn is_variety(&self, w: &str, uk: bool) -> bool {
            let want = if uk { Dialect::British } else { Dialect::American };
            self.0
                .get_word_metadata_str(w)
                .is_some_and(|m| m.dialects.is_dialect_enabled(want))
        }
        fn suggest(&self, w: &str, max: usize) -> Vec<String> {
            suggest_correct_spelling_str(w.to_lowercase(), max * 2, 2, &self.0)
                .into_iter()
                .take(max * 2)
                .collect()
        }
    }
}

pub fn normal(w: &str) -> String {
    w.replace('\u{2019}', "'")
}

fn known(dict: &dyn Dict, words: &HashSet<String>, w: &str) -> bool {
    let lw = w.to_lowercase();
    words.contains(&lw) || dict.contains(w)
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
    dict: &dyn Dict,
    words: &HashSet<String>,
    out: &mut Vec<Found>,
    dialect_words: &mut Vec<DialectWord>,
) {
    for k in t.toks.iter() {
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
        // A word joined to code-like text ("income_log", "lm(") is not prose.
        if t.chars.get(k.end).is_some_and(|c| *c == '_' || *c == '(')
            || (k.start > 0 && t.chars[k.start - 1] == '_')
        {
            continue;
        }
        // Command-line options ("--oneline") are not prose.
        if k.start >= 2
            && t.chars[k.start - 1] == '-'
            && (t.chars[k.start - 2] == '-' || t.chars[k.start - 2] == ' ')
        {
            continue;
        }
        // An over-regularised verb ("writed") is reported by the verb-form rule.
        if crate::grammar::overregular(&raw.to_lowercase()).is_some() {
            continue;
        }
        let w = base(&raw);
        // One- and two-letter words (variables, units, initials) are not checked.
        if w.chars().count() <= 2 {
            continue;
        }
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
        report(t, dict, k.start, k.start + w.chars().count(), w, out);
    }
}

fn report(t: &Text, dict: &dyn Dict, a: usize, b: usize, w: &str, out: &mut Vec<Found>) {
    let mut sugs: Vec<String> = Vec::new();
    for s in dict.suggest(w, 3) {
        let s = if s.chars().next().is_some_and(char::is_uppercase) {
            s
        } else {
            match_case(w, &s)
        };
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
    ("ises", "izes"),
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
    ("licence", "license"),
];

fn counterpart(dict: &dyn Dict, w: &str, uk: bool) -> Option<String> {
    let lw = w.to_lowercase();
    for (gb, us) in PAIRS {
        let (from, to) = if uk { (gb, us) } else { (us, gb) };
        if let Some(pos) = lw.rfind(from) {
            let cand = format!("{}{}{}", &lw[..pos], to, &lw[pos + from.len()..]);
            if dict.contains(&cand) && dict.is_variety(&cand, !uk) {
                return Some(match_case(w, &cand));
            }
        }
    }
    None
}

fn dialect_of(t: &Text, dict: &dyn Dict, a: usize, b: usize, w: &str, out: &mut Vec<DialectWord>) {
    if t.in_quote(a, b) {
        return;
    }
    let Some(uk) = dict.variety(w) else {
        return;
    };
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
