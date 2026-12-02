//! # Folio's writing checker
//!
//! Deterministic and fully offline: the same text and settings always give the same issues, and
//! nothing leaves the computer. Two passes:
//!
//! * **Fast** (every keystroke pause): Folio's own rules — spelling against Harper's bundled
//!   English dictionary plus the project's words, grammar, punctuation, academic style,
//!   readability and evidence checks — per passage, cached by the passage's text, then the
//!   paper-wide consistency checks.
//! * **Deep** (asked for after the fast pass answers): Harper's grammar rules
//!   ([harper-core](https://github.com/automattic/harper), Apache-2.0), also per passage and cached.
//!
//! Quoted words are never corrected: any issue inside a quotation (or a block quotation) is
//! dropped unless the rule is about the quotation itself. Fixes are only ever suggestions; the
//! student applies them.

mod catalog;
mod deep;
mod document;
mod lists;
mod readability;
mod rules;
mod spell;
mod text;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use csm::{
    DocumentStyle, ParagraphStats, WritingBlockKind, WritingCategory, WritingDialect, WritingIssue,
    WritingReport, WritingRuleInfo, WritingSegment, WritingSeverity,
};
use harper_core::spell::FstDictionary;
use sha2::{Digest, Sha256};

pub use catalog::{Rule, RULES};
pub use text::{CITE, NOTE};

/// The engine named in reports.
pub const ENGINE: &str =
    "Folio writing rules with Harper 3.2.0 (dictionary and grammar rules, Apache-2.0), on this computer";

/// One thing found, in char offsets of the passage.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub rule: String,
    pub message: String,
    pub suggestions: Vec<String>,
    /// Harper's kind, for Harper's rules.
    pub harper_kind: Option<harper_core::linting::LintKind>,
}

/// What the student chose for this paper and project.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub style: DocumentStyle,
    pub dialect: WritingDialect,
    /// The project's dictionary, lower case: the student's words and words from the sources.
    pub words: Arc<HashSet<String>>,
    pub rules_off: HashSet<String>,
    pub rules_on: HashSet<String>,
    /// Ignored once: (segment id, rule, flagged words).
    pub ignored: HashSet<(String, String, String)>,
}

impl Options {
    fn enabled(&self, rule: &str) -> bool {
        if self.rules_off.contains(rule) {
            return false;
        }
        if self.rules_on.contains(rule) {
            return true;
        }
        catalog::rule(rule).is_none_or(|r| r.default_on(self.style))
    }
}

struct SegResult {
    text: text::Text,
    found: Vec<Found>,
    facts: document::Facts,
    stats: Option<ParagraphStats>,
}

const CACHE_MAX: usize = 20_000;

pub struct Checker {
    dict: Arc<FstDictionary>,
    deep: deep::Deep,
    fast_cache: Mutex<HashMap<u64, Arc<SegResult>>>,
    deep_cache: Mutex<HashMap<u64, Arc<Vec<Found>>>>,
}

static SHARED: OnceLock<Checker> = OnceLock::new();

fn hash_of(parts: &[&dyn HashPart]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        p.feed(&mut h);
    }
    h.finish()
}

trait HashPart {
    fn feed(&self, h: &mut std::collections::hash_map::DefaultHasher);
}
impl<T: Hash> HashPart for T {
    fn feed(&self, h: &mut std::collections::hash_map::DefaultHasher) {
        self.hash(h)
    }
}

fn words_fingerprint(words: &HashSet<String>) -> u64 {
    let mut v: Vec<&String> = words.iter().collect();
    v.sort();
    hash_of(&[&v])
}

fn style_code(s: DocumentStyle) -> u8 {
    match s {
        DocumentStyle::Apa7 => 0,
        DocumentStyle::Mla9 => 1,
        DocumentStyle::Chicago17 => 2,
        DocumentStyle::Ieee => 3,
    }
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    pub fn new() -> Checker {
        let dict = FstDictionary::curated();
        Checker {
            deep: deep::Deep::new(dict.clone()),
            dict,
            fast_cache: Mutex::new(HashMap::new()),
            deep_cache: Mutex::new(HashMap::new()),
        }
    }

    /// One checker per process (the dictionary takes a moment to load).
    pub fn shared() -> &'static Checker {
        SHARED.get_or_init(Checker::new)
    }

    /// Load the dictionary and grammar models now (call from a background thread at start-up).
    pub fn warm() {
        let c = Checker::shared();
        let seg = WritingSegment {
            segment_id: "warm".into(),
            kind: WritingBlockKind::Paragraph,
            level: None,
            text: "Folio checks this sentence once at start-up.".into(),
        };
        let _ = c.check(std::slice::from_ref(&seg), &Options::default(), true);
        let _ = c.deep.description("SpellCheck");
    }

    /// Whether a word is in the bundled dictionary (any capitalisation).
    pub fn knows(&self, word: &str) -> bool {
        use harper_core::spell::Dictionary;
        self.dict.contains_word_str(word)
    }

    /// Information about a rule, Folio's or Harper's.
    pub fn rule_info(&self, id: &str, style: DocumentStyle) -> Option<WritingRuleInfo> {
        if let Some(r) = catalog::rule(id) {
            return Some(r.info(style));
        }
        let key = id.strip_prefix("harper:")?;
        let explanation = self.deep.description(key)?;
        Some(WritingRuleInfo {
            id: id.into(),
            category: WritingCategory::Grammar,
            severity: WritingSeverity::Suggestion,
            title: split_camel(key),
            explanation,
            why: catalog::harper_why(WritingCategory::Grammar).into(),
            default_on: true,
            engine: "harper".into(),
        })
    }

    fn segment(&self, s: &WritingSegment, opts: &Options, wfp: u64) -> (Arc<SegResult>, bool) {
        let key = hash_of(&[
            &s.text,
            &s.kind,
            &s.level,
            &style_code(opts.style),
            &wfp,
            &s.segment_id,
        ]);
        if let Some(r) = self.fast_cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return (r, true);
        }
        let t = text::Text::new(&s.text);
        let mut cx = rules::Ctx {
            t: &t,
            kind: s.kind,
            level: s.level,
            style: opts.style,
            out: Vec::new(),
        };
        rules::run(&mut cx);
        let mut found = cx.out;
        let mut dialect_words = Vec::new();
        if !matches!(s.kind, WritingBlockKind::Blockquote) {
            spell::check(&t, &self.dict, &opts.words, &mut found, &mut dialect_words);
        }
        let stats = matches!(s.kind, WritingBlockKind::Paragraph | WritingBlockKind::ListItem)
            .then(|| readability::run(&t, &s.segment_id, &mut found));
        let mut facts = document::facts(&t, s.kind, opts.style);
        facts.dialect_words = dialect_words;
        let r = Arc::new(SegResult {
            text: t,
            found,
            facts,
            stats,
        });
        if let Ok(mut c) = self.fast_cache.lock() {
            if c.len() > CACHE_MAX {
                c.clear();
            }
            c.insert(key, r.clone());
        }
        (r, false)
    }

    /// Check a paper's passages, in paper order.
    pub fn check(&self, segments: &[WritingSegment], opts: &Options, deep: bool) -> WritingReport {
        let started = Instant::now();
        let wfp = words_fingerprint(&opts.words);
        let mut reused = 0u32;
        let results: Vec<Arc<SegResult>> = segments
            .iter()
            .map(|s| {
                let (r, hit) = self.segment(s, opts, wfp);
                reused += u32::from(hit);
                r
            })
            .collect();
        let segs: Vec<document::Seg<'_>> = segments
            .iter()
            .zip(&results)
            .map(|(s, r)| document::Seg {
                kind: s.kind,
                facts: &r.facts,
                text: &r.text,
            })
            .collect();
        let resolved = document::resolve_dialect(opts.dialect, &segs);
        let paper = document::run(&segs, opts.style, opts.dialect, resolved);

        // The deeper pass: body text only, cached per passage text and variety.
        let mut deep_found: Vec<Arc<Vec<Found>>> =
            (0..segments.len()).map(|_| Arc::new(Vec::new())).collect();
        if deep {
            let hdialect = if resolved == WritingDialect::Uk {
                harper_core::Dialect::British
            } else {
                harper_core::Dialect::American
            };
            let mut todo: Vec<(usize, u64)> = Vec::new();
            for (i, s) in segments.iter().enumerate() {
                if !matches!(
                    s.kind,
                    WritingBlockKind::Paragraph | WritingBlockKind::ListItem | WritingBlockKind::Caption
                ) {
                    continue;
                }
                let key = hash_of(&[&s.text, &(hdialect as u8)]);
                match self.deep_cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
                    Some(r) => deep_found[i] = r,
                    None => todo.push((i, key)),
                }
            }
            let texts: Vec<&[char]> = todo
                .iter()
                .map(|(i, _)| results[*i].text.chars.as_slice())
                .collect();
            let out = self.deep.check(&texts, hdialect);
            if let Ok(mut c) = self.deep_cache.lock() {
                if c.len() > CACHE_MAX {
                    c.clear();
                }
                for ((i, key), f) in todo.iter().zip(out) {
                    let f = Arc::new(f);
                    c.insert(*key, f.clone());
                    deep_found[*i] = f;
                }
            }
        }

        let uk = resolved == WritingDialect::Uk;
        let mut issues = Vec::new();
        let mut hidden = 0u32;
        let mut used: Vec<String> = Vec::new();
        for (i, s) in segments.iter().enumerate() {
            let r = &results[i];
            let mut all: Vec<Found> = r.found.iter().cloned().chain(paper[i].iter().cloned()).collect();
            let folio_ranges: Vec<(usize, usize)> = all.iter().map(|f| (f.start, f.end)).collect();
            for f in deep_found[i].iter() {
                // Folio's own finding wins where both report the same words.
                if !folio_ranges.iter().any(|&(a, b)| f.start < b && f.end > a) {
                    all.push(f.clone());
                }
            }
            let mut kept = finish(&r.text, s, all);
            let utf16 = text::utf16_offsets(&r.text.chars);
            let mut seen_keys: HashMap<String, u32> = HashMap::new();
            for f in kept.drain(..) {
                let flagged = r.text.slice(f.start, f.end);
                if !opts.enabled(&f.rule) {
                    hidden += 1;
                    continue;
                }
                if opts
                    .ignored
                    .contains(&(s.segment_id.clone(), f.rule.clone(), flagged.clone()))
                {
                    hidden += 1;
                    continue;
                }
                let (category, severity) = match f.harper_kind {
                    Some(k) => catalog::harper_kind(k),
                    None => match catalog::rule(&f.rule) {
                        Some(r) => (r.category, r.severity),
                        None => continue,
                    },
                };
                let base = format!("{}\u{1f}{}\u{1f}{}", s.segment_id, f.rule, flagged);
                let n = seen_keys.entry(base.clone()).or_insert(0);
                *n += 1;
                let key = hex::encode(&Sha256::digest(format!("{base}\u{1f}{n}").as_bytes())[..12]);
                if !used.contains(&f.rule) {
                    used.push(f.rule.clone());
                }
                issues.push(WritingIssue {
                    key,
                    segment_id: s.segment_id.clone(),
                    start: utf16[f.start.min(r.text.chars.len())],
                    end: utf16[f.end.min(r.text.chars.len())],
                    rule: f.rule,
                    category,
                    severity,
                    message: f.message,
                    flagged,
                    suggestions: f.suggestions.iter().map(|x| lists::localise(x, uk)).collect(),
                });
            }
        }
        let mut rules: Vec<WritingRuleInfo> = Vec::new();
        for id in used {
            if let Some(mut info) = self.rule_info(&id, opts.style) {
                if let Some(iss) = issues.iter().find(|x| x.rule == id) {
                    info.category = iss.category;
                    info.severity = iss.severity;
                    if info.engine == "harper" {
                        info.why = catalog::harper_why(iss.category).into();
                    }
                }
                rules.push(info);
            }
        }
        let paragraphs = results.iter().filter_map(|r| r.stats.clone()).collect();
        WritingReport {
            issues,
            paragraphs,
            rules,
            style: opts.style,
            dialect: resolved,
            deep,
            checked: segments.len() as u32 - reused,
            reused,
            elapsed_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            hidden,
            engine: ENGINE.into(),
        }
    }
}

/// Drop what falls inside quotations, then overlapping duplicates; order by position.
fn finish(t: &text::Text, s: &WritingSegment, mut all: Vec<Found>) -> Vec<Found> {
    let quoted_rule = |id: &str| catalog::rule(id).is_some_and(|r| r.in_quotes);
    all.retain(|f| {
        if quoted_rule(&f.rule) {
            return true;
        }
        if s.kind == WritingBlockKind::Blockquote {
            return false;
        }
        !t.in_quote(f.start, f.end)
    });
    let priority = |f: &Found| -> u8 {
        if f.harper_kind.is_some() {
            return 9;
        }
        match catalog::rule(&f.rule).map(|r| r.category) {
            Some(WritingCategory::Spelling) => 0,
            Some(WritingCategory::Grammar) => 1,
            Some(WritingCategory::Punctuation) => 2,
            Some(WritingCategory::Consistency) => 3,
            Some(WritingCategory::Evidence) => 4,
            Some(WritingCategory::Style) => 5,
            _ => 6,
        }
    };
    all.sort_by(|a, b| (a.start, priority(a), b.end).cmp(&(b.start, priority(b), a.end)));
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        let dup = out.iter().any(|g| {
            (g.rule == f.rule && f.start < g.end && f.end > g.start)
                || (g.start == f.start
                    && g.end == f.end
                    && !f.suggestions.is_empty()
                    && g.suggestions == f.suggestions)
        });
        if !dup {
            out.push(f);
        }
    }
    out
}

fn split_camel(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Every Folio rule, for the settings list.
pub fn catalogue(style: DocumentStyle) -> Vec<WritingRuleInfo> {
    RULES.iter().map(|r| r.info(style)).collect()
}

/// Words worth accepting from a project's source texts: words that appear at least twice, or
/// capitalised names, and that the dictionary does not already know.
pub fn source_words<'a>(texts: impl Iterator<Item = &'a str>, limit: usize) -> HashSet<String> {
    let checker = Checker::shared();
    let mut counts: HashMap<String, u32> = HashMap::new();
    for t in texts {
        for w in t.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '\u{2019}' || c == '-')) {
            let w = w.trim_matches(|c: char| c == '\'' || c == '\u{2019}' || c == '-');
            let n = w.chars().count();
            if !(3..=40).contains(&n) {
                continue;
            }
            *counts.entry(w.to_string()).or_insert(0) += 1;
        }
    }
    let mut out = HashSet::new();
    for (w, n) in counts {
        let capital = w.chars().next().is_some_and(char::is_uppercase);
        if (n >= 2 || capital) && !checker.knows(&w) {
            out.insert(w.to_lowercase());
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}
