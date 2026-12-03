//! Folio's grammar engine on the synthetic evaluation sets (`tests/data/eval/`, built by
//! `eval/build_eval.py` from permissively licensed prose that the rules were never written for):
//! errors injected at known positions, and the untouched sentences as a must-not-flag clean copy.
//!
//! For every category: recall (errors found) and precision (flags that point at the error), with
//! 95% Wilson intervals, and false flags per 1,000 words of clean text (with a 95% Poisson
//! interval) — the number students feel. Only spelling, grammar and punctuation findings count.
//!
//! `cargo test -p prose --test grammar_eval -- --nocapture` prints the tables.
//! `FOLIO_EVAL_HARPER=1` adds Harper alone and Folio + Harper (slow).
//! `FOLIO_EVAL_LOCAL=/dir` also scores `clean_local.tsv` / `errors_local.tsv` from that folder
//! (evaluation-only data that may not be committed, ADR-0050).
//! `FOLIO_EVAL_SHOW=category` lists that category's misses and false flags — of the tune split
//! only: sets kept for reporting (test, local) are scored without listing their sentences.
//! `FOLIO_EVAL_BY_MESSAGE=<rule>` counts that rule's clean-text flags by confidence and message
//! (which branch of a rule fires), without showing sentences.
//! `FOLIO_PROBE=<file>` with the ignored test `probe` prints the findings for each line of a file.
//!
//! The test fails when Folio's own engine falls below the golden numbers in `GOLDEN` (with a
//! tolerance), so a change that helps one category and hurts another is seen.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use csm::{
    DocumentStyle, WritingBlockKind as K, WritingCategory as C, WritingDialect, WritingIssue, WritingSegment,
};
use prose::{Checker, Engine, Options};

struct ErrCase {
    category: String,
    start: u32,
    end: u32,
    text: String,
}

fn errors(raw: &str) -> Vec<ErrCase> {
    raw.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let p: Vec<&str> = l.splitn(5, '\t').collect();
            ErrCase {
                category: p[0].into(),
                start: p[1].parse().unwrap(),
                end: p[2].parse().unwrap(),
                text: p[4].into(),
            }
        })
        .collect()
}

fn clean(raw: &str) -> Vec<String> {
    raw.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.splitn(3, '\t').nth(2).unwrap().to_string())
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Who {
    Own,
    Harper,
    Both,
}

fn counted(i: &WritingIssue) -> bool {
    matches!(i.category, C::Spelling | C::Grammar | C::Punctuation)
}

/// The opt-in "English learner tips" rule (off by default for every paper).
const LEARNER_TIPS: &str = "learner_tip";

thread_local! {
    /// Whether the run has the student's "English learner tips" turned on.
    static TIPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn run(who: Who, text: &str, id: usize) -> Vec<WritingIssue> {
    let mut rules_on = std::collections::HashSet::new();
    if TIPS.with(|t| t.get()) {
        rules_on.insert(LEARNER_TIPS.to_string());
    }
    let o = Options {
        rules_on,
        style: DocumentStyle::Apa7,
        dialect: WritingDialect::Auto,
        engine: if who == Who::Own {
            Engine::Own
        } else {
            Engine::WithHarper
        },
        ..Default::default()
    };
    let seg = WritingSegment {
        segment_id: format!("seg_{id:032x}"),
        kind: K::Paragraph,
        level: None,
        text: text.into(),
    };
    let all = if who == Who::Harper {
        Checker::shared().harper_only(&[seg], &o)
    } else {
        Checker::shared().check(&[seg], &o, true).issues
    };
    all.into_iter().filter(counted).collect()
}

/// 95% Wilson score interval for k of n.
fn wilson(k: u32, n: u32) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let (k, n, z) = (k as f64, n as f64, 1.96f64);
    let p = k / n;
    let d = 1.0 + z * z / n;
    let c = (p + z * z / (2.0 * n)) / d;
    let h = z * ((p * (1.0 - p) / n) + z * z / (4.0 * n * n)).sqrt() / d;
    ((c - h).max(0.0), (c + h).min(1.0))
}

/// 95% interval for a Poisson count (Byar's approximation; exact bounds for 0).
fn poisson(k: u32) -> (f64, f64) {
    let k = k as f64;
    if k == 0.0 {
        return (0.0, 3.689);
    }
    let lo = k * (1.0 - 1.0 / (9.0 * k) - 1.96 / (3.0 * k.sqrt())).powi(3);
    let k1 = k + 1.0;
    let hi = k1 * (1.0 - 1.0 / (9.0 * k1) + 1.96 / (3.0 * k1.sqrt())).powi(3);
    (lo, hi)
}

#[derive(Default, Clone, Copy, Debug)]
struct Score {
    errors: u32,
    found: u32,
    /// Found by a high-confidence finding (shown as an error, not "worth a look").
    found_sure: u32,
    flags: u32,
    wrong: u32,
    flags_sure: u32,
    wrong_sure: u32,
}

struct CleanScore {
    sentences: u32,
    words: u32,
    flags: u32,
    sure: u32,
    by_rule: BTreeMap<String, u32>,
}

/// Shown as a problem (high confidence), not as "worth a look".
fn sure(i: &WritingIssue) -> bool {
    i.confidence == csm::WritingConfidence::High
}

fn score_errors(who: Who, cases: &[ErrCase], show: &str) -> BTreeMap<String, Score> {
    let mut by: BTreeMap<String, Score> = BTreeMap::new();
    for (n, c) in cases.iter().enumerate() {
        let found = run(who, &c.text, n);
        let s = by.entry(c.category.clone()).or_default();
        s.errors += 1;
        let on = |i: &WritingIssue| i.start < c.end && i.end > c.start;
        let hit = found.iter().any(on);
        let hit_sure = found.iter().any(|i| on(i) && sure(i));
        s.found += u32::from(hit);
        s.found_sure += u32::from(hit_sure);
        let off: Vec<&WritingIssue> = found.iter().filter(|i| !on(i)).collect();
        s.flags += u32::from(hit) + off.len() as u32;
        s.wrong += off.len() as u32;
        s.flags_sure += u32::from(hit_sure) + off.iter().filter(|i| sure(i)).count() as u32;
        s.wrong_sure += off.iter().filter(|i| sure(i)).count() as u32;
        if who == Who::Own && (show == c.category || show == "all") {
            let mark = |t: &str| {
                let u: Vec<u16> = t.encode_utf16().collect();
                format!(
                    "{}[[{}]]{}",
                    String::from_utf16_lossy(&u[..c.start as usize]),
                    String::from_utf16_lossy(&u[c.start as usize..c.end as usize]),
                    String::from_utf16_lossy(&u[c.end as usize..])
                )
            };
            if !hit {
                eprintln!("  MISS {}: {}", c.category, mark(&c.text));
            }
            for i in off {
                eprintln!(
                    "  OFF  {} {} on {:?}: {}",
                    c.category,
                    i.rule,
                    i.flagged,
                    mark(&c.text)
                );
            }
        }
    }
    by
}

fn score_clean(who: Who, sentences: &[String], show: &str) -> CleanScore {
    let mut s = CleanScore {
        sentences: sentences.len() as u32,
        words: 0,
        flags: 0,
        sure: 0,
        by_rule: BTreeMap::new(),
    };
    for (n, t) in sentences.iter().enumerate() {
        s.words += t.split_whitespace().count() as u32;
        let found = run(who, t, 1_000_000 + n);
        for i in &found {
            s.flags += 1;
            s.sure += u32::from(sure(i));
            let key = if std::env::var("FOLIO_EVAL_BY_MESSAGE").is_ok_and(|r| r == i.rule) {
                format!("{} {:?} {}", i.rule, i.confidence, i.message)
            } else {
                i.rule.clone()
            };
            *s.by_rule.entry(key).or_insert(0) += 1;
            if who == Who::Own && (show == "clean" || show == "all" || show == i.rule) {
                eprintln!("  FALSE {} {:?} on {:?}: {t}", i.rule, i.confidence, i.flagged);
            }
        }
    }
    s
}

fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x)
}

fn ci(k: u32, n: u32) -> String {
    if n == 0 {
        return "—".into();
    }
    let (lo, hi) = wilson(k, n);
    format!("{} ({}–{})", pct(k as f64 / n as f64), pct(lo), pct(hi))
}

struct SetResult {
    by: BTreeMap<String, Score>,
    clean: CleanScore,
}

fn total(m: &BTreeMap<String, Score>) -> Score {
    let mut t = Score::default();
    for s in m.values() {
        t.errors += s.errors;
        t.found += s.found;
        t.found_sure += s.found_sure;
        t.flags += s.flags;
        t.wrong += s.wrong;
        t.flags_sure += s.flags_sure;
        t.wrong_sure += s.wrong_sure;
    }
    t
}

fn per_k(flags: u32, words: u32) -> String {
    let (lo, hi) = poisson(flags);
    let w = words.max(1) as f64 / 1000.0;
    format!("{:.2} ({:.2}–{:.2})", flags as f64 / w, lo / w, hi / w)
}

fn evaluate(name: &str, err: &[ErrCase], cl: &[String]) -> Vec<(Who, SetResult)> {
    evaluate_as(name, err, cl, true)
}

/// Sets reported but never tuned on (`test`, the local set) are scored without listing their
/// sentences: `FOLIO_EVAL_SHOW` lists misses and flags of the tune split only (ADR-0050 §15).
fn evaluate_reported(name: &str, err: &[ErrCase], cl: &[String]) -> Vec<(Who, SetResult)> {
    evaluate_as(name, err, cl, false)
}

fn evaluate_as(name: &str, err: &[ErrCase], cl: &[String], may_show: bool) -> Vec<(Who, SetResult)> {
    let show = if may_show {
        std::env::var("FOLIO_EVAL_SHOW").unwrap_or_default()
    } else {
        String::new()
    };
    let mut whos = vec![Who::Own];
    if prose::HARPER && std::env::var("FOLIO_EVAL_HARPER").is_ok() {
        whos.extend([Who::Harper, Who::Both]);
    }
    let mut out = Vec::new();
    for who in whos {
        let by = score_errors(who, err, &show);
        let clean = score_clean(who, cl, &show);
        out.push((who, SetResult { by, clean }));
    }
    let mut t = format!(
        "\n== {name}: {} error sentences, {} clean sentences ({} words) ==\n",
        err.len(),
        cl.len(),
        out[0].1.clean.words
    );
    for (who, r) in &out {
        t.push_str(&format!(
            "-- {who:?}\n{:<18} {:>4}  {:<17} {:<17} {:<14}\n",
            "category", "n", "recall (95% CI)", "precision", "recall, sure"
        ));
        for (cat, s) in &r.by {
            t.push_str(&format!(
                "{cat:<18} {:>4}  {:<17} {:<17} {:<14}\n",
                s.errors,
                ci(s.found, s.errors),
                ci(s.flags - s.wrong, s.flags),
                pct(s.found_sure as f64 / s.errors.max(1) as f64)
            ));
        }
        let a = total(&r.by);
        t.push_str(&format!(
            "{:<18} {:>4}  {:<17} {:<17} {:<14}\n",
            "ALL",
            a.errors,
            ci(a.found, a.errors),
            ci(a.flags - a.wrong, a.flags),
            pct(a.found_sure as f64 / a.errors.max(1) as f64)
        ));
        let c = &r.clean;
        t.push_str(&format!(
            "clean text: {} flags on {} sentences = {} per 1,000 words; shown as errors (sure): {} = {} per 1,000 words\n  by rule: {:?}\n",
            c.flags,
            c.sentences,
            per_k(c.flags, c.words),
            c.sure,
            per_k(c.sure, c.words),
            c.by_rule
        ));
    }
    eprintln!("{t}");
    out
}

/// Golden numbers for Folio's own engine (recall %, per category, measured 2026-12-02, ADR-0050
/// §12; comma splices, run-ons and fragments 2026-12-03 with the clause parser, §14; comma
/// splices and run-ons again with verb frames and instructions, §16)
/// and the clean-text ceilings (flags per 1,000 words). A change must not drop a category's
/// recall by more than `TOL_RECALL` points, nor raise the false-flag rates above the ceilings.
const GOLDEN_TUNE: &[(&str, u32)] = &[
    ("a_an", 99),
    ("affect_effect", 74),
    ("agreement", 59),
    ("article_mass", 99),
    ("article_missing", 26),
    ("comma_splice", 54),
    ("confusable", 69),
    ("countable", 98),
    ("fragment", 94),
    ("its_its", 86),
    ("preposition", 59),
    ("realword_other", 64),
    ("repeated_word", 98),
    ("run_on", 48),
    ("spelling_keyboard", 100),
    ("spelling_phonetic", 98),
    ("then_than", 84),
    ("there_their", 86),
    ("verb_form", 86),
    ("your_youre", 89),
];
const GOLDEN_TEST: &[(&str, u32)] = &[
    ("a_an", 99),
    ("affect_effect", 74),
    ("agreement", 66),
    ("article_mass", 89),
    ("article_missing", 24),
    ("comma_splice", 49),
    ("confusable", 72),
    ("countable", 98),
    ("fragment", 94),
    ("its_its", 76),
    ("preposition", 55),
    ("realword_other", 62),
    ("repeated_word", 98),
    ("run_on", 31),
    ("spelling_keyboard", 98),
    ("spelling_phonetic", 96),
    ("then_than", 81),
    ("there_their", 77),
    ("verb_form", 92),
    ("your_youre", 85),
];
const TOL_RECALL: f64 = 4.0;
/// Findings shown as problems (high confidence) on clean text: the owner's target.
const SURE_CEILING_PER_K: f64 = 1.0;
/// All findings, "worth a look" included (measured 2.3 and 3.3).
const CLEAN_CEILING_PER_K: f64 = 4.0;
const MIN_PRECISION: f64 = 0.88;

fn check_golden(name: &str, r: &SetResult, golden: &[(&str, u32)]) {
    for (cat, want) in golden {
        let s = r.by.get(*cat).copied().unwrap_or_default();
        let got = 100.0 * s.found as f64 / s.errors.max(1) as f64;
        assert!(
            got + TOL_RECALL >= *want as f64,
            "{name}: {cat} recall {got:.1}% fell below the golden {want}%"
        );
    }
    let per_k = r.clean.flags as f64 * 1000.0 / r.clean.words.max(1) as f64;
    assert!(
        per_k <= CLEAN_CEILING_PER_K,
        "{name}: {per_k:.2} false flags per 1,000 clean words (ceiling {CLEAN_CEILING_PER_K})"
    );
    let sure_k = r.clean.sure as f64 * 1000.0 / r.clean.words.max(1) as f64;
    assert!(
        sure_k <= SURE_CEILING_PER_K,
        "{name}: {sure_k:.2} high-confidence false flags per 1,000 clean words (ceiling {SURE_CEILING_PER_K})"
    );
    let a = total(&r.by);
    let p = (a.flags - a.wrong) as f64 / a.flags.max(1) as f64;
    assert!(
        p >= MIN_PRECISION,
        "{name}: precision {p:.3} below {MIN_PRECISION}"
    );
}

/// Golden recall for the English-learner set (`esl_*.tsv`, built by `eval/build_esl.py`), with
/// "English learner tips" turned on. Small categories get a wider tolerance (one sentence).
const GOLDEN_ESL_TUNE: &[(&str, u32)] = &[
    ("esl_agreement", 77),
    ("esl_agreement_of", 70),
    ("esl_article_extra", 89),
    ("esl_article_missing", 26),
    ("esl_idiom", 98),
    ("esl_quantifier", 72),
    ("esl_since_for", 33),
    ("esl_uncountable", 98),
    ("esl_verb_pattern", 82),
    ("esl_word_order", 73),
];
const GOLDEN_ESL_TEST: &[(&str, u32)] = &[
    ("esl_agreement", 78),
    ("esl_agreement_of", 100),
    ("esl_article_extra", 81),
    ("esl_article_missing", 23),
    ("esl_idiom", 98),
    ("esl_quantifier", 65),
    ("esl_since_for", 57),
    ("esl_uncountable", 96),
    ("esl_verb_pattern", 62),
    ("esl_word_order", 58),
];

fn check_esl(name: &str, by: &BTreeMap<String, Score>, golden: &[(&str, u32)]) {
    for (cat, want) in golden {
        let s = by.get(*cat).copied().unwrap_or_default();
        let got = 100.0 * s.found as f64 / s.errors.max(1) as f64;
        let tol = TOL_RECALL.max(100.0 / s.errors.max(1) as f64 + 0.5);
        assert!(
            got + tol >= *want as f64,
            "{name}: {cat} recall {got:.1}% fell below the golden {want}%"
        );
    }
    let a = total(by);
    let p = (a.flags - a.wrong) as f64 / a.flags.max(1) as f64;
    assert!(
        p >= MIN_PRECISION,
        "{name}: precision {p:.3} below {MIN_PRECISION}"
    );
}

#[test]
fn own_engine_on_english_learner_errors() {
    TIPS.with(|t| t.set(true));
    let tune = evaluate(
        "English-learner set, tune (learner tips on)",
        &errors(include_str!("data/eval/esl_tune.tsv")),
        &clean(include_str!("data/eval/clean_tune.tsv")),
    );
    let test = evaluate_reported(
        "English-learner set, test (learner tips on)",
        &errors(include_str!("data/eval/esl_test.tsv")),
        &clean(include_str!("data/eval/clean_test.tsv")),
    );
    TIPS.with(|t| t.set(false));
    if std::env::var("FOLIO_EVAL_SHOW").is_err() {
        evaluate_reported(
            "English-learner set, test (learner tips off: the default)",
            &errors(include_str!("data/eval/esl_test.tsv")),
            &[],
        );
    }
    check_esl("esl tune", &tune[0].1.by, GOLDEN_ESL_TUNE);
    check_esl("esl test", &test[0].1.by, GOLDEN_ESL_TEST);
    // With the tips on, clean text must still meet the same ceilings.
    for (name, r) in [("esl tune clean", &tune[0].1), ("esl test clean", &test[0].1)] {
        let sure_k = r.clean.sure as f64 * 1000.0 / r.clean.words.max(1) as f64;
        let all_k = r.clean.flags as f64 * 1000.0 / r.clean.words.max(1) as f64;
        assert!(
            sure_k <= SURE_CEILING_PER_K,
            "{name}: {sure_k:.2} sure false flags per 1,000 words"
        );
        assert!(
            all_k <= CLEAN_CEILING_PER_K,
            "{name}: {all_k:.2} false flags per 1,000 words"
        );
    }
}

#[test]
fn own_engine_on_injected_errors_and_clean_text() {
    let tune = evaluate(
        "tune split (may be looked at while improving the engine)",
        &errors(include_str!("data/eval/errors_tune.tsv")),
        &clean(include_str!("data/eval/clean_tune.tsv")),
    );
    let test = evaluate_reported(
        "test split (for reporting)",
        &errors(include_str!("data/eval/errors_test.tsv")),
        &clean(include_str!("data/eval/clean_test.tsv")),
    );
    if let Ok(dir) = std::env::var("FOLIO_EVAL_LOCAL") {
        let e = std::fs::read_to_string(format!("{dir}/errors_local.tsv")).unwrap();
        let c = std::fs::read_to_string(format!("{dir}/clean_local.tsv")).unwrap();
        evaluate_reported(
            "local evaluation-only set (not committed)",
            &errors(&e),
            &clean(&c),
        );
    }
    check_golden("tune", &tune[0].1, GOLDEN_TUNE);
    check_golden("test", &test[0].1, GOLDEN_TEST);
}

/// `FOLIO_PROBE=<file> cargo test -p prose --test grammar_eval probe -- --ignored --nocapture`
/// prints Folio's own findings (spelling, grammar, punctuation) for every line of the file, with
/// their fixes — for probing sentences written by hand or taken from the tune split.
#[test]
#[ignore]
fn probe() {
    let Ok(path) = std::env::var("FOLIO_PROBE") else {
        return;
    };
    let only = std::env::var("FOLIO_PROBE_RULE").unwrap_or_default();
    let text = std::fs::read_to_string(path).unwrap();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let found: Vec<WritingIssue> = run(Who::Own, line, n)
            .into_iter()
            .filter(|i| only.is_empty() || only.split(',').any(|r| r == i.rule))
            .collect();
        if found.is_empty() {
            eprintln!("ok    {line}");
        }
        for i in found {
            eprintln!(
                "FLAG  {} {:?} {:?} -> {:?}: {line}\n      {}",
                i.rule, i.confidence, i.flagged, i.suggestions, i.message
            );
        }
    }
}
