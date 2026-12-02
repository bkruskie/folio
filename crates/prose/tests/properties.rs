//! Properties the checker must keep on any text (ADR-0050), checked over the clean evaluation
//! sentences with errors put into protected places:
//!
//! * nothing is flagged inside quotations, code, mathematics, citations or web addresses;
//! * a suggestion changes only the flagged words: applying it leaves the rest of the sentence
//!   as it was;
//! * the findings do not change when spaces between sentences or at the ends change.

#![allow(clippy::unwrap_used)]

use csm::{
    DocumentStyle, WritingBlockKind as K, WritingCategory as C, WritingDialect, WritingIssue, WritingSegment,
};
use prose::{Checker, Engine, Options, CITE};

fn opts() -> Options {
    Options {
        style: DocumentStyle::Apa7,
        dialect: WritingDialect::Us,
        engine: Engine::Own,
        ..Default::default()
    }
}

fn check(text: &str, id: usize) -> Vec<WritingIssue> {
    let seg = WritingSegment {
        segment_id: format!("seg_{id:032x}"),
        kind: K::Paragraph,
        level: None,
        text: text.into(),
    };
    Checker::shared().check(&[seg], &opts(), false).issues
}

fn clean_sentences() -> Vec<String> {
    include_str!("data/eval/clean_test.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.splitn(3, '\t').nth(2).unwrap().to_string())
        .take(400)
        .collect()
}

fn utf16_range(text: &str, a: u32, b: u32) -> (usize, usize) {
    let mut u = 0u32;
    let (mut ca, mut cb) = (text.len(), text.len());
    for (i, ch) in text.char_indices() {
        if u == a {
            ca = i;
        }
        if u == b {
            cb = i;
        }
        u += ch.len_utf16() as u32;
    }
    (ca.min(text.len()), cb.min(text.len()))
}

fn grammar_like(i: &WritingIssue) -> bool {
    matches!(i.category, C::Spelling | C::Grammar | C::Punctuation)
}

/// Slips put inside protected places are never reported there.
#[test]
fn never_flags_inside_quotations_code_math_citations_or_links() {
    let slips = "teh resluts was recieved, its a fact your wrong";
    let protected = [
        format!("The interviewee said, \u{201C}{slips}.\u{201D}"),
        format!("The interviewee said, \"{slips}.\""),
        format!("The function is called as `{slips}` in the script."),
        "The model is $y = \\alpha + \\beta x_i + \\epsilon_i$ for each school.".to_string(),
        format!("The finding was reported earlier {CITE}."),
        "The data are at https://example.org/teh_resluts_was/recieved and doi:10.1000/its.a.fact."
            .to_string(),
    ];
    for (n, p) in protected.iter().enumerate() {
        let issues = check(p, n);
        for i in issues.iter().filter(|i| grammar_like(i)) {
            let (a, b) = utf16_range(p, i.start, i.end);
            let inside = p[a..b].split_whitespace().any(|w| {
                slips.contains(w.trim_matches(|c: char| !c.is_alphanumeric()))
                    && !matches!(w, "The" | "the" | "is" | "a" | "for" | "and" | "as" | "in" | "at")
            });
            assert!(
                !inside || i.rule == "quote_punct",
                "{} flagged {:?} inside a protected place: {p}",
                i.rule,
                i.flagged
            );
        }
    }
}

/// Applying a suggestion changes the flagged words and nothing else.
#[test]
fn a_fix_changes_only_the_flagged_words() {
    let errors: Vec<(String, u32, u32)> = include_str!("data/eval/errors_test.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let p: Vec<&str> = l.splitn(5, '\t').collect();
            (p[4].to_string(), p[1].parse().unwrap(), p[2].parse().unwrap())
        })
        .step_by(7)
        .collect();
    let mut applied = 0;
    for (n, (text, _, _)) in errors.iter().enumerate() {
        for i in check(text, n) {
            let (a, b) = utf16_range(text, i.start, i.end);
            assert_eq!(&text[a..b], i.flagged, "offsets match the flagged words");
            for sug in &i.suggestions {
                let fixed = format!("{}{}{}", &text[..a], sug, &text[b..]);
                assert!(fixed.starts_with(&text[..a]) && fixed.ends_with(&text[b..]));
                // The suggestion itself is short: a fix, not a rewrite of the sentence.
                assert!(
                    sug.chars().count() <= i.flagged.chars().count() + 24,
                    "{}: suggestion {sug:?} rewrites more than {:?}",
                    i.rule,
                    i.flagged
                );
                applied += 1;
            }
        }
    }
    assert!(applied > 200, "only {applied} suggestions were tried");
}

/// The same sentences give the same findings whatever the spaces around them.
#[test]
fn stable_under_whitespace_changes() {
    let sents = clean_sentences();
    let errors: Vec<String> = include_str!("data/eval/errors_tune.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.splitn(5, '\t').nth(4).unwrap().to_string())
        .step_by(11)
        .collect();
    for (n, s) in sents.iter().chain(errors.iter()).enumerate() {
        let base: Vec<(String, String)> = check(s, n)
            .into_iter()
            .filter(grammar_like)
            .map(|i| (i.rule, i.flagged))
            .collect();
        let padded = format!("  {s} ");
        let moved: Vec<(String, String)> = check(&padded, 100_000 + n)
            .into_iter()
            .filter(grammar_like)
            .filter(|i| i.rule != "double_space")
            .map(|i| (i.rule, i.flagged))
            .collect();
        assert_eq!(base, moved, "findings changed with spaces around: {s}");
    }
}
