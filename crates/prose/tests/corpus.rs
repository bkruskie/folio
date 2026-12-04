//! The rule corpus: for every rule, sentences it must flag (with the words it must point at) and
//! sentences it must leave alone — including quotations, whose words are never corrected.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;
use std::sync::Arc;

use csm::{DocumentStyle, WritingBlockKind as K, WritingDialect, WritingIssue, WritingSegment};
use prose::{Checker, Options, CITE};

fn seg(id: usize, kind: K, text: &str) -> WritingSegment {
    WritingSegment {
        segment_id: format!("seg_{id:032x}"),
        kind,
        level: (kind == K::Heading).then_some(1),
        text: text.into(),
    }
}

fn opts(style: DocumentStyle, dialect: WritingDialect) -> Options {
    Options {
        style,
        dialect,
        ..Default::default()
    }
}

fn check_with(o: &Options, segs: &[WritingSegment], deep: bool) -> Vec<WritingIssue> {
    Checker::shared().check(segs, o, deep).issues
}

fn check(text: &str) -> Vec<WritingIssue> {
    check_with(
        &opts(DocumentStyle::Apa7, WritingDialect::Us),
        &[seg(1, K::Paragraph, text)],
        false,
    )
}

fn flagged(issues: &[WritingIssue], rule: &str) -> Vec<String> {
    issues
        .iter()
        .filter(|i| i.rule == rule)
        .map(|i| i.flagged.clone())
        .collect()
}

/// (rule, text, words that must be flagged)
const POSITIVE: &[(&str, &str, &str)] = &[
    ("noun_number", "Many study shows that feedback helps learners.", "study"),
    ("noun_number", "This is one of the reason for the decline.", "reason"),
    ("noun_number", "Every students must submit a consent form.", "students"),
    ("noun_number", "The informations in these sources are useful.", "informations"),
    ("idiom", "In other hand, some learners do not read the comments.", "In other hand"),
    ("idiom", "Despite of the cost, the school adopted the program.", "Despite of"),
    ("verb_pattern", "Students should avoid to use contractions in formal papers.", "to use"),
    ("verb_pattern", "The teacher made them to rewrite the essay.", "to rewrite"),
    ("preposition", "The outcome depends of the quality of teaching.", "of"),
    ("preposition", "The results were consistent to earlier studies.", "to"),
    ("preposition", "The authors discuss about the limits of the method.", "about "),
    ("tense_shift", "The survey was sent to 400 teachers in 2019. The teachers reply within a week. The response rate was high. The teachers say that workload is the main problem. They describe long hours.", "reply"),
    ("dangling_modifier", "Having analysed the interviews, it was clear that workload mattered most.", "Having analysed the interviews"),
    ("spelling", "The resluts were clear.", "resluts"),
    ("repeated_word", "The the results were clear.", " the"),
    ("a_an", "This is a important finding.", "a"),
    ("a_an", "They ran an survey of students.", "an"),
    ("its_its", "Its a difficult question to answer.", "Its"),
    ("its_its", "The council changed it's own rules.", "it's"),
    ("agreement", "They has examined the data carefully.", "has"),
    ("agreement", "Each of the results are significant for the study.", "are"),
    ("agreement", "There is many reasons for this outcome.", "is"),
    ("agreement", "He don't accept the conclusion of the report.", "don't"),
    ("could_of", "The authors could of measured income directly.", "could of"),
    ("then_than", "The second group scored higher then the first.", "then"),
    ("affect_effect", "The policy had a significant affect on wages.", "affect"),
    ("less_fewer", "Less students enrolled in the second year.", "Less"),
    ("comma_splice", "The survey closed in March 2020, it was too early to measure recovery.", "closed in March 2020, it"),
    ("fragment", "Because the data were incomplete.", "Because the data were incomplete."),
    ("double_space", "The data  were incomplete.", "  "),
    ("space_before_punct", "The data were incomplete , as noted.", " ,"),
    ("missing_space", "The data were incomplete,as noted.", ",a"),
    ("repeated_punct", "The data were incomplete,, as noted.", ",,"),
    ("unmatched_quote", "She called it \"a turning point and moved on.", "\""),
    ("unmatched_paren", "The data (collected in 2019 were incomplete.", "("),
    ("eg_ie_comma", "Some measures (e.g. income) were self-reported.", "e.g."),
    ("et_al", "Smith et. al. reported similar results.", "et. al."),
    ("numeral_start", "45 participants completed the survey.", "45"),
    ("contraction", "The model doesn't account for migration.", "doesn't"),
    ("second_person", "If you look at the data, the trend is clear.", "you"),
    ("informal", "A lot of studies looked at this question.", "A lot of"),
    ("vague_this", "Wages fell in 2009. This shows that the recession mattered.", "This"),
    ("overclaim", "The experiment proves that the policy works.", "proves"),
    ("hedge_stack", "The policy may possibly reduce poverty.", "may possibly"),
    ("wordy", "The council acted in order to reduce costs.", "in order to"),
    ("nominalisation", "The board will make a decision next year.", "make a decision"),
    ("exclamation", "The results were remarkable!", "!"),
    ("long_sentence", "The committee, which had been formed after the floods of the previous winter and which included representatives from every district council, from the regional water authority, from three universities and from two national charities, met for the first time in the spring of that year.", "The committee"),
    ("statistic_uncited", "Unemployment rose to 12% in the second quarter.", "12%"),
    ("vague_authority", "Studies show that sleep improves memory.", "Studies show"),
    ("quote_uncited", "The report called the response \"a failure of planning at every level\" and moved on.", "\"a failure of planning at every level\""),
    ("typed_citation", "Sleep improves memory (Walker, 2017).", "(Walker, 2017)"),
    ("ampersand", "Smith & Lee (2020) found a similar effect.", "&"),
    ("there_their", "The authors defend there method in the appendix.", "there"),
    ("your_youre", "Cite every source in you're reference list.", "you're"),
    ("verb_form", "The committee has wrote to every school.", "wrote"),
    ("article", "She is student at the university.", "is student"),
    ("pronoun_number", "The universities changed its admission rules.", "its"),
    ("double_negative", "The authors didn't find no evidence of bias.", "didn't find no"),
    ("confusable", "Students may loose marks for late submission.", "loose"),
];

/// (rule, text): the rule must not flag anything here.
const NEGATIVE: &[(&str, &str)] = &[
    ("spelling", "The results were clear."),
    ("spelling", "See https://doi.org/10.1000/xyz123 for the data."),
    ("spelling", "The WHO and UNESCO published guidance."),
    ("repeated_word", "He said that that was the problem."),
    (
        "a_an",
        "This is an important finding from a university study, an hour long.",
    ),
    ("a_an", "See Appendix A for the full table."),
    ("its_its", "The council changed its own rules."),
    ("its_its", "The species lost its likely habitat."),
    ("agreement", "Each of the results is significant for the study."),
    ("agreement", "They have examined the data carefully."),
    ("agreement", "It was as if it were a rehearsal."),
    ("then_than", "The group met, then the vote was held."),
    ("affect_effect", "Cold weather can affect the results."),
    (
        "comma_splice",
        "Although the survey closed in March, it was still useful.",
    ),
    (
        "comma_splice",
        "The survey closed in March, and it was too early to measure recovery.",
    ),
    (
        "fragment",
        "Because the data were incomplete, the analysis was limited.",
    ),
    ("fragment", "Which approach is best?"),
    ("space_before_punct", "The citation follows "),
    (
        "missing_space",
        "The U.S. economy grew by 1,500 jobs in 3.5 months; see example.com.",
    ),
    ("repeated_punct", "The list went on..."),
    ("unmatched_paren", "The data (collected in 2019) were incomplete."),
    ("unmatched_paren", "The options were a) to wait and b) to act."),
    ("eg_ie_comma", "Some measures (e.g., income) were self-reported."),
    ("et_al", "Smith et al. reported similar results."),
    ("numeral_start", "In 2019, 45 participants completed the survey."),
    ("contraction", "The authors' data and the council's report agree."),
    ("first_person", "I argue that the policy failed."),
    ("informal", "This is a kind of argument often made in economics."),
    ("vague_this", "This finding shows that the recession mattered."),
    ("wordy", "The council acted to reduce costs."),
    (
        "statistic_uncited",
        "Unemployment rose to 12% in the second quarter \u{E000}.",
    ),
    ("statistic_uncited", "In 2019, the council met twice."),
    (
        "vague_authority",
        "Studies show that sleep improves memory \u{E000}.",
    ),
    (
        "quote_uncited",
        "The report called the response \"a failure of planning at every level\" \u{E000}.",
    ),
    ("quote_uncited", "Critics called it a \"reform\" in name only."),
    (
        "typed_citation",
        "The survey (n = 120) ran for two weeks in (late) 2019.",
    ),
    ("ampersand", "Similar effects were found (Smith & Lee, 2020)."),
    ("there_their", "There are three reasons for this decline."),
    ("your_youre", "If you are a new student, your tutor will explain."),
    ("verb_form", "The committee has written to every school."),
    (
        "noun_number",
        "Many study participants withdrew before the second interview.",
    ),
    ("noun_number", "Round your answers to four decimal places."),
    (
        "noun_number",
        "This means that every student needs a consent form.",
    ),
    ("noun_number", "She researches the history of the region."),
    ("idiom", "On the other hand, some learners read every comment."),
    ("verb_pattern", "The participants were made to wait for an hour."),
    ("verb_pattern", "Users are recommended to change their passwords."),
    ("article", "She is a student at the university."),
    (
        "pronoun_number",
        "The universities changed their admission rules.",
    ),
    ("double_negative", "The authors found no evidence of bias."),
    ("confusable", "Students may lose marks for late submission."),
];

#[test]
fn every_rule_flags_its_examples() {
    let mut failures = Vec::new();
    for (rule, text, words) in POSITIVE {
        let issues = check(text);
        let got = flagged(&issues, rule);
        if !got
            .iter()
            .any(|g| g == words || (rule == &"long_sentence" && g.starts_with(words)))
        {
            failures.push(format!(
                "{rule}: expected {words:?} in {text:?}, got {got:?} (all: {:?})",
                issues.iter().map(|i| (&i.rule, &i.flagged)).collect::<Vec<_>>()
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn rules_leave_correct_text_alone() {
    let mut failures = Vec::new();
    for (rule, text) in NEGATIVE {
        let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
        let issues = check_with(&o, &[seg(1, K::Paragraph, text)], false);
        let got = flagged(&issues, rule);
        if !got.is_empty() {
            failures.push(format!("{rule}: flagged {got:?} in {text:?}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_table_of_numbers_is_not_a_row_of_sentences() {
    let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let cells: Vec<WritingSegment> = ["Year", "Observed (days)", "2021", "19", "19.0", "15", "13.2"]
        .iter()
        .enumerate()
        .map(|(i, t)| seg(i + 1, K::TableCell, t))
        .collect();
    let issues = check_with(&o, &cells, false);
    assert!(flagged(&issues, "numeral_start").is_empty(), "{issues:?}");
    // A sentence in a cell is still a sentence.
    let issues = check_with(
        &o,
        &[seg(9, K::TableCell, "45 participants completed the survey.")],
        false,
    );
    assert_eq!(flagged(&issues, "numeral_start"), vec!["45".to_string()]);
}

#[test]
fn every_folio_rule_has_a_corpus_example() {
    let covered: HashSet<&str> = POSITIVE.iter().map(|p| p.0).collect();
    // Checked by the paper-wide and style tests below.
    let elsewhere = [
        "dialect_spelling",
        "dialect_mix",
        "quote_punct",
        "first_person",
        "heading_period",
        "heading_case",
        "hyphen_mix",
        "abbreviation",
        "percent_mix",
        "thousands_mix",
        "quote_style_mix",
        "sentence_starts",
        "long_paragraph",
        "passive_share",
        "blockquote_uncited",
        "run_on",
        "learner_tip",
    ];
    for r in prose::RULES {
        assert!(
            covered.contains(r.id) || elsewhere.contains(&r.id),
            "no corpus example for {}",
            r.id
        );
    }
}

#[test]
fn quoted_words_are_never_corrected() {
    let text = "The minister said \"we dont never make no misteaks, its a lot of stuff\" \u{E000}.";
    let issues = check(text);
    let (a, b) = (text.find('"').unwrap(), text.rfind('"').unwrap());
    let utf16 = |byte: usize| text[..byte].encode_utf16().count() as u32;
    for i in &issues {
        assert!(
            i.end <= utf16(a) + 1 || i.start >= utf16(b),
            "corrected inside a quotation: {:?}",
            i
        );
    }
    // A block quotation: nothing in it is corrected; an uncited one is reported as a whole.
    let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let segs = [
        seg(1, K::Paragraph, "The report put it plainly:"),
        seg(
            2,
            K::Blockquote,
            "Its a misteak to think the the floods was natural, they was not.",
        ),
    ];
    let issues = check_with(&o, &segs, true);
    let in_block: Vec<_> = issues
        .iter()
        .filter(|i| i.segment_id == segs[1].segment_id)
        .map(|i| i.rule.as_str())
        .collect();
    assert_eq!(in_block, vec!["blockquote_uncited"]);
    let cited = [
        seg(1, K::Paragraph, "The report put it plainly \u{E000}:"),
        seg(
            2,
            K::Blockquote,
            "Its a misteak to think the floods were natural.",
        ),
    ];
    assert!(check_with(&o, &cited, true)
        .iter()
        .all(|i| i.segment_id != cited[1].segment_id));
}

#[test]
fn styles_change_what_is_checked() {
    let text = "I argue that the policy failed (Smith 45).";
    let apa = check_with(
        &opts(DocumentStyle::Apa7, WritingDialect::Us),
        &[seg(1, K::Paragraph, text)],
        false,
    );
    let mla = check_with(
        &opts(DocumentStyle::Mla9, WritingDialect::Us),
        &[seg(1, K::Paragraph, text)],
        false,
    );
    assert!(
        flagged(&apa, "first_person").is_empty(),
        "APA 7 allows the first person"
    );
    assert_eq!(flagged(&mla, "first_person"), vec!["I"]);
    assert_eq!(flagged(&mla, "typed_citation"), vec!["(Smith 45)"]);
    // A rule turned off is hidden and counted.
    let mut o = opts(DocumentStyle::Mla9, WritingDialect::Us);
    o.rules_off.insert("first_person".into());
    let r = Checker::shared().check(&[seg(1, K::Paragraph, text)], &o, false);
    assert!(flagged(&r.issues, "first_person").is_empty());
    assert!(r.hidden >= 1);
    // Turned on for APA by the student.
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    o.rules_on.insert("first_person".into());
    assert_eq!(
        flagged(
            &check_with(&o, &[seg(1, K::Paragraph, text)], false),
            "first_person"
        ),
        vec!["I"]
    );
}

#[test]
fn ignore_once_hides_only_that_issue() {
    let text = "The resluts and the resluts.";
    let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let s = seg(1, K::Paragraph, text);
    let before = check_with(&o, std::slice::from_ref(&s), false);
    assert_eq!(flagged(&before, "spelling").len(), 2);
    assert_ne!(before[0].key, before[1].key, "each occurrence has its own key");
    let mut o2 = o.clone();
    o2.ignored
        .insert((s.segment_id.clone(), "spelling".into(), "resluts".into()));
    assert!(flagged(&check_with(&o2, std::slice::from_ref(&s), false), "spelling").is_empty());
    // Changing the words brings the check back.
    let s2 = seg(1, K::Paragraph, "The reslts were in.");
    assert_eq!(
        flagged(&check_with(&o2, &[s2], false), "spelling"),
        vec!["reslts"]
    );
}

#[test]
fn project_words_are_accepted() {
    // A name Folio does not know, with no word one slip away, is not flagged at all (ADR-0050);
    // an unknown lower-case term is, until the project knows it.
    let text = "The kahnemanian framing shaped the Ngata reforms.";
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let before = flagged(&check_with(&o, &[seg(1, K::Paragraph, text)], false), "spelling");
    assert!(before.contains(&"kahnemanian".to_string()), "{before:?}");
    o.words = Arc::new(
        ["kahnemanian".to_string(), "ngata".to_string()]
            .into_iter()
            .collect(),
    );
    assert!(flagged(&check_with(&o, &[seg(1, K::Paragraph, text)], false), "spelling").is_empty());
    let learned = prose::source_words(
        ["Ngata argued. Ngata wrote again.", "Plain words only."].into_iter(),
        100,
    );
    assert!(learned.contains("ngata"));
    assert!(!learned.contains("plain"));
}

#[test]
fn one_variety_of_english() {
    let segs = [
        seg(
            1,
            K::Paragraph,
            "The colour of the centre was analysed by the organisation.",
        ),
        seg(2, K::Paragraph, "The color was then compared."),
    ];
    // Auto: the UK majority wins and the US word is reported.
    let auto = check_with(&opts(DocumentStyle::Apa7, WritingDialect::Auto), &segs, false);
    let mix: Vec<_> = auto.iter().filter(|i| i.rule == "dialect_mix").collect();
    assert_eq!(mix.len(), 1, "{auto:?}");
    assert_eq!(mix[0].flagged, "color");
    assert_eq!(mix[0].suggestions, vec!["colour"]);
    // US chosen: the UK words are reported with US spellings.
    let us = check_with(&opts(DocumentStyle::Apa7, WritingDialect::Us), &segs, false);
    let words = flagged(&us, "dialect_spelling");
    assert!(
        words.contains(&"colour".to_string()) && words.contains(&"centre".to_string()),
        "{words:?}"
    );
    let colour = us.iter().find(|i| i.flagged == "colour").unwrap();
    assert_eq!(colour.suggestions, vec!["color"]);
    // Suggestions Folio writes follow the paper's variety.
    let uk = check_with(
        &opts(DocumentStyle::Apa7, WritingDialect::Uk),
        &[seg(3, K::Paragraph, "We will perform an analysis of the data.")],
        false,
    );
    assert_eq!(
        uk.iter()
            .find(|i| i.rule == "nominalisation")
            .unwrap()
            .suggestions,
        vec!["analyse"]
    );
    // US punctuation with quotations, only in US English.
    let q = seg(4, K::Paragraph, "They called it \"temporary\".");
    assert_eq!(
        flagged(
            &check_with(
                &opts(DocumentStyle::Apa7, WritingDialect::Us),
                std::slice::from_ref(&q),
                false
            ),
            "quote_punct"
        ),
        vec!["\"."]
    );
    assert!(flagged(
        &check_with(&opts(DocumentStyle::Apa7, WritingDialect::Uk), &[q], false),
        "quote_punct"
    )
    .is_empty());
}

#[test]
fn paper_wide_consistency() {
    let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let segs = [
        seg(1, K::Heading, "Method and results"),
        seg(2, K::Paragraph, &format!("Student well-being fell, and the NHS and the OECD reported it {CITE}.")),
        seg(3, K::Paragraph, &format!("Well-being recovered later, though wellbeing in rural areas did not {CITE}.")),
        seg(4, K::Paragraph, &format!("The Organisation for Economic Co-operation and Development (OECD) agreed {CITE}.")),
        seg(5, K::Paragraph, &format!("About 45% of 12,500 students and 3,200 parents replied, and 30% of 14000 staff, while 20 percent declined {CITE}.")),
        seg(6, K::Paragraph, &format!("They called it \u{201C}a crisis\u{201D} and \u{201C}a reckoning\u{201D} and \"a test\" {CITE}.")),
    ];
    let issues = check_with(&o, &segs, false);
    assert_eq!(flagged(&issues, "heading_case"), vec!["Method and results"]);
    assert_eq!(
        issues
            .iter()
            .find(|i| i.rule == "heading_case")
            .unwrap()
            .suggestions,
        vec!["Method and Results"]
    );
    assert_eq!(flagged(&issues, "hyphen_mix"), vec!["wellbeing"]);
    // OECD is used before it is defined; NHS is a known abbreviation.
    assert_eq!(flagged(&issues, "abbreviation"), vec!["OECD"]);
    assert_eq!(flagged(&issues, "percent_mix"), vec!["percent"]);
    assert_eq!(flagged(&issues, "thousands_mix"), vec!["14000"]);
    assert_eq!(flagged(&issues, "quote_style_mix"), vec!["\"", "\""]);
    // MLA: headings only need to agree with each other.
    let mla = check_with(
        &opts(DocumentStyle::Mla9, WritingDialect::Us),
        &[
            seg(1, K::Heading, "The Rise of the Market"),
            seg(2, K::Heading, "The Fall of the Market"),
            seg(3, K::Heading, "What came after the fall"),
        ],
        false,
    );
    assert_eq!(flagged(&mla, "heading_case"), vec!["What came after the fall"]);
    assert_eq!(
        flagged(
            &check_with(&o, &[seg(1, K::Heading, "Results.")], false),
            "heading_period"
        ),
        vec!["."]
    );
}

#[test]
fn readability_is_information() {
    let para = "The samples were collected in May. The samples were weighed by hand. The samples were stored at four degrees. The results were then analysed by the team.";
    let r = Checker::shared().check(
        &[seg(1, K::Paragraph, para)],
        &opts(DocumentStyle::Apa7, WritingDialect::Us),
        false,
    );
    assert_eq!(flagged(&r.issues, "sentence_starts"), vec!["The"]);
    let passive = r
        .issues
        .iter()
        .find(|i| i.rule == "passive_share")
        .expect("passive share");
    assert_eq!(passive.severity, csm::WritingSeverity::Info);
    assert!(passive.message.starts_with("4 of 4"), "{}", passive.message);
    let p = &r.paragraphs[0];
    assert_eq!(p.sentences, 4);
    assert!(p.grade_level.is_none(), "under 30 words: no grade level");
    let long = "word ".repeat(260);
    let r = Checker::shared().check(
        &[seg(2, K::Paragraph, &format!("{long}end."))],
        &opts(DocumentStyle::Apa7, WritingDialect::Us),
        false,
    );
    assert!(r.issues.iter().any(|i| i.rule == "long_paragraph"));
    assert!(r.issues.iter().any(|i| i.rule == "run_on"));
    assert!(r.paragraphs[0].grade_level.is_some());
}

#[cfg(feature = "harper")]
#[test]
fn deep_pass_adds_harper_grammar_without_duplicates() {
    // Harper is opt-in: the paper turns its second opinion on.
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    o.rules_on.insert(prose::HARPER_SWITCH.into());
    let s = seg(
        1,
        K::Paragraph,
        "The council will try and reduce the cost. He go to the meeting every week.",
    );
    let fast = check_with(&o, std::slice::from_ref(&s), false);
    let deep = Checker::shared().check(std::slice::from_ref(&s), &o, true);
    assert!(deep.deep);
    assert!(deep.issues.len() >= fast.len());
    assert!(
        deep.issues.iter().any(|i| i.rule.starts_with("harper:")),
        "{:?}",
        deep.issues
    );
    for i in deep.issues.iter().filter(|i| i.rule.starts_with("harper:")) {
        assert!(deep
            .rules
            .iter()
            .any(|r| r.id == i.rule && r.engine == "harper" && !r.explanation.is_empty()));
        assert!(
            !fast.iter().any(|f| f.start < i.end && f.end > i.start),
            "reported twice: {i:?}"
        );
    }
    // Offsets are UTF-16, matching the editor.
    let e = seg(2, K::Paragraph, "😀 The resluts were clear.");
    let r = check_with(&o, &[e], false);
    let sp = r.iter().find(|i| i.rule == "spelling").unwrap();
    assert_eq!((sp.start, sp.end), (7, 14));
}

/// A 5,000-word paper of distinct sentences.
fn paper(words: usize) -> Vec<WritingSegment> {
    let subj = [
        "Researchers",
        "The authors",
        "Local governments",
        "Coastal communities",
        "Recent surveys",
        "Students",
        "Policy makers",
        "Households",
        "Insurers",
        "Hospitals",
        "Farmers",
        "Teachers",
    ];
    let verb = [
        "examined",
        "reported",
        "described",
        "questioned",
        "measured",
        "compared",
        "reviewed",
        "challenged",
        "documented",
        "estimated",
        "discussed",
        "observed",
    ];
    let adj = [
        "significant",
        "modest",
        "uneven",
        "persistent",
        "regional",
        "economic",
        "social",
        "historical",
        "limited",
        "broad",
        "complex",
        "gradual",
    ];
    let noun = [
        "effects",
        "changes",
        "costs",
        "patterns",
        "risks",
        "outcomes",
        "responses",
        "differences",
        "trends",
        "benefits",
        "limitations",
        "decisions",
    ];
    let tail = [
        "in several regions",
        "over the last decade",
        "across income groups",
        "during the study period",
        "in rural areas",
        "after the policy changed",
        "within the sample",
        "for most participants",
        "in the second phase",
    ];
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    let mut out = Vec::new();
    let mut count = 0;
    let mut id = 1;
    while count < words {
        let mut p = String::new();
        for _ in 0..5 {
            let s = format!(
                "{} {} {} {} {}, and {} {} the {} {}. ",
                subj[next(12)],
                verb[next(12)],
                adj[next(12)],
                noun[next(12)],
                tail[next(9)],
                subj[next(12)].to_lowercase(),
                verb[next(12)],
                adj[next(12)],
                noun[next(12)]
            );
            p.push_str(&s);
        }
        count += p.split_whitespace().count();
        out.push(seg(id, K::Paragraph, p.trim()));
        id += 1;
    }
    out
}

#[test]
fn a_5000_word_paper_is_checked_in_under_300_ms() {
    Checker::warm();
    let segs = paper(5000);
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Auto);
    // Harper is opt-in; this test also measures its deep pass.
    o.rules_on.insert(prose::HARPER_SWITCH.into());
    let checker = Checker::new(); // a cold cache (the dictionary is shared and already loaded)
    let r = checker.check(&segs, &o, false);
    assert_eq!(r.reused, 0);
    assert!(
        r.elapsed_ms < budget_ms(),
        "fast pass took {} ms for {} passages",
        r.elapsed_ms,
        segs.len()
    );
    // Editing one paragraph re-checks only that paragraph.
    let mut edited = segs.clone();
    edited[3].text.push_str(" The councils was slow.");
    let r2 = checker.check(&edited, &o, false);
    assert_eq!(r2.checked, 1);
    assert!(
        r2.elapsed_ms < budget_ms() / 6,
        "incremental check took {} ms",
        r2.elapsed_ms
    );
    // The deep pass (Harper's) after one edit reuses every other paragraph's result.
    if !prose::HARPER {
        return;
    }
    let _ = checker.check(&segs, &o, true);
    let t = std::time::Instant::now();
    let r3 = checker.check(&edited, &o, true);
    assert!(r3.deep);
    eprintln!("deep pass, one paragraph changed: {} ms", t.elapsed().as_millis());
}

#[test]
fn folios_own_engine_checks_5000_words_in_under_300_ms() {
    Checker::warm();
    let clean = paper(5000);
    let o = Options {
        engine: prose::Engine::Own,
        ..opts(DocumentStyle::Apa7, WritingDialect::Auto)
    };
    let r = Checker::new().check(&clean, &o, true);
    eprintln!("own engine, 5,000 clean words: {} ms", r.elapsed_ms);
    assert!(r.elapsed_ms < budget_ms(), "own engine took {} ms", r.elapsed_ms);
    let mut segs = clean;
    // Twenty slips that need spelling suggestions and grammar notes.
    for (n, s) in segs.iter_mut().enumerate().take(20) {
        s.text.push_str(if n % 2 == 0 {
            " The resluts was recieved by the comittee."
        } else {
            " Their are less studies then expected, it is unclear weather they matter."
        });
    }
    let checker = Checker::new(); // a cold cache (the word list is shared and already loaded)
    let r = checker.check(&segs, &o, true);
    assert_eq!(r.reused, 0);
    assert!(!r.deep, "Folio's own engine has no separate deep pass");
    assert_eq!(r.engine, prose::ENGINE_OWN);
    assert!(r
        .issues
        .iter()
        .any(|i| i.rule == "spelling" && i.suggestions.first().is_some_and(|s| s == "results")));
    assert!(r.issues.iter().any(|i| i.rule == "there_their"));
    assert!(
        r.elapsed_ms < budget_ms(),
        "own engine took {} ms for {} passages",
        r.elapsed_ms,
        segs.len()
    );
    eprintln!("own engine, 5,000 words with 20 slips: {} ms", r.elapsed_ms);
}

#[test]
fn folios_own_engine_checks_alone_by_default() {
    // Owner's decision (Dec 4 2026): Folio's own engine is the default; Harper is opt-in.
    let o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    assert_eq!(o.effective_engine(), prose::Engine::Own);
    let r = Checker::shared().check(
        &[seg(1, K::Paragraph, "He go to the meeting every week.")],
        &o,
        true,
    );
    assert_eq!(r.engine, prose::ENGINE_OWN);
    assert!(r.issues.iter().all(|i| !i.rule.starts_with("harper:")));
    if prose::HARPER {
        let mut on = opts(DocumentStyle::Apa7, WritingDialect::Us);
        on.rules_on.insert(prose::HARPER_SWITCH.into());
        assert_eq!(on.effective_engine(), prose::Engine::WithHarper);
        let info = prose::catalogue(DocumentStyle::Apa7)
            .into_iter()
            .find(|r| r.id == prose::HARPER_SWITCH)
            .expect("switch listed");
        assert!(!info.default_on);
    }
}

#[test]
fn the_paper_switch_turns_harper_off() {
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    o.rules_off.insert(prose::HARPER_SWITCH.into());
    assert_eq!(o.effective_engine(), prose::Engine::Own);
    let r = Checker::shared().check(
        &[seg(1, K::Paragraph, "He go to the meeting every week.")],
        &o,
        true,
    );
    assert_eq!(r.engine, prose::ENGINE_OWN);
    assert!(r.issues.iter().all(|i| !i.rule.starts_with("harper:")));
    let all = prose::catalogue(DocumentStyle::Apa7);
    assert_eq!(all.iter().any(|r| r.id == prose::HARPER_SWITCH), prose::HARPER);
}

/// 300 ms on a student's computer; shared CI runners are slower and noisier.
fn budget_ms() -> u32 {
    if std::env::var_os("CI").is_some() {
        900
    } else {
        300
    }
}

/// English learner tips are off unless the student turns them on for the paper (ADR-0050 §10).
#[test]
fn learner_tips_are_opt_in() {
    let text = "She is a teacher since 2010, and the factors related with stress were measured.";
    let mut o = opts(DocumentStyle::Apa7, WritingDialect::Us);
    let issues = check_with(&o, &[seg(1, K::Paragraph, text)], false);
    assert!(flagged(&issues, "learner_tip").is_empty(), "{issues:?}");
    o.rules_on.insert("learner_tip".into());
    let issues = check_with(&o, &[seg(1, K::Paragraph, text)], false);
    assert_eq!(
        flagged(&issues, "learner_tip"),
        vec!["is".to_string(), "with".to_string()]
    );
    let info = prose::catalogue(DocumentStyle::Apa7);
    assert!(info.iter().any(|r| r.id == "learner_tip" && !r.default_on));
}

/// The English-as-a-second-language scenario's draft (ui/e2e/scenarios/02): every slip is found
/// with the default settings, Harper or not.
#[test]
fn second_language_draft_from_the_scenario() {
    let segs = [
        "Many study shows that feedback help the learners.",
        "The informations in these researchs are useful for teachers.",
        "In other hand, some learners doesn't read the comments.",
    ];
    for engine in [prose::Engine::Own, prose::Engine::WithHarper] {
        let o = Options {
            engine,
            ..opts(DocumentStyle::Apa7, WritingDialect::Us)
        };
        let all: Vec<WritingIssue> = segs
            .iter()
            .enumerate()
            .flat_map(|(i, t)| check_with(&o, &[seg(100 + i, K::Paragraph, t)], true))
            .collect();
        let words: Vec<String> = all.iter().map(|i| i.flagged.to_lowercase()).collect();
        for want in [
            "study",
            "help",
            "informations",
            "researchs",
            "in other hand",
            "doesn't",
        ] {
            assert!(
                words.iter().any(|w| w == want),
                "{engine:?}: {want} not flagged in {words:?}"
            );
        }
    }
}
