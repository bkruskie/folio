//! # Folio's writing checker
//!
//! Deterministic and fully offline: the same text and settings always give the same issues, and
//! nothing leaves the computer. Two passes:
//!
//! * **Fast** (every keystroke pause): Folio's own engine — its tokenizer, sentence splitter,
//!   part-of-speech tagger, grammar rules and word list (SCOWL, see `data/`) plus the project's
//!   words, punctuation, academic style, readability and evidence checks — per passage, cached by
//!   the passage's text, then the paper-wide consistency checks.
//! * **Deep** (optional, cargo feature `harper`, asked for after the fast pass answers): Harper's
//!   grammar rules ([harper-core](https://github.com/automattic/harper), Apache-2.0), also per
//!   passage and cached; with Harper chosen, spelling uses Harper's dictionary too.
//!   [`Engine::Own`] is the default: Folio's engine alone. Turning on [`HARPER_SWITCH`] for a paper
//!   adds Harper as a second opinion.
//!
//! Quoted words are never corrected: any issue inside a quotation (or a block quotation) is
//! dropped unless the rule is about the quotation itself. Fixes are only ever suggestions; the
//! student applies them.

mod catalog;
pub mod context;
#[cfg(feature = "harper")]
mod deep;
mod document;
mod fixes;
mod grammar;
mod lexicon;
mod lists;
mod readability;
mod rules;
mod sound;
mod spell;
mod tagger;
mod text;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use csm::{
    DocumentStyle, ParagraphStats, WritingBlockKind, WritingCategory, WritingConfidence, WritingDialect,
    WritingIssue, WritingReport, WritingRuleInfo, WritingSegment, WritingSeverity,
};
use sha2::{Digest, Sha256};

pub use catalog::{Rule, RULES};
pub use text::{CITE, NOTE};

/// The engine named in reports when Harper is used too.
pub const ENGINE: &str =
    "Folio writing rules with Harper 3.2.0 (dictionary and grammar rules, Apache-2.0), on this computer";
/// The engine named in reports when Folio's own engine works alone.
pub const ENGINE_OWN: &str =
    "Folio's own writing engine (its grammar rules and the SCOWL English word list), on this computer";

/// The per-paper switch (a rule id for `writing.rule.set`): turned off, Folio's own engine checks
/// the paper alone, without Harper's dictionary and grammar rules.
pub const HARPER_SWITCH: &str = "harper_engine";

/// One thing found, in char offsets of the passage.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub rule: String,
    pub message: String,
    pub suggestions: Vec<String>,
    /// Category and severity given by another engine (Harper's rules), not Folio's catalogue.
    pub external: Option<(WritingCategory, WritingSeverity)>,
    /// Low confidence: the words could be read more than one way, so the finding is shown as
    /// "worth a look" rather than as a problem (ADR-0050).
    pub maybe: bool,
}

/// Whether Harper's crates are compiled in (cargo feature `harper`).
pub const HARPER: bool = cfg!(feature = "harper");

/// Which engines check the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Folio's own engine only: its tokenizer, tagger, grammar rules and word list.
    Own,
    /// Folio's own engine, with Harper's dictionary for spelling and Harper's grammar rules as a
    /// second ("deep") pass. Falls back to [`Engine::Own`] when the `harper` feature is off.
    WithHarper,
}

impl Default for Engine {
    /// Folio's own engine alone (owner's decision, Dec 4 2026: fewer wrong flags). Harper is an
    /// opt-in second opinion per paper ([`HARPER_SWITCH`] in `rules_on`).
    fn default() -> Self {
        Engine::Own
    }
}

/// What the student chose for this paper and project.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub engine: Engine,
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
    /// The engine after the paper's own switch.
    pub fn effective_engine(&self) -> Engine {
        if !HARPER || self.rules_off.contains(HARPER_SWITCH) {
            Engine::Own
        } else if self.rules_on.contains(HARPER_SWITCH) {
            Engine::WithHarper
        } else {
            self.engine
        }
    }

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
    own: spell::Own,
    #[cfg(feature = "harper")]
    harper: spell::harper::HarperDict,
    #[cfg(feature = "harper")]
    deep: deep::Deep,
    fast_cache: Mutex<HashMap<u64, Arc<SegResult>>>,
    #[cfg_attr(not(feature = "harper"), allow(dead_code))]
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
        #[cfg(feature = "harper")]
        let dict = harper_core::spell::FstDictionary::curated();
        Checker {
            own: spell::Own::get(),
            #[cfg(feature = "harper")]
            deep: deep::Deep::new(dict.clone()),
            #[cfg(feature = "harper")]
            harper: spell::harper::HarperDict(dict),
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
        #[cfg(feature = "harper")]
        let _ = c.deep.description("SpellCheck");
    }

    /// Whether a word is in Folio's own word list (any capitalisation).
    pub fn knows(&self, word: &str) -> bool {
        use spell::Dict;
        self.own.contains(word) || self.own.contains(&word.to_lowercase())
    }

    fn dict(&self, engine: Engine) -> &dyn spell::Dict {
        #[cfg(feature = "harper")]
        if engine == Engine::WithHarper {
            return &self.harper;
        }
        let _ = engine;
        &self.own
    }

    /// Information about a rule, Folio's or Harper's.
    pub fn rule_info(&self, id: &str, style: DocumentStyle) -> Option<WritingRuleInfo> {
        if let Some(r) = catalog::rule(id) {
            return Some(r.info(style));
        }
        if id == HARPER_SWITCH && HARPER {
            return Some(harper_switch_info());
        }
        self.harper_rule_info(id)
    }

    #[cfg(not(feature = "harper"))]
    fn harper_rule_info(&self, _id: &str) -> Option<WritingRuleInfo> {
        None
    }

    #[cfg(feature = "harper")]
    fn harper_rule_info(&self, id: &str) -> Option<WritingRuleInfo> {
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
        let engine = opts.effective_engine();
        let key = hash_of(&[
            &(engine == Engine::Own),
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
            spell::check(&t, self.dict(engine), &opts.words, &mut found, &mut dialect_words);
        }
        fixes::verify(
            &t,
            s.kind,
            s.level,
            opts.style,
            self.dict(engine),
            &opts.words,
            &mut found,
        );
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

    #[cfg(feature = "harper")]
    fn deep_pass(
        &self,
        segments: &[WritingSegment],
        results: &[Arc<SegResult>],
        resolved: WritingDialect,
        deep_found: &mut [Arc<Vec<Found>>],
    ) {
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

    /// Harper alone on these passages (its dictionary and its grammar rules, none of Folio's
    /// rules): for measuring the engines against each other (`tests/grammar_compare.rs`).
    /// Empty when Harper is not compiled in.
    #[doc(hidden)]
    pub fn harper_only(&self, segments: &[WritingSegment], opts: &Options) -> Vec<WritingIssue> {
        #[cfg_attr(not(feature = "harper"), allow(unused_mut))]
        let mut issues = Vec::new();
        #[cfg(feature = "harper")]
        for s in segments {
            let t = text::Text::new(&s.text);
            let mut found = Vec::new();
            spell::check(&t, &self.harper, &opts.words, &mut found, &mut Vec::new());
            let hd = if opts.dialect == WritingDialect::Uk {
                harper_core::Dialect::British
            } else {
                harper_core::Dialect::American
            };
            found.extend(self.deep.check(&[t.chars.as_slice()], hd).into_iter().flatten());
            let utf16 = text::utf16_offsets(&t.chars);
            for f in finish(&t, s, found) {
                let (category, severity) = f
                    .external
                    .unwrap_or((WritingCategory::Spelling, WritingSeverity::Error));
                issues.push(WritingIssue {
                    key: String::new(),
                    segment_id: s.segment_id.clone(),
                    start: utf16[f.start.min(t.chars.len())],
                    end: utf16[f.end.min(t.chars.len())],
                    flagged: t.slice(f.start, f.end),
                    rule: f.rule,
                    category,
                    severity,
                    confidence: if f.maybe {
                        WritingConfidence::Low
                    } else {
                        WritingConfidence::High
                    },
                    message: f.message,
                    previews: Vec::new(),
                    suggestions: f.suggestions,
                });
            }
        }
        #[cfg(not(feature = "harper"))]
        let _ = (segments, opts);
        issues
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
        #[cfg_attr(not(feature = "harper"), allow(unused_mut))]
        let mut deep_found: Vec<Arc<Vec<Found>>> =
            (0..segments.len()).map(|_| Arc::new(Vec::new())).collect();
        let engine = opts.effective_engine();
        #[cfg(feature = "harper")]
        if deep && engine == Engine::WithHarper {
            self.deep_pass(segments, &results, resolved, &mut deep_found);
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
                let (category, severity) = match f.external {
                    Some(k) => k,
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
                let previews = fixes::previews(&r.text, &f, uk);
                issues.push(WritingIssue {
                    key,
                    segment_id: s.segment_id.clone(),
                    start: utf16[f.start.min(r.text.chars.len())],
                    end: utf16[f.end.min(r.text.chars.len())],
                    rule: f.rule,
                    category,
                    severity,
                    confidence: if f.maybe {
                        WritingConfidence::Low
                    } else {
                        WritingConfidence::High
                    },
                    message: f.message,
                    flagged,
                    previews,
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
            deep: deep && engine == Engine::WithHarper,
            checked: segments.len() as u32 - reused,
            reused,
            elapsed_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            hidden,
            engine: if engine == Engine::Own { ENGINE_OWN } else { ENGINE }.into(),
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
        !t.in_quote(f.start, f.end) && !t.in_code(f.start, f.end)
    });
    let priority = |f: &Found| -> u8 {
        if f.external.is_some() {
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

#[cfg(feature = "harper")]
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

/// Every Folio rule, for the settings list (and, with Harper compiled in, the switch that turns
/// Harper's second opinion off for a paper).
pub fn catalogue(style: DocumentStyle) -> Vec<WritingRuleInfo> {
    let mut v: Vec<WritingRuleInfo> = RULES.iter().map(|r| r.info(style)).collect();
    if HARPER {
        v.push(harper_switch_info());
    }
    v
}

fn harper_switch_info() -> WritingRuleInfo {
    WritingRuleInfo {
        id: HARPER_SWITCH.into(),
        category: WritingCategory::Grammar,
        severity: WritingSeverity::Suggestion,
        title: "Harper's second opinion".into(),
        explanation: "Also use Harper (an open-source grammar checker, run on this computer): its dictionary for spelling and its grammar rules after Folio's. Off by default: Folio's own engine checks the paper alone, with fewer wrong flags.".into(),
        why: "Two engines catch more slips; one engine gives fewer, more predictable notes. Either way every change is yours.".into(),
        default_on: false,
        engine: "harper".into(),
    }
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
