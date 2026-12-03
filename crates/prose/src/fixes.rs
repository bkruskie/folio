//! Typed fixes (ADR-0050 §15): every finding offers at most three replacements, best first, and
//! each is shown as the whole sentence it would make. For grammar and punctuation findings, a
//! fix is offered only if Folio has checked it: with the fix applied, the sentence is no longer
//! flagged for that rule there, and no other rule (spelling, grammar, punctuation) finds anything
//! it did not find before. A fix that fails the check is dropped, never repaired.

use std::collections::{HashMap, HashSet};

use csm::{DocumentStyle, WritingBlockKind, WritingCategory};

use crate::text::Text;
use crate::{catalog, lists, rules, spell, Found};

/// The most fixes a finding offers.
pub const MAX_FIXES: usize = 3;

/// The character range of the sentence(s) holding `start..end`.
fn sentence_range(t: &Text, start: usize, end: usize) -> (usize, usize) {
    let mut a = start;
    let mut b = end;
    for s in &t.sentences {
        if s.start < end.max(start + 1) && s.end > start {
            a = a.min(s.start);
            b = b.max(s.end);
        }
    }
    (a.min(start), b.max(end).min(t.chars.len()))
}

fn counted(rule: &str) -> bool {
    catalog::rule(rule).is_some_and(|r| {
        matches!(
            r.category,
            WritingCategory::Spelling | WritingCategory::Grammar | WritingCategory::Punctuation
        )
    })
}

/// Folio's own grammar and punctuation findings on one sentence on its own. (Spelling is
/// checked on the fix's own words: the rest of the sentence does not change.)
fn findings(text: &str, kind: WritingBlockKind, level: Option<u8>, style: DocumentStyle) -> Vec<Found> {
    let t = Text::new(text);
    let mut cx = rules::Ctx {
        t: &t,
        kind,
        level,
        style,
        out: Vec::new(),
    };
    rules::run(&mut cx);
    let mut out = cx.out;
    out.retain(|f| counted(&f.rule) && !t.in_quote(f.start, f.end) && !t.in_code(f.start, f.end));
    out
}

/// Every word of a fix is one the dictionary (or the project's word list) knows.
fn spelled(fix: &str, dict: &dyn spell::Dict, words: &HashSet<String>) -> bool {
    fix.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '\u{2019}' || c == '-'))
        .filter(|w| !w.is_empty())
        .all(|w| {
            let l = w.to_lowercase();
            dict.contains(w) || dict.contains(&l) || words.contains(w) || words.contains(&l)
        })
}

/// Keep only the fixes of grammar and punctuation findings that Folio has checked, at most
/// [`MAX_FIXES`] per finding, without repeats. Other findings keep their first three. The
/// findings of each sentence before any fix are worked out once.
pub fn verify(
    t: &Text,
    kind: WritingBlockKind,
    level: Option<u8>,
    style: DocumentStyle,
    dict: &dyn spell::Dict,
    words: &HashSet<String>,
    found: &mut [Found],
) {
    let mut base: HashMap<(usize, usize), HashMap<String, usize>> = HashMap::new();
    for f in found.iter_mut() {
        let flagged = t.slice(f.start, f.end);
        let mut seen = HashSet::new();
        f.suggestions.retain(|x| *x != flagged && seen.insert(x.clone()));
        let check = f.external.is_none()
            && catalog::rule(&f.rule).is_some_and(|r| {
                matches!(
                    r.category,
                    WritingCategory::Grammar | WritingCategory::Punctuation
                )
            });
        if check && !f.suggestions.is_empty() {
            let (a, b) = sentence_range(t, f.start, f.end);
            let before: String = t.chars[a..f.start].iter().collect();
            let after: String = t.chars[f.end..b].iter().collect();
            let count = base.entry((a, b)).or_insert_with(|| {
                let original: String = t.chars[a..b].iter().collect();
                let mut m = HashMap::new();
                for g in findings(&original, kind, level, style) {
                    *m.entry(g.rule).or_insert(0) += 1;
                }
                m
            });
            let rule = f.rule.clone();
            f.suggestions.retain(|fix| {
                if !spelled(fix, dict, words) {
                    return false;
                }
                let fixed = format!("{before}{fix}{after}");
                let lo = before.chars().count();
                let hi = lo + fix.chars().count();
                let now = findings(&fixed, kind, level, style);
                // Still flagged for this rule where the fix went.
                if now.iter().any(|g| g.rule == rule && g.start <= hi && g.end >= lo) {
                    return false;
                }
                // Something new from another rule.
                let mut now_count: HashMap<&str, usize> = HashMap::new();
                for g in &now {
                    *now_count.entry(g.rule.as_str()).or_insert(0) += 1;
                }
                now_count
                    .iter()
                    .all(|(r, n)| *r == rule || *n <= count.get(*r).copied().unwrap_or(0))
            });
        }
        f.suggestions.truncate(MAX_FIXES);
    }
}

/// The whole sentence as it would read with each fix, in the order of the fixes (spaces at the
/// ends trimmed; line breaks shown as spaces).
pub fn previews(t: &Text, f: &Found, uk: bool) -> Vec<String> {
    let (a, b) = sentence_range(t, f.start, f.end);
    let before: String = t.chars[a..f.start].iter().collect();
    let after: String = t.chars[f.end..b].iter().collect();
    f.suggestions
        .iter()
        .map(|x| {
            format!("{before}{}{after}", lists::localise(x, uk))
                .replace('\n', " ")
                .trim()
                .to_string()
        })
        .collect()
}
