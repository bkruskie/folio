//! Folio's own engine against Harper on a labelled corpus (`tests/data/grammar_corpus.tsv`):
//! for each category, how many of the true errors each engine finds (recall) and how many of its
//! flags are right (precision). Flags on the must-not-flag academic sentences, and flags on an
//! error sentence away from its error, count against precision. Only spelling, grammar and
//! punctuation findings count; style, evidence and readability notes are a different question.
//!
//! Run with `cargo test -p prose --test grammar_compare -- --nocapture` to see the table.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use csm::{
    DocumentStyle, WritingBlockKind as K, WritingCategory as C, WritingDialect, WritingIssue, WritingSegment,
};
use prose::{Checker, Engine, Options, CITE};

struct Case {
    category: String,
    span: Option<(u32, u32)>,
    text: String,
}

fn corpus(raw: &str) -> Vec<Case> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let (category, span, text) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let text = text.replace("{cite}", &CITE.to_string());
        let span = (span != "-").then(|| {
            let at = find_words(&text, span).unwrap_or_else(|| panic!("span {span:?} in {text:?}"));
            let a = text[..at].encode_utf16().count() as u32;
            (a, a + span.encode_utf16().count() as u32)
        });
        out.push(Case {
            category: category.to_string(),
            span,
            text,
        });
    }
    out
}

/// The byte offset of `needle` in `hay` on word boundaries, ignoring case.
fn find_words(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.to_lowercase(), needle.to_lowercase());
    let mut from = 0;
    while let Some(off) = h[from..].find(&n) {
        let at = from + off;
        let edge = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let before =
            !edge(n.chars().next()) || h[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = !edge(n.chars().next_back())
            || h[at + n.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
        if before && after {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

fn counted(i: &WritingIssue) -> bool {
    matches!(i.category, C::Spelling | C::Grammar | C::Punctuation)
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Own,
    Harper,
    Both,
}

fn issues(who: Who, text: &str, id: usize) -> Vec<WritingIssue> {
    let engine = match who {
        Who::Own => Engine::Own,
        _ => Engine::WithHarper,
    };
    let o = Options {
        style: DocumentStyle::Apa7,
        dialect: WritingDialect::Auto,
        engine,
        ..Default::default()
    };
    let seg = WritingSegment {
        segment_id: format!("seg_{id:032x}"),
        kind: K::Paragraph,
        level: None,
        text: text.into(),
    };
    if who == Who::Harper {
        // Harper on its own: its dictionary and its grammar rules, without Folio's rules (which
        // otherwise win where both report the same words).
        return Checker::shared()
            .harper_only(&[seg], &o)
            .into_iter()
            .filter(counted)
            .collect();
    }
    let all = Checker::shared().check(&[seg], &o, true).issues;
    all.into_iter().filter(counted).collect()
}

#[derive(Default, Clone, Copy)]
struct Score {
    errors: u32,
    found: u32,
    flags: u32,
    wrong: u32,
}

fn score(who: Who, cases: &[Case], misses: &mut Vec<String>) -> BTreeMap<String, Score> {
    let mut by: BTreeMap<String, Score> = BTreeMap::new();
    for (n, c) in cases.iter().enumerate() {
        let found = issues(who, &c.text, n);
        let s = by.entry(c.category.clone()).or_default();
        match c.span {
            Some((a, b)) => {
                s.errors += 1;
                let hit = found.iter().any(|i| i.start < b && i.end > a);
                if hit {
                    s.found += 1;
                } else {
                    misses.push(format!("{}: {}", c.category, c.text));
                }
                let off = found.iter().filter(|i| !(i.start < b && i.end > a)).count() as u32;
                s.flags += u32::from(hit) + off;
                s.wrong += off;
                for i in found.iter().filter(|i| !(i.start < b && i.end > a)) {
                    eprintln!(
                        "  [{:?} extra] {} on {:?}: {}",
                        label(who),
                        i.rule,
                        i.flagged,
                        c.text
                    );
                }
            }
            None => {
                s.flags += found.len() as u32;
                s.wrong += found.len() as u32;
                for i in &found {
                    eprintln!(
                        "  [{:?} false] {} on {:?}: {}",
                        label(who),
                        i.rule,
                        i.flagged,
                        c.text
                    );
                }
            }
        }
    }
    by
}

fn label(who: Who) -> &'static str {
    match who {
        Who::Own => "Folio",
        Who::Harper => "Harper",
        Who::Both => "Folio+Harper",
    }
}

fn pct(a: u32, b: u32) -> String {
    if b == 0 {
        "—".into()
    } else {
        format!("{:.0}%", 100.0 * a as f64 / b as f64)
    }
}

fn total(m: &BTreeMap<String, Score>, errors_only: bool) -> Score {
    let mut t = Score::default();
    for (k, s) in m {
        if errors_only && k.starts_with("ok_") {
            continue;
        }
        t.errors += s.errors;
        t.found += s.found;
        t.flags += s.flags;
        t.wrong += s.wrong;
    }
    t
}

struct Totals {
    recall: f64,
    precision: f64,
    false_on_correct: u32,
}

/// Score every engine on one corpus and print the table.
fn report(name: &str, cases: &[Case]) -> Totals {
    let mut own_misses = Vec::new();
    let own = score(Who::Own, cases, &mut own_misses);
    let engines: Vec<(Who, BTreeMap<String, Score>, Vec<String>)> = if prose::HARPER {
        let mut hm = Vec::new();
        let h = score(Who::Harper, cases, &mut hm);
        let mut bm = Vec::new();
        let b = score(Who::Both, cases, &mut bm);
        vec![
            (Who::Own, own.clone(), own_misses.clone()),
            (Who::Harper, h, hm),
            (Who::Both, b, bm),
        ]
    } else {
        vec![(Who::Own, own.clone(), own_misses.clone())]
    };
    let mut table = format!(
        "\n== {name}: {} sentences ==\ncategory            n  |",
        cases.len()
    );
    for (w, _, _) in &engines {
        table.push_str(&format!(" {:>13} recall  prec |", label(*w)));
    }
    table.push('\n');
    for (cat, s) in &own {
        table.push_str(&format!("{cat:<18} {:>3}  |", s.errors));
        for (_, m, _) in &engines {
            let x = m[cat];
            if x.errors > 0 {
                table.push_str(&format!(
                    " {:>13} {:>6} {:>5} |",
                    "",
                    pct(x.found, x.errors),
                    pct(x.flags - x.wrong, x.flags)
                ));
            } else {
                table.push_str(&format!(
                    " {:>13} {:>6} {:>5} |",
                    format!("{} false", x.wrong),
                    "",
                    ""
                ));
            }
        }
        table.push('\n');
    }
    table.push_str(&format!(
        "{:<18} {:>3}  |",
        "ALL ERRORS",
        total(&own, true).errors
    ));
    for (_, m, _) in &engines {
        let t = total(m, false);
        let e = total(m, true);
        table.push_str(&format!(
            " {:>13} {:>6} {:>5} |",
            "",
            pct(e.found, e.errors),
            pct(t.flags - t.wrong, t.flags)
        ));
    }
    table.push('\n');
    let ok: u32 = own
        .iter()
        .filter(|(k, _)| k.starts_with("ok_"))
        .map(|(_, s)| s.wrong)
        .sum();
    let ok_n = cases.iter().filter(|c| c.span.is_none()).count();
    table.push_str(&format!(
        "must-not-flag sentences: {ok_n}; Folio's false flags on them: {ok}\n"
    ));
    table.push_str("Folio's own engine misses:\n");
    for m in &own_misses {
        table.push_str(&format!("  {m}\n"));
    }
    if engines.len() > 1 {
        let harper_misses: std::collections::HashSet<&String> = engines[1].2.iter().collect();
        table.push_str("Harper finds, Folio's own engine misses:\n");
        for m in &own_misses {
            if !harper_misses.contains(m) {
                table.push_str(&format!("  {m}\n"));
            }
        }
    }
    eprintln!("{table}");
    let e = total(&own, true);
    let t = total(&own, false);
    Totals {
        recall: e.found as f64 / e.errors.max(1) as f64,
        precision: (t.flags - t.wrong) as f64 / t.flags.max(1) as f64,
        false_on_correct: ok,
    }
}

#[test]
fn own_engine_against_harper_on_the_corpus() {
    let dev = corpus(include_str!("data/grammar_corpus.tsv"));
    let held = corpus(include_str!("data/grammar_heldout.tsv"));
    assert!(
        dev.len() + held.len() >= 300,
        "corpus has {} sentences",
        dev.len() + held.len()
    );
    let d = report("development corpus (rules tuned on it)", &dev);
    let h = report("held-out corpus (never tuned on)", &held);
    // Folio's own engine must stay useful and quiet on correct academic prose.
    assert!(d.recall >= DEV_RECALL_FLOOR, "own engine recall {:.2}", d.recall);
    assert!(
        d.precision >= DEV_PRECISION_FLOOR,
        "own engine precision {:.2}",
        d.precision
    );
    assert!(
        d.false_on_correct <= DEV_MAX_FALSE,
        "{} false flags on correct sentences",
        d.false_on_correct
    );
    assert!(h.recall >= HELD_RECALL_FLOOR, "held-out recall {:.2}", h.recall);
    assert!(
        h.precision >= HELD_PRECISION_FLOOR,
        "held-out precision {:.2}",
        h.precision
    );
}

// Floors a little under the measured numbers (ADR-0050), so a regression fails the test.
const DEV_RECALL_FLOOR: f64 = 0.95;
const DEV_PRECISION_FLOOR: f64 = 0.97;
const DEV_MAX_FALSE: u32 = 2;
const HELD_RECALL_FLOOR: f64 = 0.85;
const HELD_PRECISION_FLOOR: f64 = 0.95;
