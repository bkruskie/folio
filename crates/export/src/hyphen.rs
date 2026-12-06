//! Pattern-based hyphenation for the PDF export (ADR-0076): Frank Liang's algorithm (the one TeX
//! uses) with the hyph-utf8 pattern files for American English, British English and Spanish,
//! bundled unmodified in `crates/export/hyph/` (licences in `THIRD_PARTY_NOTICES.md`: MIT for
//! en-GB and es, the FSF all-permissive notice for en-US). Nothing is fetched; a paper in any
//! other language is not hyphenated in the PDF, and Folio says so.
//!
//! A word is looked up among the file's exceptions first (whole words with their breaks, e.g.
//! "ta-ble"), then every pattern that occurs in `.word.` lays its numbers between the letters;
//! an odd number allows a break. Breaks closer to the start or the end of the word than the
//! language's minimums (English 2 and 3 letters, Spanish 2 and 2, as the files say) are dropped.

use std::collections::HashMap;
use std::sync::OnceLock;

/// One language's patterns and exceptions, parsed from its hyph-utf8 file.
pub struct Hyphenator {
    patterns: HashMap<Vec<char>, Vec<u8>>,
    exceptions: HashMap<String, Vec<usize>>,
    longest: usize,
    left: usize,
    right: usize,
}

const EN_US: &str = include_str!("../hyph/hyph-en-us.tex");
const EN_GB: &str = include_str!("../hyph/hyph-en-gb.tex");
const ES: &str = include_str!("../hyph/hyph-es.tex");

/// The languages the PDF hyphenates, as BCP 47 tags.
pub const LANGUAGES: &[&str] = &["en-US", "en-GB", "es"];

/// The text of a `\name{…}` group, comments removed.
fn group<'a>(src: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find(name) {
        let after = &rest[i + name.len()..];
        let Some(open) = after.find('{') else { break };
        let body = &after[open + 1..];
        let close = body.find('}').unwrap_or(body.len());
        out.push(&body[..close]);
        rest = &body[close..];
    }
    out
}

fn without_comments(src: &str) -> String {
    src.lines()
        .map(|l| match l.find('%') {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Hyphenator {
    /// Parse a hyph-utf8 file: its `\patterns{…}` and `\hyphenation{…}` groups.
    pub fn parse(src: &str, left: usize, right: usize) -> Self {
        let clean = without_comments(src);
        let mut patterns = HashMap::new();
        let mut longest = 0;
        for body in group(&clean, "\\patterns") {
            for tok in body.split_whitespace() {
                let mut letters = Vec::new();
                let mut values = vec![0u8];
                for c in tok.chars() {
                    if let Some(d) = c.to_digit(10) {
                        if let Some(v) = values.last_mut() {
                            *v = d as u8;
                        }
                    } else {
                        letters.extend(c.to_lowercase());
                        values.push(0);
                    }
                }
                if letters.is_empty() {
                    continue;
                }
                longest = longest.max(letters.len());
                patterns.insert(letters, values);
            }
        }
        let mut exceptions = HashMap::new();
        for body in group(&clean, "\\hyphenation") {
            for tok in body.split_whitespace() {
                let mut word = String::new();
                let mut breaks = Vec::new();
                let mut n = 0;
                for c in tok.chars() {
                    if c == '-' {
                        breaks.push(n);
                    } else {
                        word.extend(c.to_lowercase());
                        n += 1;
                    }
                }
                exceptions.insert(word, breaks);
            }
        }
        Hyphenator {
            patterns,
            exceptions,
            longest,
            left,
            right,
        }
    }

    /// Where `word` may break, as character offsets (a break before that character), within the
    /// language's minimums. Only words of letters are hyphenated; anything else gets none.
    pub fn breaks(&self, word: &str) -> Vec<usize> {
        let lower: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
        let n = lower.len();
        if n != word.chars().count() || n < self.left + self.right || !lower.iter().all(|c| c.is_alphabetic())
        {
            return Vec::new();
        }
        let key: String = lower.iter().collect();
        let ok = |p: &usize| *p >= self.left && n - *p >= self.right;
        if let Some(b) = self.exceptions.get(&key) {
            return b.iter().copied().filter(ok).collect();
        }
        let mut w = Vec::with_capacity(n + 2);
        w.push('.');
        w.extend(lower.iter().copied());
        w.push('.');
        let mut vals = vec![0u8; w.len() + 1];
        for i in 0..w.len() {
            for j in i + 1..=(i + self.longest).min(w.len()) {
                if let Some(p) = self.patterns.get(&w[i..j]) {
                    for (k, v) in p.iter().enumerate() {
                        if vals[i + k] < *v {
                            vals[i + k] = *v;
                        }
                    }
                }
            }
        }
        // vals[k] sits before w[k]; a break before the word's letter p is before w[p + 1].
        (1..n).filter(|p| vals[p + 1] % 2 == 1).filter(ok).collect()
    }

    /// The word with every allowed break shown ("hy-phen-ation"), for tests and the guide.
    pub fn show(&self, word: &str) -> String {
        let b = self.breaks(word);
        let mut out = String::new();
        for (i, c) in word.chars().enumerate() {
            if b.contains(&i) {
                out.push('-');
            }
            out.push(c);
        }
        out
    }
}

/// The hyphenator for a paper's language (a BCP 47 tag; unset: English as written in the US),
/// or none when Folio has no patterns for it.
pub fn for_language(tag: Option<&str>) -> Option<&'static Hyphenator> {
    static US: OnceLock<Hyphenator> = OnceLock::new();
    static GB: OnceLock<Hyphenator> = OnceLock::new();
    static SP: OnceLock<Hyphenator> = OnceLock::new();
    let t = tag
        .unwrap_or("en-US")
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-");
    let mut parts = t.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.next().unwrap_or("");
    match lang {
        "en" if matches!(region, "gb" | "uk" | "ie" | "au" | "nz" | "za" | "in") => {
            Some(GB.get_or_init(|| Hyphenator::parse(EN_GB, 2, 3)))
        }
        "en" => Some(US.get_or_init(|| Hyphenator::parse(EN_US, 2, 3))),
        "es" => Some(SP.get_or_init(|| Hyphenator::parse(ES, 2, 2))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_words_break_where_dictionaries_break_them() {
        let us = for_language(Some("en-US")).expect("patterns");
        assert_eq!(us.show("hyphenation"), "hy-phen-ation");
        assert_eq!(us.show("information"), "in-for-ma-tion");
        assert_eq!(us.show("development"), "de-vel-op-ment");
        assert_eq!(us.show("computer"), "com-puter");
        // An exception from the file wins over the patterns.
        assert_eq!(us.show("table"), "ta-ble");
        assert_eq!(us.show("project"), "project");
        // Capitals keep their breaks; too short, or not all letters, has none.
        assert_eq!(us.show("Hyphenation"), "Hy-phen-ation");
        assert!(us.breaks("cat").is_empty());
        assert!(us.breaks("covid19").is_empty());
        assert!(us.breaks("e-mail").is_empty());
        // Never closer than two letters to the start or three to the end.
        for w in ["university", "photosynthesis", "environmental", "organisation"] {
            let b = us.breaks(w);
            let n = w.chars().count();
            assert!(b.iter().all(|p| *p >= 2 && n - p >= 3), "{w}: {b:?}");
            assert!(!b.is_empty(), "{w}");
        }
    }

    #[test]
    fn british_and_spanish_have_their_own_patterns() {
        let gb = for_language(Some("en-GB")).expect("patterns");
        assert_eq!(gb.show("university"), "uni-ver-sity");
        assert_eq!(gb.show("manuscript"), "ma-nu-script");
        let es = for_language(Some("es")).expect("patterns");
        assert_eq!(es.show("investigación"), "in-ves-ti-ga-ción");
        assert_eq!(es.show("universidad"), "uni-ver-si-dad");
        assert_eq!(es.show("biología"), "bio-lo-gía");
        assert!(std::ptr::eq(for_language(Some("es-MX")).expect("patterns"), es));
        assert!(std::ptr::eq(for_language(Some("en_AU")).expect("patterns"), gb));
        assert!(std::ptr::eq(
            for_language(None).expect("patterns"),
            for_language(Some("en")).expect("patterns")
        ));
        // Languages Folio has no patterns for are not hyphenated.
        assert!(for_language(Some("fr")).is_none());
        assert!(for_language(Some("de-DE")).is_none());
    }

    #[test]
    fn the_bundled_files_are_the_recorded_ones() {
        // The files are bundled unmodified (their licences require the notices to stay).
        for (src, licence) in [
            (
                EN_US,
                "Copying and distribution of this file, with or without modification",
            ),
            (EN_GB, "name: MIT"),
            (ES, "name: MIT/X11"),
        ] {
            assert!(src.contains(licence));
        }
        use sha2::{Digest, Sha256};
        let sum = |s: &str| hex::encode(Sha256::digest(s.as_bytes()));
        assert_eq!(
            sum(EN_US),
            "f4ffcd96c5cbc886bdad23f95dcae8edc3cd3620eae62f7946eceda97c4e68f8"
        );
        assert_eq!(
            sum(EN_GB),
            "e95bb4ab350f620c41c231c4785d7bdb4f91949d3e631b30e08b3ead3c340a52"
        );
        assert_eq!(
            sum(ES),
            "6a2e5f39a991a23d1cd8a23dbd0f6fe96a9f07561a6695f4f3320f47030e236c"
        );
    }
}
