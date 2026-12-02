//! The deeper grammar pass: Harper's curated rules (Apache-2.0), run on this computer, one
//! passage at a time. Spelling and the checks Folio does itself are turned off here so nothing is
//! reported twice.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use harper_core::linting::{LintGroup, Suggestion};
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};

use crate::text::{CITE, NOTE};
use crate::Found;

/// Harper rules Folio replaces with its own (with academic explanations) or that do not fit a
/// paper (Markdown or code conventions).
const OFF: &[&str] = &[
    "SpellCheck",
    "AvoidContractions",
    "RepeatedWords",
    "AnA",
    "Spaces",
    "LongSentences",
    "BoringWords",
    "UnclosedQuotes",
    "SentenceCapitalization",
    "Dashes",
    "Ellipsis",
    "ExpandMinimum",
    "NumberSuffixCapitalization",
    "CorrectNumberSuffix",
    "AvoidCurses",
    "Hedging",
    "WeaselWords",
    "Adverbs",
    "PassiveVoice",
];

pub struct Deep {
    dict: Arc<FstDictionary>,
    pool: Mutex<Vec<(u8, LintGroup)>>,
}

fn dialect_code(d: Dialect) -> u8 {
    d as u8
}

fn new_group(dict: &Arc<FstDictionary>, dialect: Dialect) -> LintGroup {
    let mut g = LintGroup::new_curated(dict.clone(), dialect);
    for k in OFF {
        g.config.set_rule_enabled(*k, false);
    }
    g
}

static DESCRIPTIONS: OnceLock<HashMap<String, String>> = OnceLock::new();

impl Deep {
    pub fn new(dict: Arc<FstDictionary>) -> Deep {
        Deep {
            dict,
            pool: Mutex::new(Vec::new()),
        }
    }

    fn take(&self, dialect: Dialect) -> LintGroup {
        let code = dialect_code(dialect);
        let found = self
            .pool
            .lock()
            .ok()
            .and_then(|mut p| p.iter().position(|(c, _)| *c == code).map(|i| p.swap_remove(i).1));
        found.unwrap_or_else(|| new_group(&self.dict, dialect))
    }

    fn give(&self, dialect: Dialect, g: LintGroup) {
        if let Ok(mut p) = self.pool.lock() {
            p.push((dialect_code(dialect), g));
        }
    }

    /// Harper's description of one of its rules (plain text).
    pub fn description(&self, key: &str) -> Option<String> {
        let map = DESCRIPTIONS.get_or_init(|| {
            let g = new_group(&self.dict, Dialect::American);
            g.all_descriptions()
                .into_iter()
                .map(|(k, v)| (k.to_string(), plain(v)))
                .collect()
        });
        map.get(key).cloned()
    }

    /// Check passages, in parallel on this computer's cores.
    pub fn check(&self, texts: &[&[char]], dialect: Dialect) -> Vec<Vec<Found>> {
        if texts.is_empty() {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(texts.len());
        let chunk = texts.len().div_ceil(threads);
        let mut results: Vec<Vec<Found>> = vec![Vec::new(); texts.len()];
        std::thread::scope(|s| {
            let handles: Vec<_> = texts
                .chunks(chunk)
                .enumerate()
                .map(|(ci, part)| {
                    s.spawn(move || {
                        let mut g = self.take(dialect);
                        let out: Vec<(usize, Vec<Found>)> = part
                            .iter()
                            .enumerate()
                            .map(|(i, t)| (ci * chunk + i, lint(&mut g, &self.dict, t)))
                            .collect();
                        self.give(dialect, g);
                        out
                    })
                })
                .collect();
            for h in handles {
                if let Ok(out) = h.join() {
                    for (i, f) in out {
                        results[i] = f;
                    }
                }
            }
        });
        results
    }
}

fn lint(g: &mut LintGroup, dict: &Arc<FstDictionary>, text: &[char]) -> Vec<Found> {
    // Citations and footnotes read as a short number so the sentence around them parses.
    let source: Vec<char> = text
        .iter()
        .map(|&c| if c == CITE || c == NOTE { '0' } else { c })
        .collect();
    let s: String = source.iter().collect();
    let doc = Document::new_plain_english(&s, dict);
    let mut out = Vec::new();
    for (rule, lints) in g.organized_lints(&doc) {
        for l in lints {
            let (a, b) = (l.span.start, l.span.end);
            if b <= a || b > source.len() {
                continue;
            }
            let original: String = source[a..b].iter().collect();
            let suggestions = l
                .suggestions
                .iter()
                .map(|sg| match sg {
                    Suggestion::ReplaceWith(v) => v.iter().collect(),
                    Suggestion::InsertAfter(v) => format!("{original}{}", v.iter().collect::<String>()),
                    Suggestion::Remove => String::new(),
                })
                .filter(|x: &String| x != &original)
                .take(3)
                .collect();
            out.push(Found {
                start: a,
                end: b,
                rule: format!("harper:{rule}"),
                message: plain(&l.message),
                suggestions,
                ..Default::default()
            });
            if let Some(last) = out.last_mut() {
                last.external = Some(crate::catalog::harper_kind(l.lint_kind));
                // A second opinion: shown as "worth a look" (ADR-0050).
                last.maybe = true;
            }
        }
    }
    out
}

/// Harper writes messages in Markdown; Folio shows plain words with quotation marks.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut open = true;
    for c in s.chars() {
        if c == '`' {
            out.push(if open { '\u{201C}' } else { '\u{201D}' });
            open = !open;
        } else if c != '*' {
            out.push(c);
        }
    }
    out
}
