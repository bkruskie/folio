//! The matching engine: deterministic, no database, no model.
//!
//! **Words.** Text is read as words with their exact byte places. Before comparing, each word is
//! normalised: typographic forms (curly quotes, dashes, ligatures, full-width letters, odd
//! spaces, zero-width characters and soft hyphens) are mapped to plain ones, letters are lower-
//! cased, accents are folded, look-alike Cyrillic and Greek letters inside Latin words are read
//! as the Latin letters they imitate, and a hyphen between letters (also across a PDF line
//! break: "infor-⏎mation") joins the two halves into one word, on both sides.
//!
//! **Exact and near-exact.** Every run of at least [`SEED`] consecutive normalised words that the
//! paper shares with a file is found through an index of word 5-grams and extended to its full
//! length. A run is *exact* when the two texts are character for character the same once runs of
//! whitespace, typographic forms and line-break hyphens are set aside (Folio's quotation rule,
//! [`crate::research::quote_found`], plus those PDF artefacts); otherwise it is *near-exact*.
//!
//! **Close paraphrase.** For each sentence of the paper with at least [`MIN_CONTENT`] content
//! words (stop words left out, words reduced to a stem), Folio finds the stretch of each file
//! that holds most of those stems, then measures: `shared` = content words of the sentence
//! whose stem is also in that stretch (each source word used once); `in_order` = the longest
//! run of shared words that keeps the source's order (longest common subsequence). With
//! `content_words` = the sentence's content words:
//!
//! * *edited copy*: shared ≥ 80 % of content words and in_order ≥ 80 % of shared;
//! * *patchwriting*: shared ≥ 60 % of content words (and at least [`MIN_SHARED`]).
//!
//! Everything here is a pure function of the two texts: the same input always gives the same
//! matches.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// Bumped whenever matching changes, so cached results are recomputed.
pub const ENGINE_VERSION: &str = "originality-engine-1";
/// Words in a seed (and the shortest run reported).
pub const SEED: usize = 5;
/// Runs shorter than this are reported as short (common-phrase category).
pub const SHORT: usize = 8;
/// Content words a sentence needs before it is compared for paraphrase.
pub const MIN_CONTENT: usize = 6;
/// Shared content words needed for a paraphrase match.
pub const MIN_SHARED: usize = 5;
pub const PATCH_OVERLAP: f64 = 0.6;
pub const EDIT_OVERLAP: f64 = 0.8;
pub const EDIT_ORDER: f64 = 0.8;
/// A sentence this much covered by long exact runs is not compared again for paraphrase.
const EXACT_COVER: f64 = 0.8;
/// Stems this common in the files are not used to find candidate stretches (they still count).
const MAX_SEED_HITS: usize = 4_000;
/// Grams this common are not used as seeds (runs through them are still found from neighbours).
const MAX_GRAM_HITS: usize = 400;

pub const NONE: u32 = u32::MAX;

/// Function words left out of the paraphrase measure.
pub const STOP: &[&str] = &[
    "a",
    "about",
    "above",
    "after",
    "again",
    "against",
    "all",
    "also",
    "am",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "below",
    "between",
    "both",
    "but",
    "by",
    "can",
    "could",
    "did",
    "do",
    "does",
    "doing",
    "down",
    "during",
    "each",
    "either",
    "even",
    "ever",
    "every",
    "few",
    "for",
    "from",
    "further",
    "had",
    "has",
    "have",
    "having",
    "he",
    "her",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "however",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "just",
    "may",
    "me",
    "might",
    "more",
    "most",
    "much",
    "must",
    "my",
    "myself",
    "neither",
    "no",
    "nor",
    "not",
    "of",
    "off",
    "on",
    "once",
    "one",
    "only",
    "or",
    "other",
    "ought",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "same",
    "she",
    "should",
    "so",
    "some",
    "such",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "therefore",
    "these",
    "they",
    "this",
    "those",
    "though",
    "through",
    "thus",
    "to",
    "too",
    "under",
    "until",
    "up",
    "upon",
    "very",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "who",
    "whom",
    "whose",
    "why",
    "will",
    "with",
    "within",
    "without",
    "would",
    "yet",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
    "s",
    "t",
    "also",
    "although",
    "among",
    "amongst",
    "around",
    "many",
    "since",
    "still",
    "via",
    "whereas",
];

// ---------------------------------------------------------------------------------------------
// Characters

/// A character after typographic mapping, with the bytes of the original it stands for.
#[derive(Debug, Clone, Copy)]
struct MChar {
    c: char,
    start: u32,
    end: u32,
}

/// Typographic forms → plain characters. `None`: drop the character.
fn typographic(c: char, out: &mut Vec<char>) {
    match c {
        '\u{00AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' => {}
        '\u{FB00}' => out.extend(['f', 'f']),
        '\u{FB01}' => out.extend(['f', 'i']),
        '\u{FB02}' => out.extend(['f', 'l']),
        '\u{FB03}' => out.extend(['f', 'f', 'i']),
        '\u{FB04}' => out.extend(['f', 'f', 'l']),
        '\u{FB05}' | '\u{FB06}' => out.extend(['s', 't']),
        '\u{FF01}'..='\u{FF5E}' => out.push(char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)),
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' | '\u{02BC}' | '`' | '\u{00B4}' => {
            out.push('\'')
        }
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{00AB}' | '\u{00BB}' | '\u{2033}' => {
            out.push('"')
        }
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE63}' => out.push('-'),
        '\u{2026}' => out.extend(['.', '.', '.']),
        '\r' | '\t' | '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => {
            out.push(' ')
        }
        '\u{2028}' | '\u{2029}' => out.push('\n'),
        c => out.push(c),
    }
}

fn mapped(text: &str) -> Vec<MChar> {
    let mut out = Vec::with_capacity(text.len());
    let mut buf = Vec::with_capacity(4);
    for (i, c) in text.char_indices() {
        buf.clear();
        typographic(c, &mut buf);
        let (start, end) = (i as u32, (i + c.len_utf8()) as u32);
        for &m in &buf {
            out.push(MChar { c: m, start, end });
        }
    }
    out
}

/// Look-alike letters from other alphabets, read as the Latin letter they imitate.
fn lookalike(c: char) -> Option<char> {
    Some(match c {
        'а' | 'А' | 'α' | 'Α' => 'a',
        'В' | 'Β' | 'ь' => 'b',
        'с' | 'С' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'Е' | 'Ε' => 'e',
        'һ' | 'Н' | 'Η' => 'h',
        'і' | 'І' | 'ι' | 'Ι' | 'Ӏ' | 'ӏ' => 'i',
        'ј' | 'Ј' => 'j',
        'К' | 'Κ' | 'κ' => 'k',
        'М' | 'Μ' => 'm',
        'Ν' => 'n',
        'о' | 'О' | 'ο' | 'Ο' => 'o',
        'р' | 'Р' | 'ρ' | 'Ρ' => 'p',
        'ԛ' => 'q',
        'ѕ' | 'Ѕ' => 's',
        'Т' | 'Τ' => 't',
        'υ' => 'u',
        'ν' => 'v',
        'ԝ' => 'w',
        'х' | 'Х' | 'Χ' | 'χ' => 'x',
        'у' | 'У' | 'Υ' => 'y',
        'Ζ' => 'z',
        _ => return None,
    })
}

/// Accented Latin letters folded to their base letters (lower case in, lower case out).
fn fold(c: char, out: &mut String) {
    let s: &str = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ł' | 'ľ' | 'ĺ' | 'ļ' => "l",
        'ñ' | 'ń' | 'ň' | 'ņ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => "o",
        'ř' | 'ŕ' => "r",
        'ś' | 'š' | 'ş' | 'ș' => "s",
        'ť' | 'ţ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ž' | 'ż' => "z",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'þ' => "th",
        _ => {
            out.push(c);
            return;
        }
    };
    out.push_str(s);
}

// ---------------------------------------------------------------------------------------------
// Words

/// A word of a text: its normalised form and stem (interned ids), and its bytes in the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tok {
    pub norm: u32,
    pub stem: u32,
    pub content: bool,
    pub start: u32,
    pub end: u32,
}

/// A word before interning.
#[derive(Debug, Clone)]
pub struct Word {
    pub norm: String,
    pub stem: String,
    pub content: bool,
    pub start: u32,
    pub end: u32,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Words of `text` with their places, normalised (see the module docs).
pub fn words(text: &str) -> Vec<Word> {
    let m = mapped(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < m.len() {
        if !is_word_char(m[i].c) {
            i += 1;
            continue;
        }
        let start = m[i].start;
        let mut end = m[i].end;
        let mut raw: Vec<char> = Vec::new();
        while i < m.len() {
            let c = m[i].c;
            if is_word_char(c) {
                raw.push(c);
                end = m[i].end;
                i += 1;
                continue;
            }
            // An apostrophe inside a word ("don't") stays in it.
            if c == '\'' && i + 1 < m.len() && is_word_char(m[i + 1].c) && !raw.is_empty() {
                i += 1;
                continue;
            }
            // A hyphen between letters joins them, also across a line break (PDF hyphenation).
            if c == '-' {
                let mut j = i + 1;
                let mut newlines = 0;
                while j < m.len() && (m[j].c == ' ' || m[j].c == '\n') {
                    if m[j].c == '\n' {
                        newlines += 1;
                    }
                    j += 1;
                }
                let spaced = j > i + 1;
                if j < m.len() && is_word_char(m[j].c) && (!spaced || newlines == 1) {
                    i = j;
                    continue;
                }
            }
            break;
        }
        // Normalise: look-alikes inside Latin words, lower case, accents folded.
        let has_latin = raw.iter().any(|c| c.is_ascii_alphabetic());
        let all_lookalike = raw
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || lookalike(*c).is_some());
        let mut norm = String::with_capacity(raw.len());
        for &c in &raw {
            let c = if has_latin || all_lookalike {
                lookalike(c).unwrap_or(c)
            } else {
                c
            };
            for l in c.to_lowercase() {
                fold(l, &mut norm);
            }
        }
        let content = !STOP.contains(&norm.as_str())
            && (norm.chars().count() >= 3 || norm.chars().any(|c| c.is_numeric()));
        let stem = stem(&norm);
        out.push(Word {
            norm,
            stem,
            content,
            start,
            end,
        });
    }
    out
}

/// A light English stemmer: plural, past, -ing, -ly and common derivational endings removed, so
/// "studies"/"study", "used"/"using"/"uses" and "significant"/"significantly" meet.
pub fn stem(w: &str) -> String {
    if !w.is_ascii() || w.len() <= 3 {
        return w.to_string();
    }
    let mut s = w.to_string();
    // A suffix goes only when at least `min` letters, one of them a vowel, are left.
    let strip = |s: &mut String, suf: &str, rep: &str, min: usize| -> bool {
        if s.len() >= suf.len() + min
            && s.ends_with(suf)
            && s[..s.len() - suf.len()].contains(['a', 'e', 'i', 'o', 'u', 'y'])
        {
            s.truncate(s.len() - suf.len());
            s.push_str(rep);
            true
        } else {
            false
        }
    };
    // Plurals.
    if !strip(&mut s, "sses", "ss", 2)
        && !strip(&mut s, "ies", "y", 2)
        && s.ends_with('s')
        && !s.ends_with("ss")
        && !s.ends_with("us")
        && !s.ends_with("is")
    {
        s.pop();
    }
    // Derivational and inflectional endings, longest first; one of them.
    for (suf, rep, min) in [
        ("isations", "ize", 3),
        ("izations", "ize", 3),
        ("isation", "ize", 3),
        ("ization", "ize", 3),
        ("ational", "ate", 3),
        ("fulness", "ful", 3),
        ("iveness", "ive", 3),
        ("ousness", "ous", 3),
        ("ations", "ate", 3),
        ("ation", "ate", 3),
        ("ingly", "", 3),
        ("edly", "", 3),
        ("ments", "", 3),
        ("ment", "", 3),
        ("ness", "", 3),
        ("ally", "al", 3),
        ("ities", "ity", 3),
        ("ing", "", 2),
        ("ise", "ize", 3),
        ("ised", "ize", 3),
        ("ed", "", 2),
        ("ly", "", 3),
        ("er", "", 3),
    ] {
        if strip(&mut s, suf, rep, min) {
            break;
        }
    }
    // Final e and doubled consonants ("use"/"us", "planned"/"plan").
    if s.len() > 3 && s.ends_with('e') {
        s.pop();
    }
    let b = s.as_bytes();
    if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !b"aeiouls".contains(&b[b.len() - 1]) {
        s.pop();
    }
    s
}

/// The text as Folio's quotation rule reads it: typographic forms mapped, soft hyphens and
/// zero-width characters gone, a hyphen at a line break (or between letters) joined, runs of
/// whitespace as one space.
pub fn faithful(text: &str) -> String {
    let m = mapped(text);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut pending_space = false;
    while i < m.len() {
        let c = m[i].c;
        if c == '-' && i > 0 && is_word_char(m[i - 1].c) {
            let mut j = i + 1;
            let mut newlines = 0;
            while j < m.len() && (m[j].c == ' ' || m[j].c == '\n') {
                if m[j].c == '\n' {
                    newlines += 1;
                }
                j += 1;
            }
            let spaced = j > i + 1;
            if j < m.len() && is_word_char(m[j].c) && (!spaced || newlines == 1) {
                i = j;
                continue;
            }
        }
        if c.is_whitespace() {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Index

/// One text of the corpus (a file's passages joined, or another paper).
#[derive(Debug, Clone)]
pub struct Text {
    pub text: String,
    pub toks: Vec<Tok>,
    /// Token index of each content word.
    pub content: Vec<u32>,
}

/// Every text of the corpus, with a word 5-gram index and a stem index.
pub struct Index {
    pub texts: Vec<Text>,
    ids: HashMap<String, u32>,
    grams: HashMap<u64, Vec<(u32, u32)>>,
    stems: HashMap<u32, Vec<(u32, u32)>>,
}

fn gram_hash(t: &[Tok]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in t {
        h ^= x.norm as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h = h.rotate_left(17);
    }
    h
}

impl Index {
    pub fn build(texts: Vec<String>) -> Index {
        let mut ids: HashMap<String, u32> = HashMap::new();
        let intern = |s: String, ids: &mut HashMap<String, u32>| -> u32 {
            let n = ids.len() as u32;
            *ids.entry(s).or_insert(n)
        };
        let mut out = Vec::with_capacity(texts.len());
        for text in texts {
            let ws = words(&text);
            let mut toks = Vec::with_capacity(ws.len());
            let mut content = Vec::new();
            for (k, w) in ws.into_iter().enumerate() {
                let norm = intern(w.norm, &mut ids);
                let stem = intern(w.stem, &mut ids);
                if w.content {
                    content.push(k as u32);
                }
                toks.push(Tok {
                    norm,
                    stem,
                    content: w.content,
                    start: w.start,
                    end: w.end,
                });
            }
            out.push(Text { text, toks, content });
        }
        let mut grams: HashMap<u64, Vec<(u32, u32)>> = HashMap::new();
        let mut stems: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for (d, t) in out.iter().enumerate() {
            if t.toks.len() >= SEED {
                for j in 0..=t.toks.len() - SEED {
                    grams
                        .entry(gram_hash(&t.toks[j..j + SEED]))
                        .or_default()
                        .push((d as u32, j as u32));
                }
            }
            for (cp, &ti) in t.content.iter().enumerate() {
                stems
                    .entry(t.toks[ti as usize].stem)
                    .or_default()
                    .push((d as u32, cp as u32));
            }
        }
        Index {
            texts: out,
            ids,
            grams,
            stems,
        }
    }

    /// A text's words with this index's ids (words the corpus never uses get [`NONE`]).
    pub fn toks(&self, text: &str) -> Vec<Tok> {
        words(text)
            .into_iter()
            .map(|w| Tok {
                norm: self.ids.get(&w.norm).copied().unwrap_or(NONE),
                stem: self.ids.get(&w.stem).copied().unwrap_or(NONE),
                content: w.content,
                start: w.start,
                end: w.end,
            })
            .collect()
    }

    pub fn words(&self) -> usize {
        self.texts.iter().map(|t| t.toks.len()).sum()
    }
}

fn same(a: u32, b: u32) -> bool {
    a != NONE && a == b
}

// ---------------------------------------------------------------------------------------------
// Matching

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Exact,
    NearExact,
    Edited,
    Patchwriting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    Same,
    Form,
    Different,
}

/// A match between a passage of the paper and one corpus text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawMatch {
    pub kind: Kind,
    /// Paper words `[p0, p1)`.
    pub p0: u32,
    pub p1: u32,
    /// Corpus text and its words `[s0, s1)`.
    pub text: u32,
    pub s0: u32,
    pub s1: u32,
    /// One mark per paper word and per source word in the ranges.
    pub paper_marks: Vec<Mark>,
    pub source_marks: Vec<Mark>,
    pub content_words: u32,
    pub shared: u32,
    pub in_order: u32,
}

impl RawMatch {
    pub fn words(&self) -> u32 {
        self.p1 - self.p0
    }
}

/// Sentence ranges of a passage, as word ranges `[a, b)`.
pub fn sentences(text: &str, toks: &[Tok]) -> Vec<(usize, usize)> {
    const ABBR: &[&str] = &[
        "e", "g", "i", "eg", "ie", "al", "dr", "mr", "mrs", "ms", "vs", "cf", "fig", "p", "pp", "vol", "no",
        "ed", "eds", "st", "jr", "sr", "approx", "ca",
    ];
    let mut out = Vec::new();
    let mut a = 0;
    for k in 0..toks.len() {
        let gap_end = toks.get(k + 1).map(|t| t.start as usize).unwrap_or(text.len());
        let gap = &text[toks[k].end as usize..gap_end];
        let ends = gap.contains(['.', '!', '?', '\n']);
        if !ends || k + 1 == toks.len() {
            continue;
        }
        let word = &text[toks[k].start as usize..toks[k].end as usize];
        let lower = word.to_lowercase();
        let abbreviation = gap.starts_with('.')
            && (ABBR.contains(&lower.as_str())
                || (word.chars().count() == 1 && word.chars().all(char::is_uppercase)));
        let next_upper = text[gap_end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_uppercase() || c.is_numeric());
        if gap.contains('\n') || (!abbreviation && (next_upper || gap.contains(['"', '\u{201C}']))) {
            out.push((a, k + 1));
            a = k + 1;
        }
    }
    if a < toks.len() {
        out.push((a, toks.len()));
    }
    out
}

/// Every match of one passage of the paper against the corpus.
pub fn match_passage(index: &Index, text: &str, toks: &[Tok]) -> Vec<RawMatch> {
    let mut runs = exact_runs(index, toks);
    // Longest first; each paper word in at most one run.
    runs.sort_by(|a, b| (b.2).cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    let mut taken = vec![false; toks.len()];
    let mut out: Vec<RawMatch> = Vec::new();
    for (p, (d, s), len) in runs {
        if taken[p..p + len].iter().any(|x| *x) {
            continue;
        }
        taken[p..p + len].iter_mut().for_each(|x| *x = true);
        out.push(run_match(index, text, toks, p, d, s as usize, len));
    }
    // Paraphrase, sentence by sentence.
    for (a, b) in sentences(text, toks) {
        let long_cover = out
            .iter()
            .filter(|m| m.words() as usize >= SHORT)
            .map(|m| overlap((a, b), (m.p0 as usize, m.p1 as usize)))
            .sum::<usize>();
        if long_cover as f64 >= EXACT_COVER * (b - a) as f64 {
            continue;
        }
        // Content words already in long runs: a paraphrase match must add more than those.
        let in_runs = (a..b)
            .filter(|&k| {
                toks[k].content
                    && out
                        .iter()
                        .any(|m| m.words() as usize >= SHORT && k >= m.p0 as usize && k < m.p1 as usize)
            })
            .count() as u32;
        if let Some(m) =
            paraphrase(index, toks, a, b).filter(|m| in_runs == 0 || m.shared >= in_runs + MIN_SHARED as u32)
        {
            // Runs inside the sentence with the same text are part of this match.
            out.retain(|r| !(r.text == m.text && r.p0 as usize >= a && r.p1 as usize <= b));
            out.push(m);
        }
    }
    out.sort_by_key(|m| (m.p0, m.p1, m.text));
    out
}

fn overlap(a: (usize, usize), b: (usize, usize)) -> usize {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

/// Maximal runs `(paper word, (text, word), length)` of at least [`SEED`] equal words.
fn exact_runs(index: &Index, toks: &[Tok]) -> Vec<(usize, (u32, u32), usize)> {
    let mut out = Vec::new();
    if toks.len() < SEED {
        return out;
    }
    for i in 0..=toks.len() - SEED {
        if toks[i..i + SEED].iter().any(|t| t.norm == NONE) {
            continue;
        }
        let Some(hits) = index.grams.get(&gram_hash(&toks[i..i + SEED])) else {
            continue;
        };
        if hits.len() > MAX_GRAM_HITS {
            continue;
        }
        for &(d, j) in hits {
            let src = &index.texts[d as usize].toks;
            let j = j as usize;
            if !(0..SEED).all(|k| same(toks[i + k].norm, src[j + k].norm)) {
                continue;
            }
            // Found already from an earlier word, unless that word's seed was too common.
            if i > 0 && j > 0 && same(toks[i - 1].norm, src[j - 1].norm) {
                let back_seed_ok = i >= 1 && {
                    let h = gram_hash(&toks[i - 1..i - 1 + SEED]);
                    index.grams.get(&h).is_some_and(|v| v.len() <= MAX_GRAM_HITS)
                };
                if back_seed_ok {
                    continue;
                }
            }
            let mut len = SEED;
            while i + len < toks.len() && j + len < src.len() && same(toks[i + len].norm, src[j + len].norm) {
                len += 1;
            }
            out.push((i, (d, j as u32), len));
        }
    }
    out
}

fn run_match(index: &Index, text: &str, toks: &[Tok], p: usize, d: u32, s: usize, len: usize) -> RawMatch {
    let src = &index.texts[d as usize];
    let ptxt = &text[toks[p].start as usize..toks[p + len - 1].end as usize];
    let stxt = &src.text[src.toks[s].start as usize..src.toks[s + len - 1].end as usize];
    let exact = faithful(ptxt) == faithful(stxt);
    let mut pm = Vec::with_capacity(len);
    let mut sm = Vec::with_capacity(len);
    for k in 0..len {
        let a = &toks[p + k];
        let b = &src.toks[s + k];
        let m = if exact
            || faithful(&text[a.start as usize..a.end as usize])
                == faithful(&src.text[b.start as usize..b.end as usize])
        {
            Mark::Same
        } else {
            Mark::Form
        };
        pm.push(m);
        sm.push(m);
    }
    let content = toks[p..p + len].iter().filter(|t| t.content).count() as u32;
    RawMatch {
        kind: if exact { Kind::Exact } else { Kind::NearExact },
        p0: p as u32,
        p1: (p + len) as u32,
        text: d,
        s0: s as u32,
        s1: (s + len) as u32,
        paper_marks: pm,
        source_marks: sm,
        content_words: content,
        shared: content,
        in_order: content,
    }
}

/// The best close-paraphrase match of the sentence `toks[a..b]`, if any reaches the thresholds.
fn paraphrase(index: &Index, toks: &[Tok], a: usize, b: usize) -> Option<RawMatch> {
    let sent = &toks[a..b];
    let pstems: Vec<u32> = sent.iter().filter(|t| t.content).map(|t| t.stem).collect();
    let n = pstems.len();
    if n < MIN_CONTENT {
        return None;
    }
    let distinct: Vec<u32> = {
        let mut seen = HashSet::new();
        pstems
            .iter()
            .copied()
            .filter(|s| *s != NONE && seen.insert(*s))
            .collect()
    };
    let need = ((n as f64) * PATCH_OVERLAP).ceil() as usize;
    if distinct.len() < MIN_SHARED.min(need) {
        return None;
    }
    // Hits per text: (content position, stem slot).
    let mut per_text: HashMap<u32, Vec<(u32, u16)>> = HashMap::new();
    for (slot, s) in distinct.iter().enumerate() {
        if let Some(v) = index.stems.get(s) {
            if v.len() > MAX_SEED_HITS {
                continue;
            }
            for &(d, cp) in v {
                per_text.entry(d).or_default().push((cp, slot as u16));
            }
        }
    }
    let width = (n + n / 2 + 3) as u32;
    // Best window per text by distinct stems covered.
    let mut candidates: Vec<(usize, u32, u32, u32)> = Vec::new(); // (covered, text, from cp, to cp)
    let mut texts: Vec<u32> = per_text.keys().copied().collect();
    texts.sort_unstable();
    for d in texts {
        let hits = per_text.get_mut(&d).expect("present");
        hits.sort_unstable();
        let mut count = vec![0u32; distinct.len()];
        let mut covered = 0usize;
        let mut lo = 0;
        let mut best = (0usize, 0u32, 0u32);
        for hi in 0..hits.len() {
            let (cp, slot) = hits[hi];
            if count[slot as usize] == 0 {
                covered += 1;
            }
            count[slot as usize] += 1;
            while hits[lo].0 + width <= cp {
                let s = hits[lo].1 as usize;
                count[s] -= 1;
                if count[s] == 0 {
                    covered -= 1;
                }
                lo += 1;
            }
            if covered > best.0 {
                best = (covered, hits[lo].0, cp);
            }
        }
        if best.0 >= MIN_SHARED.min(need) && best.0 * 2 >= n {
            candidates.push((best.0, d, best.1, best.2));
        }
    }
    candidates.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    let mut best: Option<RawMatch> = None;
    for &(_, d, from, to) in candidates.iter().take(4) {
        let m = measure(index, toks, a, b, d, from, to);
        let better = match (&m, &best) {
            (Some(m), Some(b)) => (m.shared, m.in_order) > (b.shared, b.in_order),
            (Some(_), None) => true,
            _ => false,
        };
        if better {
            best = m;
        }
    }
    best
}

fn lcs(a: &[u32], b: &[u32]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    let mut cur = vec![0usize; b.len() + 1];
    for x in a {
        for (j, y) in b.iter().enumerate() {
            cur[j + 1] = if x == y {
                prev[j] + 1
            } else {
                prev[j + 1].max(cur[j])
            };
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Shared and in-order counts of the sentence against the content window `[from, to]` of text `d`.
fn measure(index: &Index, toks: &[Tok], a: usize, b: usize, d: u32, from: u32, to: u32) -> Option<RawMatch> {
    let src = &index.texts[d as usize];
    let s0 = src.content[from as usize] as usize;
    let s1 = src.content[to as usize] as usize + 1;
    let window = &src.toks[s0..s1];
    let mut avail: HashMap<u32, u32> = HashMap::new();
    for t in window.iter().filter(|t| t.content) {
        *avail.entry(t.stem).or_insert(0) += 1;
    }
    let sent = &toks[a..b];
    let n = sent.iter().filter(|t| t.content).count();
    let mut matched_p: Vec<u32> = Vec::new();
    let mut matched_stems: HashSet<u32> = HashSet::new();
    for t in sent.iter().filter(|t| t.content) {
        if let Some(c) = avail.get_mut(&t.stem) {
            if *c > 0 && t.stem != NONE {
                *c -= 1;
                matched_p.push(t.stem);
                matched_stems.insert(t.stem);
            }
        }
    }
    let shared = matched_p.len();
    let overlap = shared as f64 / n as f64;
    if shared < MIN_SHARED || overlap < PATCH_OVERLAP {
        return None;
    }
    let src_seq: Vec<u32> = window
        .iter()
        .filter(|t| t.content && matched_stems.contains(&t.stem))
        .map(|t| t.stem)
        .collect();
    let in_order = lcs(&matched_p, &src_seq);
    let kind = if overlap >= EDIT_OVERLAP && in_order as f64 >= EDIT_ORDER * shared as f64 {
        Kind::Edited
    } else {
        Kind::Patchwriting
    };
    let wnorms: HashSet<u32> = window.iter().map(|t| t.norm).collect();
    let pnorms: HashSet<u32> = sent.iter().map(|t| t.norm).collect();
    let pstems: HashSet<u32> = sent.iter().filter(|t| t.content).map(|t| t.stem).collect();
    let mark = |t: &Tok, norms: &HashSet<u32>, stems: &HashSet<u32>| {
        if t.norm != NONE && norms.contains(&t.norm) {
            Mark::Same
        } else if t.content && t.stem != NONE && stems.contains(&t.stem) {
            Mark::Form
        } else {
            Mark::Different
        }
    };
    Some(RawMatch {
        kind,
        p0: a as u32,
        p1: b as u32,
        text: d,
        s0: s0 as u32,
        s1: s1 as u32,
        paper_marks: sent.iter().map(|t| mark(t, &wnorms, &matched_stems)).collect(),
        source_marks: window.iter().map(|t| mark(t, &pnorms, &pstems)).collect(),
        content_words: n as u32,
        shared: shared as u32,
        in_order: in_order as u32,
    })
}

// ---------------------------------------------------------------------------------------------
// Meaning (vectors from an embedding model)

/// Cosine similarity (vectors need not be normalised).
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut d, mut na, mut nb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        d += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        d / (na.sqrt() * nb.sqrt())
    }
}

/// For each paper vector, the closest passage vector at or above `threshold`: (paper, passage,
/// similarity).
pub fn meaning_pairs(paper: &[Vec<f32>], passages: &[Vec<f32>], threshold: f32) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    for (i, p) in paper.iter().enumerate() {
        let mut best: Option<(usize, f32)> = None;
        for (j, q) in passages.iter().enumerate() {
            let c = cosine(p, q);
            if c >= threshold && best.is_none_or(|(_, b)| c > b) {
                best = Some((j, c));
            }
        }
        if let Some((j, c)) = best {
            out.push((i, j, c));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norms(t: &str) -> Vec<String> {
        words(t).into_iter().map(|w| w.norm).collect()
    }

    #[test]
    fn words_are_normalised_for_case_typography_lookalikes_and_pdf_hyphens() {
        assert_eq!(norms("The \u{FB01}rst “Study”"), ["the", "first", "study"]);
        // Cyrillic о and е inside a Latin word.
        assert_eq!(norms("p\u{043E}w\u{0435}r"), ["power"]);
        assert_eq!(
            norms("infor-\nmation and self-esteem"),
            ["information", "and", "selfesteem"]
        );
        assert_eq!(norms("naïve café"), ["naive", "cafe"]);
        assert_eq!(norms("don't"), ["dont"]);
        // A hyphen with spaces around it on one line is a dash, not a join.
        assert_eq!(norms("cause - effect"), ["cause", "effect"]);
        // Places point at the original bytes.
        let w = words("a  \u{FB01}ne day");
        assert_eq!(
            &"a  \u{FB01}ne day"[w[1].start as usize..w[1].end as usize],
            "\u{FB01}ne"
        );
    }

    #[test]
    fn stems_meet_across_endings() {
        assert_eq!(stem("studies"), stem("study"));
        assert_eq!(stem("used"), stem("using"));
        assert_eq!(stem("uses"), stem("use"));
        assert_eq!(stem("significantly"), stem("significant"));
        assert_eq!(stem("organisation"), stem("organization"));
        assert_ne!(stem("policy"), stem("police"));
    }

    #[test]
    fn faithful_keeps_case_and_punctuation_but_not_pdf_artefacts() {
        assert_eq!(faithful("infor-\n mation  “x”"), "information \"x\"");
        assert_ne!(faithful("The Cat"), faithful("the cat"));
    }

    #[test]
    fn sentences_split_at_full_stops_but_not_abbreviations() {
        let t = "Smith et al. found this, e.g. here. Then J. Doe disagreed! Done";
        let toks: Vec<Tok> = words(t)
            .into_iter()
            .map(|w| Tok {
                norm: 0,
                stem: 0,
                content: w.content,
                start: w.start,
                end: w.end,
            })
            .collect();
        let s = sentences(t, &toks);
        assert_eq!(s.len(), 3, "{s:?}");
    }

    #[test]
    fn exact_and_paraphrase_matches() {
        let src = "In short, climate change is expected to increase the frequency of extreme heat events across most \
                   inhabited regions of the planet during the coming decades.";
        let idx = Index::build(vec![src.to_string()]);
        // Exact copy.
        let p = "As noted, climate change is expected to increase the frequency of extreme heat events.";
        let t = idx.toks(p);
        let m = match_passage(&idx, p, &t);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].kind, Kind::Exact);
        assert_eq!(m[0].words(), 12);
        // Patchwriting: words swapped and moved.
        let p = "Across most inhabited regions, the coming decades will see extreme heat events grow in frequency because of climate change.";
        let t = idx.toks(p);
        let m = match_passage(&idx, p, &t);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].kind, Kind::Patchwriting);
        // Own words: nothing.
        let p = "Warmer summers worry farmers, who now plant earlier and irrigate more often than before.";
        let t = idx.toks(p);
        assert!(match_passage(&idx, p, &t).is_empty());
    }

    #[test]
    fn meaning_pairs_take_the_closest_above_the_threshold() {
        let p = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        let q = vec![vec![0.9, 0.1], vec![-1.0, 0.0]];
        let r = meaning_pairs(&p, &q, 0.8);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].0, r[0].1), (0, 0));
    }
}
