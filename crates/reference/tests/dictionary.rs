//! The built-in dictionary and thesaurus (WordNet 3.1 with Folio's word forms).

use csm::{LabelKind, ThesaurusRequest, WordClass};
use reference::{define, thesaurus};

fn req(passage: &str, word: &str) -> ThesaurusRequest {
    let byte = passage.find(word).expect("word in passage");
    let start = passage[..byte].encode_utf16().count() as u32;
    ThesaurusRequest {
        passage: passage.into(),
        start,
        end: start + word.encode_utf16().count() as u32,
        block_quote: false,
    }
}

#[test]
fn a_word_has_its_meanings_by_part_of_speech_with_examples_and_forms() {
    let d = define("dog");
    assert_eq!(d.work.name, "WordNet");
    assert_eq!(d.work.edition.as_deref(), Some("3.1"));
    let noun = d
        .entries
        .iter()
        .find(|e| e.class == WordClass::Noun)
        .expect("noun");
    assert_eq!(noun.lemma, "dog");
    assert!(noun.form_of.is_none());
    let first = &noun.senses[0];
    assert_eq!(first.number, 1);
    assert!(first.definition.contains("domesticated"), "{}", first.definition);
    assert!(first.synonyms.iter().any(|s| s == "domestic dog"));
    assert!(first.broader.iter().any(|s| s == "canine"));
    assert!(!first.examples.is_empty());
    assert_eq!(first.category, "animal");
    assert!(noun
        .inflections
        .iter()
        .any(|i| i.label == "plural" && i.form == "dogs"));
    assert!(
        d.entries.iter().any(|e| e.class == WordClass::Verb),
        "to dog (follow)"
    );
}

#[test]
fn inflected_forms_find_their_dictionary_word() {
    let d = define("mice");
    let e = &d.entries[0];
    assert_eq!(e.lemma, "mouse");
    assert_eq!(e.form_of.as_deref(), Some("plural of \u{201C}mouse\u{201D}"));
    let d = define("ran");
    assert!(d.entries.iter().any(|e| e.lemma == "run"
        && e.class == WordClass::Verb
        && e.form_of.as_deref() == Some("past tense of \u{201C}run\u{201D}")));
    let d = define("better");
    assert!(d.entries.iter().any(|e| e.lemma == "good"));
}

#[test]
fn antonyms_register_labels_and_spellings() {
    let d = define("good");
    let adj = d
        .entries
        .iter()
        .find(|e| e.class == WordClass::Adjective)
        .expect("adjective");
    assert!(adj.senses.iter().any(|s| s.antonyms.iter().any(|a| a == "bad")));
    // "huge" is a satellite of "large": its opposites come through its head.
    let d = define("huge");
    assert!(
        d.entries[0].senses[0].antonyms.iter().any(|a| a == "small"),
        "{:?}",
        d.entries[0].senses[0]
    );
    // WordNet labels "no-brainer" as a colloquialism.
    let d = define("no-brainer");
    assert!(d.entries[0].senses.iter().any(|s| s
        .labels
        .iter()
        .any(|l| l.kind == LabelKind::Usage && l.text == "colloquialism")));
    let d = define("colour");
    let v = d.spelling.expect("US/UK");
    assert_eq!((v.us.as_str(), v.uk.as_str()), ("color", "colour"));
    assert!(!d.entries.is_empty(), "British spellings are found too");
}

#[test]
fn unknown_words_suggest_near_spellings_and_never_invent() {
    let d = define("recieve");
    assert!(d.entries.is_empty());
    assert!(
        d.did_you_mean.iter().any(|s| s == "receive"),
        "{:?}",
        d.did_you_mean
    );
    let d = define("zzqxv");
    assert!(d.entries.is_empty());
    let d = define("   ");
    assert!(d.entries.is_empty() && d.did_you_mean.is_empty());
    // Phrases the dictionary has.
    assert!(!define("look into").entries.is_empty());
    assert!(!define("ice-cream").entries.is_empty());
}

#[test]
fn synonyms_are_grouped_by_meaning_and_written_in_the_words_form() {
    let r = thesaurus(&req("The researchers ran a second survey in 2021.", "ran"));
    assert!(r.refusal.is_none(), "{:?}", r.refusal);
    assert_eq!(r.lemma.as_deref(), Some("run"));
    assert_eq!(r.class_here, Some(WordClass::Verb));
    assert_eq!(r.form_here.as_deref(), Some("past tense"));
    let fitting: Vec<_> = r.groups.iter().filter(|g| g.fits).collect();
    assert!(!fitting.is_empty());
    assert!(r.groups.iter().all(|g| g.fits || g.class != WordClass::Verb));
    // "conduct" for "run" (direct, manage) is offered in the past tense.
    let all: Vec<_> = fitting.iter().flat_map(|g| g.options.iter()).collect();
    let o = all.iter().find(|o| o.word == "operate").expect("operate offered");
    assert_eq!(o.replacement, "operated");
    // "run" has many meanings: each group says which one it is for.
    assert!(fitting[0]
        .cautions
        .iter()
        .any(|c| c.contains("meanings as a verb")));
}

#[test]
fn capitals_and_plurals_follow_the_selected_word() {
    let r = thesaurus(&req("Results were mixed. Studies disagree.", "Studies"));
    assert_eq!(r.class_here, Some(WordClass::Noun));
    let opts: Vec<_> = r
        .groups
        .iter()
        .filter(|g| g.fits)
        .flat_map(|g| &g.options)
        .collect();
    let o = opts.iter().find(|o| o.word == "survey").expect("survey");
    assert_eq!(o.replacement, "Surveys");
}

#[test]
fn informal_synonyms_and_other_meanings_are_flagged() {
    let r = thesaurus(&req("The exam was an easy task for her.", "easy"));
    let opts: Vec<_> = r.groups.iter().flat_map(|g| &g.options).collect();
    assert!(!opts.is_empty());
    // A noun used as a noun does not offer verb synonyms as fitting.
    let r = thesaurus(&req("The bank raised its rates.", "bank"));
    assert_eq!(r.class_here, Some(WordClass::Noun));
    assert!(r
        .groups
        .iter()
        .filter(|g| !g.fits)
        .all(|g| g.class != WordClass::Noun));
    assert!(r
        .groups
        .iter()
        .filter(|g| !g.fits)
        .all(|g| g.cautions.iter().any(|c| c.contains("reads as a noun"))));
}

#[test]
fn words_inside_a_quotation_are_never_offered_for_replacement() {
    let p = "Smith (2020) calls it \u{201C}a huge mistake\u{201D}, and others agree.";
    let r = thesaurus(&req(p, "huge"));
    assert!(r.quoted);
    let why = r.refusal.expect("refused");
    assert!(why.contains("inside a quotation"), "{why}");
    let r = thesaurus(&ThesaurusRequest {
        block_quote: true,
        ..req("A huge change followed.", "huge")
    });
    assert!(r.quoted && r.refusal.is_some());
    // Outside the quotation the same word is fine.
    let r = thesaurus(&req(p, "others"));
    assert!(!r.quoted);
}

#[test]
fn a_selection_that_is_not_a_word_is_refused_in_words() {
    let r = thesaurus(&ThesaurusRequest {
        passage: "Results were mixed.".into(),
        start: 0,
        end: 3,
        block_quote: false,
    });
    assert!(r.refusal.expect("refused").contains("Select one word"));
    let r = thesaurus(&req("We will look into it.", "look into"));
    assert!(r.refusal.is_none(), "{:?}", r.refusal);
    assert!(r
        .groups
        .iter()
        .flat_map(|g| &g.options)
        .any(|o| o.word == "investigate"));
}
