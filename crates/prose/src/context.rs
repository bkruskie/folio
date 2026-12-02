//! What other parts of Folio may ask the writing checker about words: the lexicon's facts about a
//! word form (parts of speech, US/UK marks, frequency), irregular verbs, spelling suggestions, and
//! one word as it stands in its passage (its part of speech from the tagger, whether it is inside
//! a quotation). Used by the Reference panel's thesaurus (`crates/reference`); read-only and
//! deterministic like the rest of the checker.

use crate::lexicon;
use crate::tagger::{self, Tag};
use crate::text::{utf16_offsets, Text, Tk};

pub use crate::lexicon::tag;

/// What the lexicon says about one word form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordFacts {
    /// Zipf frequency × 10 (0 = unknown).
    pub freq: u8,
    /// [`tag`] bits: parts of speech and forms, `US`/`UK` for one variety only, `RARE`.
    pub bits: u16,
}

impl WordFacts {
    pub fn has(&self, b: u16) -> bool {
        self.bits & b != 0
    }
}

/// The lexicon's entry for this form as written (or its lower-case form for a capitalised word).
pub fn word(w: &str) -> Option<WordFacts> {
    lexicon::get().lookup(w).map(|e| WordFacts {
        freq: e.freq,
        bits: e.bits,
    })
}

/// Every part of speech of every form spelt this way, lower case.
pub fn bits_lower(lw: &str) -> u16 {
    lexicon::get().bits_lower(lw)
}

/// (past, past participle) of an irregular verb given its base form; "|" separates accepted
/// alternatives ("learnt|learned").
pub fn irregular(base: &str) -> Option<(&'static str, &'static str)> {
    lexicon::IRREGULAR
        .iter()
        .find(|(b, _, _)| *b == base)
        .map(|(_, p, pp)| (*p, *pp))
}

/// Spelling suggestions for an unknown lower-case word (nearest first).
pub fn suggest(lw: &str, max: usize) -> Vec<String> {
    lexicon::get().suggest(lw, None, max)
}

/// A word's part of speech as the tagger reads it in its sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Noun,
    /// A plural noun.
    Plural,
    Name,
    Verb,
    /// "-s" form ("studies").
    VerbS,
    Past,
    Participle,
    Ing,
    Adjective,
    Adverb,
    /// A closed-class word (determiner, pronoun, preposition…) or nothing the tagger could name.
    Other,
}

/// One word in its passage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InPassage {
    /// The word as written.
    pub word: String,
    pub class: Class,
    /// Inside quotation marks (or the whole passage is a block quotation).
    pub quoted: bool,
    /// The sentence it is in, as written.
    pub sentence: String,
}

/// The word covering `[start, end)` (UTF-16 offsets, as the editor counts) in `passage`. `None`
/// when the range is not exactly one word.
pub fn word_in_passage(passage: &str, start: u32, end: u32, block_quote: bool) -> Option<InPassage> {
    let t = Text::new(passage);
    let offs = utf16_offsets(&t.chars);
    let a = offs.iter().position(|&o| o == start)?;
    let b = offs.iter().position(|&o| o == end)?;
    if b <= a {
        return None;
    }
    let i = t
        .toks
        .iter()
        .position(|k| k.kind == Tk::Word && k.start == a && k.end == b)?;
    let tags = tagger::tag(&t);
    let class = match tags.get(i).map(|x| x.tag) {
        Some(Tag::Noun) => Class::Noun,
        Some(Tag::Plural) => Class::Plural,
        Some(Tag::Proper) => Class::Name,
        Some(Tag::Verb) => Class::Verb,
        Some(Tag::VerbS) => Class::VerbS,
        Some(Tag::Past) => Class::Past,
        Some(Tag::Part) => Class::Participle,
        Some(Tag::Ing) => Class::Ing,
        Some(Tag::Adj) => Class::Adjective,
        Some(Tag::Adv) => Class::Adverb,
        _ => Class::Other,
    };
    let sentence = t
        .sentences
        .iter()
        .find(|s| s.start <= a && b <= s.end)
        .map(|s| t.slice(s.start, s.end).trim().to_string())
        .unwrap_or_default();
    Some(InPassage {
        word: t.slice(a, b),
        class,
        quoted: block_quote || t.in_quote(a, b),
        sentence,
    })
}

/// The text of `[start, end)` (UTF-16 offsets) and whether any of it is inside a quotation.
/// `None` when the offsets do not fall on characters of the passage.
pub fn range_in_passage(passage: &str, start: u32, end: u32) -> Option<(String, bool)> {
    let t = Text::new(passage);
    let offs = utf16_offsets(&t.chars);
    let a = offs.iter().position(|&o| o == start)?;
    let b = offs.iter().position(|&o| o == end)?;
    (b > a).then(|| (t.slice(a, b), t.in_quote(a, b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_read_in_its_sentence() {
        let p = "The results show a significant rise in costs.";
        let w = word_in_passage(p, 4, 11, false).expect("a word");
        assert_eq!(w.word, "results");
        assert_eq!(w.class, Class::Plural);
        assert!(!w.quoted);
        let w = word_in_passage(p, 12, 16, false).expect("a word");
        assert_eq!(w.class, Class::Verb);
        assert!(
            word_in_passage(p, 4, 9, false).is_none(),
            "part of a word is not a word"
        );
    }

    #[test]
    fn quoted_words_are_known_to_be_quoted() {
        let p = "Smith calls it \u{201C}a huge mistake\u{201D} in the report.";
        let start = p.find("huge").expect("huge") as u32 - 2; // the curly quote is three bytes, one UTF-16 unit
        let w = word_in_passage(p, start, start + 4, false).expect("a word");
        assert_eq!(w.word, "huge");
        assert!(w.quoted);
        assert!(
            word_in_passage("A plain huge sentence.", 8, 12, true)
                .expect("w")
                .quoted
        );
    }

    #[test]
    fn facts_and_irregular_forms() {
        assert!(word("colour").expect("known").has(tag::UK));
        assert!(word("color").expect("known").has(tag::US));
        assert_eq!(irregular("run"), Some(("ran", "run")));
    }
}
