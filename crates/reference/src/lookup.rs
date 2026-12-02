//! The dictionary ([`define`]) and the thesaurus for a word in the paper ([`thesaurus`]).

use std::collections::HashSet;

use csm::{
    DictionaryLookup, LabelKind, ThesaurusGroup, ThesaurusOption, ThesaurusRequest, ThesaurusResult,
    WordClass, WordEntry, WordSense,
};
use prose::context::{self, Class};

use crate::forms::{self, Form};
use crate::wordnet::{self, Rel, Synset, WordNet};

const CLASSES: [WordClass; 4] = [
    WordClass::Noun,
    WordClass::Verb,
    WordClass::Adjective,
    WordClass::Adverb,
];
/// Longest query looked up.
const MAX_QUERY: usize = 100;
const MAX_NARROWER: usize = 12;
const MAX_RELATED: usize = 12;
const MAX_GROUPS: usize = 16;
/// Below this frequency score (Zipf × 10) a synonym is called rare.
const RARE: u8 = 25;

/// A query as looked up: trimmed, single spaces, underscores as spaces, curly apostrophes plain.
pub fn normalise(q: &str) -> String {
    q.replace(['_', '\u{a0}'], " ")
        .replace('\u{2019}', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_unique(v: &mut Vec<String>, w: &str, not: &str) {
    if !w.eq_ignore_ascii_case(not) && !v.iter().any(|x| x.eq_ignore_ascii_case(w)) {
        v.push(w.to_string());
    }
}

/// Word number (1-based) of `lemma` in a synset, 0 when not there.
fn word_no(s: &Synset, lemma: &str) -> usize {
    s.lemmas
        .iter()
        .position(|l| l.eq_ignore_ascii_case(lemma))
        .map_or(0, |i| i + 1)
}

fn target_words(wn: &WordNet, target: u32, tgt: u8) -> Vec<String> {
    let Some(t) = wn.synsets.get(target as usize) else {
        return Vec::new();
    };
    if tgt > 0 {
        t.lemmas
            .get(tgt as usize - 1)
            .map(|l| vec![l.to_string()])
            .unwrap_or_default()
    } else {
        t.lemmas.iter().map(|l| l.to_string()).collect()
    }
}

/// One meaning, seen from `lemma`.
pub fn sense_view(wn: &WordNet, sid: u32, number: u32, lemma: &str) -> Option<WordSense> {
    let s = wn.synsets.get(sid as usize)?;
    let w = word_no(s, lemma);
    let mine = |src: u8| src == 0 || src as usize == w;
    let mut synonyms = Vec::new();
    for l in &s.lemmas {
        push_unique(&mut synonyms, l, lemma);
    }
    let (mut antonyms, mut broader, mut narrower, mut similar, mut related) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for p in &s.ptrs {
        match p.rel {
            Rel::Antonym if mine(p.src) => {
                for x in target_words(wn, p.target, p.tgt) {
                    push_unique(&mut antonyms, &x, lemma);
                }
            }
            Rel::Hypernym | Rel::InstanceHypernym => {
                for x in target_words(wn, p.target, 0).into_iter().take(2) {
                    push_unique(&mut broader, &x, lemma);
                }
            }
            Rel::Hyponym | Rel::InstanceHyponym if narrower.len() < MAX_NARROWER => {
                if let Some(x) = target_words(wn, p.target, 0).first() {
                    push_unique(&mut narrower, x, lemma);
                }
            }
            Rel::Similar => {
                for x in target_words(wn, p.target, 0) {
                    push_unique(&mut similar, &x, lemma);
                }
                // A satellite adjective's opposites are its head's ("huge" → "large" ↔ "small").
                if s.satellite {
                    if let Some(head) = wn.synsets.get(p.target as usize) {
                        for hp in head.ptrs.iter().filter(|x| x.rel == Rel::Antonym) {
                            for x in target_words(wn, hp.target, hp.tgt) {
                                push_unique(&mut antonyms, &x, lemma);
                            }
                        }
                    }
                }
            }
            Rel::Derived | Rel::AlsoSee | Rel::Pertainym | Rel::Attribute | Rel::Participle
                if mine(p.src) && related.len() < MAX_RELATED =>
            {
                for x in target_words(wn, p.target, p.tgt) {
                    push_unique(&mut related, &x, lemma);
                }
            }
            _ => {}
        }
    }
    Some(WordSense {
        id: format!("wn31:{sid}"),
        number,
        definition: s.definition.to_string(),
        examples: s.examples.iter().map(|e| e.to_string()).collect(),
        category: wn.category(s),
        labels: s.labels_for(w),
        synonyms,
        antonyms,
        broader,
        narrower,
        similar,
        related,
    })
}

/// How the dictionary writes the lemma (its capitalisation in the first meaning).
fn display_lemma(wn: &WordNet, lemma: &str, senses: &[u32]) -> String {
    senses
        .first()
        .and_then(|&s| wn.synsets.get(s as usize))
        .and_then(|s| s.lemmas.iter().find(|l| l.eq_ignore_ascii_case(lemma)))
        .map_or_else(|| lemma.to_string(), |l| l.to_string())
}

fn entries_for(wn: &WordNet, q: &str, hint: Option<Class>) -> Vec<WordEntry> {
    let lower = q.to_lowercase();
    let mut out: Vec<WordEntry> = Vec::new();
    let mut seen = HashSet::new();
    let mut tries = vec![lower.clone()];
    if lower.contains('-') {
        tries.push(lower.replace('-', " "));
        tries.push(lower.replace('-', ""));
    }
    for t in &tries {
        for class in CLASSES {
            for lemma in wn.base_forms(t, class) {
                if !seen.insert((lemma.clone(), class)) {
                    continue;
                }
                let ids = wn.senses(&lemma, class);
                let senses: Vec<WordSense> = ids
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &sid)| sense_view(wn, sid, i as u32 + 1, &lemma))
                    .collect();
                let form = forms::form_of(t, &lemma, class, hint);
                out.push(WordEntry {
                    lemma: display_lemma(wn, &lemma, ids),
                    class,
                    form_of: form.word().map(|f| format!("{f} of \u{201C}{lemma}\u{201D}")),
                    inflections: forms::inflections(&lemma, class),
                    senses,
                });
            }
        }
    }
    // The word as typed first (lemma equal to the query), then forms of other lemmas.
    out.sort_by_key(|e| e.form_of.is_some());
    out
}

/// Look a word or phrase up in the built-in dictionary.
pub fn define(query: &str) -> DictionaryLookup {
    let q: String = normalise(query).chars().take(MAX_QUERY).collect();
    let wn = wordnet::get();
    let entries = if q.is_empty() {
        Vec::new()
    } else {
        entries_for(wn, &q, None)
    };
    let did_you_mean = if entries.is_empty() && !q.contains(' ') && !q.is_empty() {
        context::suggest(&q.to_lowercase(), 6)
            .into_iter()
            .filter(|s| CLASSES.iter().any(|c| wn.is_lemma(s, *c)))
            .take(5)
            .collect()
    } else {
        Vec::new()
    };
    DictionaryLookup {
        spelling: forms::variants(&q),
        query: q,
        entries,
        did_you_mean,
        work: crate::wordnet_work(),
    }
}

fn class_of(c: Class) -> Option<WordClass> {
    Some(match c {
        Class::Noun | Class::Plural => WordClass::Noun,
        Class::Verb | Class::VerbS | Class::Past | Class::Participle | Class::Ing => WordClass::Verb,
        Class::Adjective => WordClass::Adjective,
        Class::Adverb => WordClass::Adverb,
        Class::Name | Class::Other => return None,
    })
}

fn quote(w: &str) -> String {
    format!("\u{201C}{w}\u{201D}")
}

/// Why to check a synonym before using it.
fn option_cautions(s: &Synset, word: &str, replacement: &str, form_ok: bool, form: Form) -> Vec<String> {
    let mut c = Vec::new();
    for l in s.labels_for(word_no(s, word)) {
        match l.kind {
            LabelKind::Usage => c.push(format!(
                "WordNet labels it {}: it may not suit academic writing.",
                quote(&l.text)
            )),
            LabelKind::Region => c.push(format!("Used mainly in {}.", l.text)),
            LabelKind::Topic => {}
        }
    }
    if !form_ok {
        c.push(format!(
            "Folio could not write {} as the {} here; check the ending after replacing.",
            quote(word),
            form.word().unwrap_or("same form")
        ));
    }
    if word.contains(' ') {
        c.push("A phrase: read the sentence again after replacing.".into());
    } else {
        match context::word(&replacement.to_lowercase()) {
            None => {
                c.push("Not in Folio's word list: check the spelling and that readers will know it.".into())
            }
            Some(f) if f.freq < RARE => c.push("Rare: readers may not know it.".into()),
            _ => {}
        }
        match forms::variety(&replacement.to_lowercase()) {
            Some(true) => c.push("American spelling.".into()),
            Some(false) => c.push("British spelling.".into()),
            None => {}
        }
    }
    c
}

/// Synonyms for the selected word, grouped by meaning, each written in the word's form here.
/// Inside a quotation nothing can be applied (`refusal`); the meanings are still shown.
pub fn thesaurus(req: &ThesaurusRequest) -> ThesaurusResult {
    let wn = wordnet::get();
    let mut out = ThesaurusResult {
        word: String::new(),
        lemma: None,
        class_here: None,
        form_here: None,
        quoted: false,
        refusal: None,
        groups: Vec::new(),
        work: crate::wordnet_work(),
    };
    if req.passage.len() > 64 * 1024 {
        out.refusal = Some("That passage is too long to read here.".into());
        return out;
    }
    let one = context::word_in_passage(&req.passage, req.start, req.end, req.block_quote);
    let (word, hint, quoted) = match one {
        Some(w) => (w.word, Some(w.class), w.quoted),
        None => match context::range_in_passage(&req.passage, req.start, req.end) {
            // A phrase the dictionary has ("look into"), or nothing usable.
            Some((text, q)) if text.trim().contains(' ') && text.chars().count() <= MAX_QUERY => {
                (normalise(&text), None, q || req.block_quote)
            }
            _ => {
                out.refusal =
                    Some("Select one word (or a phrase the dictionary knows) to see synonyms.".into());
                return out;
            }
        },
    };
    out.word = word.clone();
    out.quoted = quoted;
    out.class_here = hint.and_then(class_of);
    if quoted {
        out.refusal = Some(format!(
            "{} is inside a quotation. Folio never changes quoted words: a quotation must match its source exactly.",
            quote(&word)
        ));
    }
    let lower = word.to_lowercase();
    let mut classes: Vec<WordClass> = CLASSES.to_vec();
    if let Some(c) = out.class_here {
        classes.retain(|x| *x != c);
        classes.insert(0, c);
    }
    for class in classes {
        let Some(lemma) = wn.base_forms(&lower, class).into_iter().next() else {
            continue;
        };
        let fits = out.class_here.is_none_or(|c| c == class);
        let form = forms::form_of(&lower, &lemma, class, hint);
        if fits && out.lemma.is_none() {
            out.lemma = Some(lemma.clone());
            out.form_here = form.word().map(str::to_string);
        }
        let ids = wn.senses(&lemma, class);
        let total = ids.len();
        for (i, &sid) in ids.iter().enumerate() {
            let Some(s) = wn.synsets.get(sid as usize) else {
                continue;
            };
            // Synonyms: the other words of this meaning, then close meanings (adjectives).
            let mut words: Vec<(String, &Synset, bool)> = s
                .lemmas
                .iter()
                .filter(|l| !l.eq_ignore_ascii_case(&lemma))
                .map(|l| (l.to_string(), s, false))
                .collect();
            for p in s.ptrs.iter().filter(|p| p.rel == Rel::Similar) {
                if let Some(t) = wn.synsets.get(p.target as usize) {
                    for l in &t.lemmas {
                        if !words.iter().any(|(w, _, _)| w.eq_ignore_ascii_case(l))
                            && !l.eq_ignore_ascii_case(&lemma)
                        {
                            words.push((l.to_string(), t, true));
                        }
                    }
                }
            }
            if words.is_empty() {
                continue;
            }
            let mut options: Vec<(u8, ThesaurusOption)> = words
                .into_iter()
                .map(|(w, from, close)| {
                    let inflected = forms::inflect(&w, class, form);
                    let form_ok = inflected.is_some();
                    let replacement = forms::match_case(&word, &inflected.unwrap_or_else(|| w.clone()));
                    let mut cautions = option_cautions(from, &w, &replacement, form_ok, form);
                    if close {
                        cautions.insert(0, "Close in meaning, not the same.".into());
                    }
                    let freq = context::word(&w).map_or(0, |f| f.freq);
                    (
                        freq,
                        ThesaurusOption {
                            word: w,
                            replacement,
                            cautions,
                        },
                    )
                })
                .collect();
            // Common words first; close meanings after exact ones.
            options.sort_by(|a, b| {
                let close = |o: &ThesaurusOption| o.cautions.first().is_some_and(|c| c.starts_with("Close"));
                close(&a.1).cmp(&close(&b.1)).then(b.0.cmp(&a.0))
            });
            let mut cautions = Vec::new();
            if !fits {
                if let Some(here) = out.class_here {
                    cautions.push(format!(
                        "In this sentence {} reads as a {}; these words are for its {} meaning.",
                        quote(&word),
                        here.word(),
                        class.word()
                    ));
                }
            }
            if total > 1 {
                cautions.push(format!(
                    "{} has {total} meanings as a {}. These words share meaning {}. Use one only if that is what you mean here.",
                    quote(&lemma),
                    class.word(),
                    i + 1
                ));
            }
            for l in s
                .labels
                .iter()
                .filter(|l| l.kind == LabelKind::Topic && l.word == 0)
            {
                cautions.push(format!("This meaning belongs to {}.", l.text.replace('_', " ")));
            }
            out.groups.push(ThesaurusGroup {
                sense_id: format!("wn31:{sid}"),
                class,
                definition: s.definition.to_string(),
                example: s.examples.first().map(|e| e.to_string()),
                fits,
                cautions,
                options: options.into_iter().map(|(_, o)| o).collect(),
            });
            if out.groups.len() >= MAX_GROUPS {
                break;
            }
        }
    }
    if out.groups.is_empty() && out.refusal.is_none() {
        out.refusal = Some(format!("The dictionary has no synonyms for {}.", quote(&word)));
    }
    out
}
