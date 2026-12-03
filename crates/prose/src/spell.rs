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
    /// Two known words written as one ("lifecycle"): reported as worth a look, not as a slip.
    fn joined(&self, _w: &str) -> bool {
        false
    }
    /// How common a word is (0–99); a dictionary that does not know says 50.
    fn freq(&self, _w: &str) -> u8 {
        50
    }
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
        crate::lists::CONTRACTIONS.iter().any(|(c, _)| *c == lw)
    }

    /// Word formation the list does not spell out: a known word with a common prefix
    /// ("reanalyse", "nonlinear"), or with "-ly", "-ness", "-less", "-like" on a known word;
    /// regular inflections of a listed noun or verb that the list leaves out ("mitigations",
    /// "decrypts"); agent nouns ("verifier", "authenticator"); "-ize" words ("componentize");
    /// and closed compounds of two common content words ("lifecycle", "timeframe").
    fn formed(&self, w: &str) -> bool {
        let lw = w.to_lowercase();
        for p in PREFIXES {
            if let Some(rest) = lw.strip_prefix(p) {
                // "un" makes adjectives and participles ("unweighted"), "re" and "mis" verbs
                // ("reanalysed") and their nouns ("reauthentication"); others attach to any
                // content word ("nonlinear").
                let need = match *p {
                    "un" => tag::ADJ | tag::PART | tag::ING | tag::ADV,
                    "re" | "mis" | "de" | "dis" => tag::VERBAL,
                    _ => tag::VERBAL | tag::NOMINAL | tag::ADJ,
                };
                let action_noun = matches!(*p, "re" | "mis" | "de" | "dis")
                    && ["tion", "tions", "ment", "ments", "sion", "sions"]
                        .iter()
                        .any(|e| rest.ends_with(e));
                // A regular form of a listed verb after a verb prefix ("reauthenticates").
                let verb_form = need & tag::VERB != 0
                    && Self::stems(rest, &["ies", "es", "s", "ied", "ed", "ing"])
                        .into_iter()
                        .any(|st| self.has(&st, tag::VERB) && lexicon::irregular(&st).is_none());
                if rest.chars().count() >= 4
                    && (self.0.exact(rest).is_some_and(|e| e.has(need))
                        || (action_noun && self.0.exact(rest).is_some_and(|e| e.has(tag::NOMINAL)))
                        || verb_form)
                {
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
        self.inflected(&lw) || self.agent(&lw) || self.ize(&lw) || self.variant(&lw)
    }

    /// "protestor(s)" beside a listed "protester(s)"; "nativism", "utopian", "isolationist":
    /// -ism, -ist, -ian on a listed noun or adjective.
    fn variant(&self, lw: &str) -> bool {
        for (or, er) in [("ors", "ers"), ("or", "er")] {
            if let Some(stem) = lw.strip_suffix(or) {
                if stem.chars().count() >= 4 && self.0.exact(&format!("{stem}{er}")).is_some() {
                    return true;
                }
            }
        }
        for suf in ["isms", "ism", "ists", "ist", "ians", "ian", "n"] {
            if let Some(stem) = lw.strip_suffix(suf) {
                let n = stem.chars().count();
                if n < 4 || (suf == "n" && (n < 5 || !stem.ends_with('a'))) {
                    continue;
                }
                if [
                    stem.to_string(),
                    format!("{stem}e"),
                    format!("{stem}y"),
                    format!("{stem}a"),
                ]
                .iter()
                .any(|c| self.has(c, tag::NOMINAL | tag::ADJ))
                {
                    return true;
                }
            }
        }
        false
    }

    fn has(&self, w: &str, need: u16) -> bool {
        w.chars().count() >= 3 && self.0.exact(w).is_some_and(|e| e.has(need))
    }

    /// Stems a regular ending could have come from ("decrypts" → decrypt, "proxied" → proxy,
    /// "zeroized" → zeroize, "stopped" → stop).
    fn stems(lw: &str, endings: &[&str]) -> Vec<String> {
        let vowel = |c: char| "aeiou".contains(c);
        // consonant, vowel, consonant at the end ("stop", "plan"): such a stem doubles its last
        // letter before -ed, -ing, -er ("stopped"), so "riped" or "enroled" is not formed.
        let cvc = |c: &[char]| {
            let n = c.len();
            n >= 3 && !vowel(c[n - 1]) && !"wxy".contains(c[n - 1]) && vowel(c[n - 2]) && !vowel(c[n - 3])
        };
        let mut out = Vec::new();
        for suf in endings {
            if let Some(stem) = lw.strip_suffix(suf) {
                if stem.chars().count() < 3 {
                    continue;
                }
                let c: Vec<char> = stem.chars().collect();
                match *suf {
                    "ies" | "ied" | "ier" | "iers" => out.push(format!("{stem}y")),
                    // "es" only after s, x, z, ch, sh, o ("boxes", "echoes"), never "workes".
                    "es" => {
                        if ["s", "x", "z", "ch", "sh", "o"].iter().any(|e| stem.ends_with(e)) {
                            out.push(stem.to_string());
                        }
                    }
                    "ed" | "ing" | "er" | "ers" | "or" | "ors" => {
                        // "persuadeed" is not a form of "persuade"
                        if !(stem.ends_with('e') && matches!(*suf, "ed" | "er" | "ers")) && !cvc(&c) {
                            out.push(stem.to_string());
                        }
                        if !stem.ends_with('e') {
                            out.push(format!("{stem}e"));
                        }
                        let n = c.len();
                        if n >= 4 && c[n - 1] == c[n - 2] && cvc(&c[..n - 1]) {
                            out.push(c[..n - 1].iter().collect());
                        }
                    }
                    _ => out.push(stem.to_string()),
                }
            }
        }
        out
    }

    /// A regular plural of a listed noun, or a regular form of a listed verb. Uncountable nouns
    /// ("informations") and irregular verbs ("teached") are not formed this way.
    fn inflected(&self, lw: &str) -> bool {
        let plural = Self::stems(lw, &["ies", "es", "s"]).into_iter().any(|st| {
            self.has(&st, tag::NOUN) && !crate::grammar::MASS.contains(&st.as_str()) && !st.ends_with('s')
                || (st.ends_with("ss") || st.ends_with('x') || st.ends_with("ch") || st.ends_with("sh"))
                    && lw.ends_with("es")
                    && self.has(&st, tag::NOUN)
        });
        if plural {
            return true;
        }
        Self::stems(lw, &["ies", "es", "s", "ied", "ed", "ing"])
            .into_iter()
            .any(|st| self.has(&st, tag::VERB) && lexicon::irregular(&st).is_none())
    }

    /// Agent nouns: "verifier" (verify), "implementers", "authenticator" (authenticate).
    fn agent(&self, lw: &str) -> bool {
        Self::stems(lw, &["iers", "ier", "ers", "er", "ors", "or"])
            .into_iter()
            .any(|st| {
                st.chars().count() >= 5
                    && self.has(&st, tag::VERB)
                    && (st.ends_with("ate") || !lw.ends_with("or") && !lw.ends_with("ors"))
            })
    }

    /// "-ize"/"-ise" verbs and their nouns on a listed noun or adjective: "componentize",
    /// "nominalization", "zeroized".
    fn ize(&self, lw: &str) -> bool {
        for suf in [
            "izations", "ization", "isations", "isation", "izing", "ising", "izes", "ises", "ized", "ised",
            "ize", "ise",
        ] {
            if let Some(stem) = lw.strip_suffix(suf) {
                if stem.chars().count() >= 4
                    && (self.has(stem, tag::NOMINAL | tag::ADJ)
                        || self.has(&format!("{stem}e"), tag::NOMINAL | tag::ADJ))
                {
                    return true;
                }
            }
        }
        false
    }

    /// A closed compound of two common content words: "lifecycle", "timeframe", "roadmap",
    /// "boxplot". Not accepted outright (a slip can split into two words, "deedline"), but
    /// reported with low confidence. Joined words that are usually slips ("eachother", "alot",
    /// "highschool") are not compounds: parts that are function words never count.
    pub fn compound(&self, lw: &str) -> bool {
        const SLIPS: &[&str] = &[
            "highschool",
            "bestfriend",
            "bestfriends",
            "goodnight",
            "nevermind",
        ];
        if SLIPS.contains(&lw) || lw.chars().count() < 7 {
            return false;
        }
        let content = |p: &str| {
            p.chars().count() >= 3
                && crate::tagger::closed(p).is_none()
                && self.0.exact(p).is_some_and(|e| {
                    e.freq >= 30 && !e.has(tag::RARE) && e.has(tag::NOMINAL | tag::ADJ | tag::VERB)
                })
        };
        let cs: Vec<(usize, char)> = lw.char_indices().collect();
        (3..cs.len().saturating_sub(2)).any(|k| {
            let (a, b) = lw.split_at(cs[k].0);
            content(a) && (content(b) || self.inflected(b) && b.chars().count() >= 4)
        })
    }
}

impl Dict for Own {
    fn contains(&self, w: &str) -> bool {
        self.base_known(w) || self.formed(w)
    }
    fn joined(&self, w: &str) -> bool {
        self.compound(&w.to_lowercase())
    }
    fn freq(&self, w: &str) -> u8 {
        self.0.lookup(w).map_or(0, |e| e.freq)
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
        // Plurals of uncountable nouns ("informations") are explained by the grammar rule.
        if crate::grammar::learner::UNCOUNTABLE_PLURALS
            .iter()
            .any(|(p, _)| raw.eq_ignore_ascii_case(p))
        {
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
        // A word right after a dot without a space (a file name, "e.g") is not a word to check,
        // nor one joined to a number ("8th-grade").
        if k.start > 0 && (t.chars[k.start - 1] == '.' || t.chars[k.start - 1].is_ascii_digit()) {
            continue;
        }
        // A short abbreviation in brackets on its own ("(pdf)", "(clt)") was just defined.
        if k.start > 0
            && t.chars[k.start - 1] == '('
            && t.chars.get(k.end) == Some(&')')
            && k.end - k.start <= 5
        {
            continue;
        }
        // Particles of names ("van der Waarde", "de la Cruz") before a capitalised word.
        if matches!(
            raw.as_str(),
            "van"
                | "der"
                | "den"
                | "von"
                | "de"
                | "del"
                | "della"
                | "da"
                | "di"
                | "du"
                | "la"
                | "le"
                | "dos"
                | "das"
                | "ter"
                | "ten"
        ) && t.chars.get(k.end + 1).is_some_and(|c| c.is_uppercase())
        {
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
        // Hyphenated words: each part on its own. A name ("Kai-shek") is left alone, and a prefix
        // part ("pre-established", "co-") is a word here.
        if w.contains('-') {
            if w.chars().next().is_some_and(char::is_uppercase) {
                continue;
            }
            let mut offset = k.start;
            for part in w.split('-') {
                let len = part.chars().count();
                let prefix = PREFIXES.contains(&part.to_lowercase().as_str())
                    || matches!(part, "e" | "x" | "t" | "u" | "self");
                if !part.is_empty()
                    && !prefix
                    && !known(dict, words, part)
                    && !part.chars().all(|c| c.is_uppercase())
                {
                    report(t, dict, offset, offset + len, part, out);
                }
                offset += len + 1;
            }
            continue;
        }
        report(t, dict, k.start, k.start + w.chars().count(), w, out);
        if dict.joined(w) {
            if let Some(f) = out.last_mut() {
                f.maybe = true;
                f.message = format!(
                    "Folio knows the words in \"{w}\" but not \"{w}\" as one word. If it is a term in your field, add it to the project's dictionary."
                );
            }
        }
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
    let first_upper = w.chars().next().is_some_and(char::is_uppercase);
    let capital = first_upper && !t.starts_sentence_at(a);
    // How sure: a capitalised word mid-sentence is most likely a name; a word with no close
    // dictionary word is most likely a term, a name or a foreign word; a capitalised word at the
    // start of a sentence counts only if a common word is one slip away.
    let lw: Vec<char> = w.to_lowercase().chars().collect();
    let near = |d: u32| {
        sugs.iter()
            .any(|s| lexicon::distance(&lw, &s.to_lowercase().chars().collect::<Vec<_>>(), d).is_some())
    };
    // A capitalised word with no dictionary word one slip away is almost always a name Folio
    // does not know ("Tanaghrisson", "Kerberos"): nothing to suggest, so nothing is said. Names
    // in the project's sources are accepted anyway.
    if first_upper && !near(1) {
        return;
    }
    // Sure only when a common word is one slip away ("recieved", "studnets"); a rare real word
    // ("dosimetry", "dewar") is usually two or more slips from anything common.
    let common_near = sugs.iter().any(|s| {
        dict.freq(s) >= 35
            && lexicon::distance(&lw, &s.to_lowercase().chars().collect::<Vec<_>>(), 1).is_some()
    });
    let maybe = first_upper || !common_near;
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
        maybe,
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
