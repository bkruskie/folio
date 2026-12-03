//! Typed fixes (ADR-0050 §15): every grammar and punctuation finding on the hand-written corpora,
//! the tune split and the English-learner tune set offers at most three fixes, each with a
//! preview of the whole sentence; and applying any offered fix gives a sentence that the checker
//! no longer flags for that rule there, with no new finding of another rule (spelling, grammar,
//! punctuation). The test split is not used (it is for reporting only).

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use csm::{
    DocumentStyle, WritingBlockKind as K, WritingCategory as C, WritingDialect, WritingIssue, WritingSegment,
};
use prose::{Checker, Engine, Options};

fn opts() -> Options {
    Options {
        style: DocumentStyle::Apa7,
        dialect: WritingDialect::Auto,
        engine: Engine::Own,
        ..Default::default()
    }
}

fn counted(i: &WritingIssue) -> bool {
    matches!(i.category, C::Spelling | C::Grammar | C::Punctuation)
}

fn check(text: &str) -> Vec<WritingIssue> {
    let seg = WritingSegment {
        segment_id: format!("seg_{:032x}", 7),
        kind: K::Paragraph,
        level: None,
        text: text.into(),
    };
    Checker::shared()
        .check(&[seg], &opts(), false)
        .issues
        .into_iter()
        .filter(counted)
        .collect()
}

fn utf16_replace(text: &str, start: u32, end: u32, with: &str) -> (String, u32, u32) {
    let u: Vec<u16> = text.encode_utf16().collect();
    let mut out = String::from_utf16_lossy(&u[..start as usize]);
    out.push_str(with);
    let hi = out.encode_utf16().count() as u32;
    out.push_str(&String::from_utf16_lossy(&u[end as usize..]));
    (out, start, hi)
}

fn sentences(raw: &str, col: usize) -> Vec<String> {
    raw.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split('\t').nth(col).map(|x| x.replace("{cite}", "\u{E000}")))
        .collect()
}

#[derive(Default)]
struct Tally {
    findings: usize,
    fixes: usize,
    bad: Vec<String>,
}

fn run(name: &str, texts: &[String], t: &mut Tally) {
    for text in texts {
        let before = check(text);
        let mut count: HashMap<&str, usize> = HashMap::new();
        for i in &before {
            *count.entry(i.rule.as_str()).or_insert(0) += 1;
        }
        for i in before
            .iter()
            .filter(|i| matches!(i.category, C::Grammar | C::Punctuation))
        {
            t.findings += 1;
            if i.suggestions.len() > 3 {
                t.bad.push(format!(
                    "{name}: {} offers {} fixes: {text}",
                    i.rule,
                    i.suggestions.len()
                ));
            }
            if i.previews.len() != i.suggestions.len() {
                t.bad.push(format!(
                    "{name}: {} has {} previews for {} fixes",
                    i.rule,
                    i.previews.len(),
                    i.suggestions.len()
                ));
            }
            for (n, fix) in i.suggestions.iter().enumerate() {
                t.fixes += 1;
                let (fixed, lo, hi) = utf16_replace(text, i.start, i.end, fix);
                // A one-sentence text: the preview is the whole corrected text.
                if let Some(p) = i.previews.get(n) {
                    if !fixed.contains(p.as_str()) {
                        t.bad.push(format!("{name}: preview {p:?} is not in {fixed:?}"));
                    }
                }
                let after = check(&fixed);
                if after
                    .iter()
                    .any(|g| g.rule == i.rule && g.start <= hi && g.end >= lo)
                {
                    t.bad
                        .push(format!("{name}: {} still flagged after {fix:?}: {fixed}", i.rule));
                }
                let mut now: HashMap<&str, usize> = HashMap::new();
                for g in &after {
                    *now.entry(g.rule.as_str()).or_insert(0) += 1;
                }
                for (r, k) in now {
                    if r != i.rule && k > count.get(r).copied().unwrap_or(0) {
                        t.bad.push(format!(
                            "{name}: fix {fix:?} for {} makes a new {r}: {fixed}",
                            i.rule
                        ));
                    }
                }
            }
        }
    }
}

#[test]
fn every_offered_fix_removes_its_finding_and_adds_none() {
    let mut t = Tally::default();
    run(
        "development corpus",
        &sentences(include_str!("data/grammar_corpus.tsv"), 2),
        &mut t,
    );
    run(
        "held-out corpus",
        &sentences(include_str!("data/grammar_heldout.tsv"), 2),
        &mut t,
    );
    run(
        "tune split",
        &sentences(include_str!("data/eval/errors_tune.tsv"), 4),
        &mut t,
    );
    run(
        "English-learner tune set",
        &sentences(include_str!("data/eval/esl_tune.tsv"), 4),
        &mut t,
    );
    eprintln!(
        "{} grammar and punctuation findings, {} fixes checked, {} problems",
        t.findings,
        t.fixes,
        t.bad.len()
    );
    for b in t.bad.iter().take(40) {
        eprintln!("  {b}");
    }
    assert!(t.fixes > 500, "too few fixes to test ({})", t.fixes);
    assert!(t.bad.is_empty(), "{} problems with offered fixes", t.bad.len());
}
