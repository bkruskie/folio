//! Rules for patterns that second-language writers of English often get wrong (ADR-0050 §10):
//! the number of a noun after a quantifier ("many study", "one of the reason", "every
//! students"), plurals of uncountable nouns ("informations"), fixed expressions and their
//! prepositions ("in other hand", "despite of"), verb patterns ("suggest to do", "make them to
//! go"), the present perfect with "since"/"for", and word order in questions.
//!
//! Findings Folio is sure of use ordinary rules that are always on (`noun_number`, `idiom`,
//! `verb_pattern`). Those that are usually but not always wrong are English learner tips
//! (`learner_tip`): off by default, turned on per paper by a student who wants them. Every
//! message says what English expects and why, with an example, for a reader learning the
//! language rather than a reader who slipped.

use super::{finite_at, first_word, mass_like, MASS, PERSON_PLURALS, S};
use crate::lexicon::tag as L;
use crate::rules::{match_case, Ctx};
use crate::tagger::Tag;

pub const TIP: &str = "learner_tip";

pub(super) fn run(cx: &mut Ctx<'_>, s: &S<'_>) {
    noun_number(cx, s);
    uncountable_plural(cx, s);
    idioms(cx, s);
    verb_patterns(cx, s);
    since_for(cx, s);
    question_order(cx, s);
}

/// Plurals learners form for uncountable nouns; they are not English words at all, so the
/// spelling check leaves them to this rule and its explanation.
pub const UNCOUNTABLE_PLURALS: &[(&str, &str)] = &[
    ("informations", "information"),
    ("advices", "advice"),
    ("feedbacks", "feedback"),
    ("knowledges", "knowledge"),
    ("equipments", "equipment"),
    ("softwares", "software"),
    ("furnitures", "furniture"),
    ("homeworks", "homework"),
    ("luggages", "luggage"),
    ("baggages", "baggage"),
    ("researchs", "research"),
];

/// Plurals that are also verb forms ("she researches", "the evidence evidences…"): a problem only
/// where a noun stands.
const UNCOUNTABLE_VERB_PLURALS: &[(&str, &str)] = &[
    ("evidences", "evidence"),
    ("researches", "research"),
    ("progresses", "progress"),
];

/// Words that ask for a plural noun after them.
const PLURAL_QUANT: &[&str] = &[
    "many", "several", "various", "numerous", "few", "both", "these", "those", "multiple", "two", "three",
    "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty", "thirty", "forty",
    "fifty",
];
/// Words that ask for a singular noun after them.
const SINGULAR_QUANT: &[&str] = &["every", "each", "another", "this"];
/// Plural-looking nouns that are singular or either ("a series", "each species").
const NOT_PLURAL: &[&str] = &[
    "series",
    "species",
    "means",
    "news",
    "headquarters",
    "whereabouts",
    "crossroads",
    "barracks",
    "thanks",
    "odds",
    "kudos",
    "lens",
    "bus",
    "gas",
    "basis",
    "analysis",
    "status",
    "census",
    "virus",
    "focus",
    "bonus",
    "campus",
    "consensus",
    "corpus",
    "apparatus",
    "data",
    "media",
    "criteria",
    "phenomena",
    "people",
];
/// Group nouns: "one of the band" can mean one of its members.
const COLLECTIVE: &[&str] = &[
    "band",
    "crowd",
    "gang",
    "army",
    "unit",
    "community",
    "population",
    "generation",
    "household",
    "party",
    "pair",
    "family",
    "team",
    "crew",
    "class",
    "staff",
    "group",
    "audience",
    "public",
    "committee",
    "council",
    "board",
    "jury",
    "faculty",
    "cast",
    "choir",
    "orchestra",
    "tribe",
    "nation",
    "family",
    "company",
    "firm",
    "union",
    "league",
    "alliance",
    "coalition",
    "panel",
];
/// Nouns that count other things ("two hundred", "several dozen", "two percent").
const NUMBER_NOUNS: &[&str] = &[
    "hundred", "thousand", "million", "billion", "trillion", "dozen", "score", "percent", "per", "times",
    "kind", "sort", "type",
];

fn plain_word(s: &S<'_>, i: usize) -> bool {
    s.word(i)
        && s.surface(i).chars().next().is_some_and(char::is_lowercase)
        && !s.w(i).contains(['\'', '\u{2019}', '-'])
}

/// A singular countable noun that can take a plural: not uncountable, not a name.
fn singular_countable(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    let b = s.bits(i);
    plain_word(s, i)
        && b & L::NOUN != 0
        && b & L::PLURAL == 0
        && !MASS.contains(&w)
        && !NUMBER_NOUNS.contains(&w)
        && !super::EITHER.contains(&w)
        && !COLLECTIVE.contains(&w)
        && s.lex.countable(w)
}

/// A plural noun (no singular reading) that is not one of the plural-looking singulars.
fn plural_only(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    let b = s.bits(i);
    plain_word(s, i)
        && b & L::PLURAL != 0
        && b & L::NOUN == 0
        && b & L::ADJ == 0
        && !NOT_PLURAL.contains(&w)
        && !w.ends_with("ics")
        && s.lex.singular_of(w).is_some()
}

/// The head noun of a phrase starting at `j` after adjectives and adverbs.
fn skip_modifiers(s: &S<'_>, mut j: usize) -> usize {
    while j < s.len()
        && s.word(j)
        && (matches!(s.tag(j), Tag::Adv)
            || (s.tag(j) == Tag::Adj && s.bits(j) & (L::NOMINAL | L::PAST | L::PART) == 0))
    {
        j += 1;
    }
    j
}

/// The noun at `n` ends its phrase and reads as a noun here. A noun after it makes it a modifier
/// ("many study participants", "two decimal places") unless that word is a verb with an object
/// ("many study shows that…"). A word that is also a verb or an adjective needs a verb after it,
/// or to end the phrase where it cannot be a verb ("these change the result" has a verb
/// "change"; "Many study abroad" can mean "many people study").
fn noun_here(s: &S<'_>, q: usize, n: usize) -> bool {
    let next = n + 1;
    if s.is(next, &["-", "'s", "\u{2019}s", "'", "\u{2019}"]) {
        return false;
    }
    // A plural the word list has no part of speech for ("distributions").
    let bare_plural = s.word(next)
        && s.bits(next) == 0
        && s.w(next)
            .strip_suffix('s')
            .is_some_and(|st| s.lex.bits_lower(st) & L::NOUN != 0);
    // "these cabinet and agency appointments": coordinated modifiers.
    if s.is(next, &["and", "or"])
        && s.word(next + 1)
        && s.bits(next + 1) & L::NOMINAL != 0
        && s.bits(next + 2) & L::NOMINAL != 0
    {
        return false;
    }
    if bare_plural || (s.word(next) && s.bits(next) & L::NOMINAL != 0) {
        return s.bits(next) & L::VERB_S != 0
            && (matches!(
                s.tag(next + 1),
                Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj | Tag::Num
            ) || (s.is(next + 1, &["that"]) && !finite_at(s, next + 2) && s.tag(next + 2) != Tag::Verb));
    }
    let finite_next = finite_at(s, next) || s.tag(next) == Tag::Do;
    if s.bits(n) & L::ADJ != 0 {
        return finite_next;
    }
    if s.bits(n) & L::VERBAL == 0 || finite_next {
        return true;
    }
    let end_phrase = s.punct(next) || matches!(s.tag(next), Tag::Prep | Tag::Conj | Tag::Sub | Tag::Wh);
    let clause_start = q == first_word(s) || (q > 0 && s.punct(q - 1));
    let pronoun_like = s.is(q, &["these", "those", "both", "many", "several", "few"]);
    end_phrase && !(clause_start && pronoun_like)
}

fn noun_number(cx: &mut Ctx<'_>, s: &S<'_>) {
    let mut i = 0;
    while i < s.len() {
        let w = s.w(i).to_string();
        // "one of the reason" → "one of the reasons"
        if w == "one"
            && s.is(i + 1, &["of"])
            && s.is(
                i + 2,
                &[
                    "the", "these", "those", "my", "our", "their", "his", "her", "its", "your",
                ],
            )
        {
            let n = skip_modifiers(s, i + 3);
            if singular_countable(s, n) && noun_here(s, i + 2, n) {
                if let Some(pl) = s.lex.plural_of(s.w(n)) {
                    let (a, b) = s.span(n);
                    cx.push(
                        "noun_number",
                        a,
                        b,
                        format!(
                            "After \"one of the\", the noun is plural: one of several {pl}. Write \"one of the {pl}\"."
                        ),
                        vec![match_case(&s.surface(n), &pl)],
                    );
                    i = n + 1;
                    continue;
                }
            }
        }
        // "a number of study", "a couple of reason"
        let after_of = (s.is(i, &["number", "couple", "range"])
            && s.is(i.saturating_sub(1), &["a", "large", "small", "growing", "great"])
            && s.is(i + 1, &["of"]))
        .then_some(i + 2);
        // "the most numerous branch", "too many take": an adjective or a pronoun here.
        let degree = i > 0 && s.is(i - 1, &["most", "more", "less", "very", "so", "too", "how", "as"]);
        if (PLURAL_QUANT.contains(&w.as_str()) && !degree) || after_of.is_some() {
            // "a few" and "few" both ask for a plural; "the two" too.
            let n = skip_modifiers(s, after_of.unwrap_or(i + 1));
            // "these" or "those" before "who" or a verb are pronouns; "both … and".
            if singular_countable(s, n)
                && noun_here(s, i, n)
                && !(s.is(i, &["both"]) && s.is(n + 1, &["and", "or"]))
            {
                if let Some(pl) = s.lex.plural_of(s.w(n)) {
                    let (a, b) = s.span(n);
                    let q = s.surface(i);
                    cx.push(
                        "noun_number",
                        a,
                        b,
                        format!(
                            "After \"{}\", English uses the plural: \"{} {pl}\". A countable noun takes -s when there is more than one.",
                            if after_of.is_some() { format!("a {q} of") } else { q.clone() },
                            if after_of.is_some() { format!("a {q} of") } else { q.to_lowercase() },
                        ),
                        vec![match_case(&s.surface(n), &pl)],
                    );
                    i = n + 1;
                    continue;
                }
            }
        }
        // "every students", "each countries", "another studies", "this results"
        if SINGULAR_QUANT.contains(&w.as_str()) && i + 1 < s.len() {
            let n = skip_modifiers(s, i + 1);
            let next_nominal = s.word(n + 1)
                && s.bits(n + 1) & L::NOMINAL != 0
                && matches!(s.tag(n + 1), Tag::Noun | Tag::Plural);
            // "this means", "another takes": a verb after a pronoun.
            let verb_reading =
                (s.bits(n) & L::VERB_S != 0 && !finite_at(s, n + 1)) || (w == "this" && n != i + 1);
            if plural_only(s, n) && !next_nominal && !verb_reading && !s.is(n + 1, &["of", "'", "\u{2019}"]) {
                if let Some(sg) = s.lex.singular_of(s.w(n)) {
                    let (a, b) = s.span(n);
                    cx.push(
                        "noun_number",
                        a,
                        b,
                        format!(
                            "\"{}\" is followed by a singular noun: \"{} {sg}\" (to speak of all of them, use \"all\" with the plural).",
                            match_case("A", &w),
                            w
                        ),
                        vec![match_case(&s.surface(n), &sg)],
                    );
                    i = n + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
}

/// A word stands where a noun goes: after a determiner, an adjective, a preposition, "of".
fn noun_slot(s: &S<'_>, i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let p = i - 1;
    matches!(s.tag(p), Tag::Det | Tag::Poss | Tag::Adj | Tag::Num)
        || (s.tag(p) == Tag::Prep && !s.is(p, &["to"]))
        || s.is(
            p,
            &[
                "many",
                "more",
                "most",
                "much",
                "some",
                "any",
                "such",
                "and",
                "or",
                "of",
                "these",
                "those",
                "provide",
                "provides",
                "provided",
                "collect",
                "collected",
                "gather",
                "gathered",
                "share",
                "shared",
                "need",
                "needs",
                "give",
                "gives",
                "gave",
            ],
        )
}

fn uncountable_plural(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        if !s.word(i) {
            continue;
        }
        let w = s.w(i);
        let sing = UNCOUNTABLE_PLURALS
            .iter()
            .find(|(p, _)| *p == w)
            .map(|(_, sg)| *sg)
            .or_else(|| {
                UNCOUNTABLE_VERB_PLURALS
                    .iter()
                    .find(|(p, _)| *p == w)
                    .filter(|_| {
                        noun_slot(s, i)
                            && !matches!(s.tag(i.saturating_sub(1)), Tag::Subj | Tag::Modal | Tag::To)
                            && !matches!(s.tag(i + 1), Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj)
                    })
                    .map(|(_, sg)| *sg)
            });
        let Some(sg) = sing else { continue };
        let (a, b) = s.span(i);
        cx.push(
            "noun_number",
            a,
            b,
            format!(
                "\"{sg}\" is uncountable in English: it has no plural. Write \"{sg}\" (for one item, \"a piece of {sg}\"; for several, \"pieces of {sg}\" or another countable word such as \"{}\").",
                match sg {
                    "information" => "facts, details",
                    "advice" => "suggestions",
                    "feedback" => "comments",
                    "evidence" => "findings, sources",
                    "research" => "studies",
                    "knowledge" => "skills, insights",
                    "equipment" => "tools, devices",
                    "software" => "programs, applications",
                    "homework" => "assignments",
                    _ => "items",
                }
            ),
            vec![match_case(&s.surface(i), sg)],
        );
    }
}

/// One fixed expression: the words (alternatives per position), which positions are replaced,
/// the replacement, an explanation for a learner, and whether Folio is sure (always on) or it is
/// a learner tip (opt-in).
struct Idiom {
    words: &'static [&'static [&'static str]],
    /// Positions `from..to` within `words` that are replaced.
    from: usize,
    to: usize,
    fix: &'static str,
    why: &'static str,
    sure: bool,
    /// Extra condition on the sentence at the start position.
    when: fn(&S<'_>, usize) -> bool,
}

fn always(_: &S<'_>, _: usize) -> bool {
    true
}
fn verb_slot_before(s: &S<'_>, i: usize) -> bool {
    i > 0
        && (matches!(
            s.tag(i - 1),
            Tag::Subj | Tag::Modal | Tag::To | Tag::Neg | Tag::Do | Tag::Plural
        ) || s.is(i - 1, &["they", "we", "i", "you", "students", "people"]))
}
fn not_after_determiner(s: &S<'_>, i: usize) -> bool {
    !(i > 0 && (matches!(s.tag(i - 1), Tag::Det | Tag::Poss | Tag::Adj) || s.is(i - 1, &["no"])))
}
fn not_children(s: &S<'_>, i: usize) -> bool {
    !s.is(i + 2, &["children", "kids", "a", "two", "three"])
}
fn then_comma(s: &S<'_>, i: usize) -> bool {
    s.tag(i + 4) == Tag::Punct(',')
}
fn then_object(s: &S<'_>, i: usize) -> bool {
    matches!(s.tag(i + 2), Tag::Det | Tag::Poss | Tag::Num | Tag::Proper)
        || s.is(i + 2, &["them", "him", "her", "us", "me", "it"])
}
fn not_respect(s: &S<'_>, i: usize) -> bool {
    !s.is(i + 2, &["respect", "regard"])
}

const MENTION: &[&str] = &["mention", "mentions", "mentioned", "mentioning"];
const EXPLAIN: &[&str] = &["explain", "explains", "explained", "explaining"];
const LISTEN: &[&str] = &["listen", "listens", "listened", "listening"];
const LACK: &[&str] = &["lack", "lacks", "lacked", "lacking"];
const REACH: &[&str] = &["reach", "reaches", "reached", "reaching"];
const CONTACT: &[&str] = &["contact", "contacts", "contacted", "contacting"];
const DO_FORMS: &[&str] = &["do", "does", "did", "doing", "done"];
const MAKE: &[&str] = &["make", "makes", "made", "making"];
const GO: &[&str] = &[
    "go",
    "goes",
    "went",
    "going",
    "gone",
    "come",
    "comes",
    "came",
    "coming",
    "return",
    "returns",
    "returned",
    "returning",
];
const SUFFER: &[&str] = &["suffer", "suffers", "suffered"];
const CONSIST: &[&str] = &["consist", "consists", "consisted", "consisting"];
const COMPRISE: &[&str] = &["comprise", "comprises"];
const PARTICIPATE: &[&str] = &["participate", "participates", "participated", "participating"];
const LOOK: &[&str] = &["look", "looks", "looked", "looking"];
const COPE: &[&str] = &["cope", "copes", "coped", "coping"];

const IDIOMS: &[Idiom] = &[
    Idiom { words: &[&["in", "on"], &["other"], &["hand"]], from: 0, to: 3, fix: "on the other hand",
        why: "The fixed expression is \"on the other hand\" (with \"on\" and \"the\"); it introduces a contrasting point.", sure: true, when: always },
    Idiom { words: &[&["in"], &["the"], &["other"], &["hand"]], from: 0, to: 4, fix: "on the other hand",
        why: "The fixed expression for a contrasting point is \"on the other hand\", with \"on\".", sure: true, when: then_comma },
    Idiom { words: &[&["despite"], &["of"]], from: 0, to: 2, fix: "despite",
        why: "\"Despite\" takes its noun directly (despite the cost); \"in spite of\" is the form with \"of\".", sure: true, when: always },
    Idiom { words: &[MENTION, &["about"]], from: 1, to: 2, fix: "",
        why: "The verb \"mention\" takes its object directly: \"mention the study\", not \"mention about the study\".", sure: true, when: not_after_determiner },
    Idiom { words: &[EXPLAIN, &["about"]], from: 1, to: 2, fix: "",
        why: "The verb \"explain\" takes its object directly: \"explain the result\" (\"talk about\" and \"write about\" do take \"about\").", sure: false, when: always },
    Idiom { words: &[EXPLAIN, &["me", "us", "him"]], from: 1, to: 2, fix: "to $",
        why: "\"Explain\" takes the thing explained as its object and the person with \"to\": \"explain it to me\", \"explain to us how…\".", sure: true, when: always },
    Idiom { words: &[LISTEN, &["the", "a", "an", "this", "these", "his", "her", "their", "our", "my", "your", "them", "him", "me", "us", "it"]], from: 0, to: 1, fix: "$ to",
        why: "\"Listen\" needs \"to\" before what is heard: \"listen to the recording\".", sure: true, when: always },
    Idiom { words: &[LACK, &["of"]], from: 1, to: 2, fix: "",
        why: "As a verb, \"lack\" takes its object directly: \"they lack time\". \"Lack of\" is the noun: \"a lack of time\".", sure: true, when: verb_slot_before },
    Idiom { words: &[&["lacks", "lacked"], &["of"]], from: 1, to: 2, fix: "",
        why: "As a verb, \"lack\" takes its object directly: \"the study lacks data\". \"Lack of\" is the noun: \"a lack of data\".", sure: true, when: always },
    Idiom { words: &[REACH, &["to"]], from: 1, to: 2, fix: "",
        why: "\"Reach\" takes its object directly: \"reach a conclusion\", \"reach the city\" (but \"reach out to someone\").", sure: false, when: then_object },
    Idiom { words: &[CONTACT, &["with"]], from: 1, to: 2, fix: "",
        why: "The verb \"contact\" takes its object directly: \"contact the author\". \"Contact with\" is the noun: \"in contact with\".", sure: false, when: verb_slot_before },
    Idiom { words: &[DO_FORMS, &["a", "many", "several", "some", "the", "no"], &["mistake", "mistakes", "error", "errors"]], from: 0, to: 1, fix: "make*",
        why: "English says \"make a mistake\" and \"make an error\", not \"do\".", sure: true, when: always },
    Idiom { words: &[DO_FORMS, &["mistakes", "errors"]], from: 0, to: 1, fix: "make*",
        why: "English says \"make mistakes\", not \"do mistakes\".", sure: true, when: always },
    Idiom { words: &[MAKE, &["a", "some", "the"], &["research"]], from: 0, to: 3, fix: "do research|conduct research",
        why: "\"Research\" is uncountable and is done or conducted: \"do research\", \"conduct research\", \"carry out a study\".", sure: false, when: always },
    Idiom { words: &[MAKE, &["research"]], from: 0, to: 2, fix: "do research|conduct research",
        why: "Research is done or conducted, not made: \"do research\", \"conduct research\".", sure: false, when: always },
    Idiom { words: &[&["each"], &["others"]], from: 0, to: 2, fix: "each other",
        why: "The expression is \"each other\", always singular.", sure: true, when: always },
    Idiom { words: &[&["an", "a"], &["another"]], from: 0, to: 2, fix: "another",
        why: "\"Another\" already contains \"an\" (an + other), so no article comes before it.", sure: true, when: always },
    Idiom { words: &[GO, &["to"], &["home"]], from: 1, to: 3, fix: "home",
        why: "\"Home\" works as an adverb after verbs of movement: \"go home\", \"return home\", without \"to\".", sure: true, when: always },
    Idiom { words: &[SUFFER, &["of"]], from: 1, to: 2, fix: "from",
        why: "The verb is \"suffer from\": \"patients suffer from anxiety\".", sure: true, when: always },
    Idiom { words: &[CONSIST, &["in"]], from: 1, to: 2, fix: "of",
        why: "To say what something is made of, use \"consist of\": \"the sample consists of 40 students\". (\"Consist in\" is a rarer, formal phrase meaning \"lie in\".)", sure: false, when: then_object },
    Idiom { words: &[COMPRISE, &["of"]], from: 1, to: 2, fix: "",
        why: "\"Comprise\" takes its object directly: \"the sample comprises 40 students\" (or \"consists of\").", sure: false, when: always },
    Idiom { words: &[PARTICIPATE, &["to"]], from: 1, to: 2, fix: "in",
        why: "The verb is \"participate in\": \"participate in a study\".", sure: true, when: always },
    Idiom { words: &[COPE, &["up"], &["with"]], from: 1, to: 2, fix: "",
        why: "The verb is \"cope with\", without \"up\".", sure: true, when: always },
    Idiom { words: &[&["related"], &["with"]], from: 1, to: 2, fix: "to",
        why: "The usual preposition is \"related to\": \"factors related to stress\".", sure: false, when: always },
    Idiom { words: &[&["married"], &["with"]], from: 1, to: 2, fix: "to",
        why: "One is \"married to\" a person (\"married with children\" is a different phrase).", sure: false, when: not_children },
    Idiom { words: &[&["similar"], &["with"]], from: 1, to: 2, fix: "to",
        why: "The usual preposition is \"similar to\": \"results similar to ours\".", sure: false, when: not_respect },
    Idiom { words: &[&["same"], &["with"]], from: 1, to: 2, fix: "as",
        why: "The comparison is \"the same as\": \"the same as last year\".", sure: false, when: not_respect },
    Idiom { words: &[&["different"], &["with"]], from: 1, to: 2, fix: "from",
        why: "The usual preposition is \"different from\" (\"different to\" in British English).", sure: false, when: not_respect },
    Idiom { words: &[&["according"], &["to"], &["me", "us"]], from: 0, to: 3, fix: "in my opinion|I think",
        why: "\"According to\" introduces someone else's view (according to Smith); for your own, write \"in my opinion\" or \"I think\" — or, in academic writing, give the reason.", sure: false, when: always },
    Idiom { words: &[&["in"], &["my", "our"], &["point"], &["of"], &["view"]], from: 0, to: 1, fix: "from",
        why: "The expression is \"from my point of view\" (or \"in my view\", \"in my opinion\").", sure: false, when: always },
    Idiom { words: &[&["as"], &["a"], &["conclusion"]], from: 0, to: 3, fix: "in conclusion",
        why: "To end a paper or section, English says \"in conclusion\" (or \"to conclude\").", sure: false, when: then_comma_3 },
    Idiom { words: &[LOOK, &["forward"], &["to"]], from: 3, to: 4, fix: "@ing",
        why: "In \"look forward to\", \"to\" is a preposition, so the verb after it takes -ing: \"look forward to hearing from you\".", sure: true, when: base_verb_at_3 },
];

fn then_comma_3(s: &S<'_>, i: usize) -> bool {
    s.tag(i + 3) == Tag::Punct(',')
}
fn base_verb_at_3(s: &S<'_>, i: usize) -> bool {
    let j = i + 3;
    s.word(j) && s.bits(j) & L::VERB != 0 && s.bits(j) & (L::NOMINAL | L::ADJ) == 0
}

fn idioms(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        for id in IDIOMS {
            let n = id.words.len();
            if !(0..n).all(|k| s.word(i + k) && id.words[k].contains(&s.w(i + k))) {
                continue;
            }
            if i + id.to > s.len() || !s.word(i + id.to - 1) || !(id.when)(s, i) {
                continue;
            }
            let (mut a, _) = s.span(i + id.from);
            let (_, b) = s.span(i + id.to - 1);
            let flagged = s.t.slice(a, b);
            let fixes: Vec<String> = id
                .fix
                .split('|')
                .map(|f| match f {
                    "" => String::new(),
                    "@ing" => s.lex.ing_of(&flagged.to_lowercase()).unwrap_or_default(),
                    "make*" => {
                        let made = match s.w(i) {
                            "does" => "makes",
                            "did" | "done" => "made",
                            "doing" => "making",
                            _ => "make",
                        };
                        match_case(&flagged, made)
                    }
                    f if f.contains('$') => f.replace('$', &flagged),
                    f => match_case(&flagged, f),
                })
                .collect();
            if id.fix == "@ing" && fixes[0].is_empty() {
                continue;
            }
            // Deleting a word: the finding covers the space before it, so the fix removes both.
            if id.fix.is_empty() && id.from > 0 {
                a = s.span(i + id.from - 1).1;
            }
            push(cx, id.sure, a, b, id.why, fixes);
        }
    }
}

fn push(cx: &mut Ctx<'_>, sure: bool, a: usize, b: usize, why: &str, fixes: Vec<String>) {
    if sure {
        cx.push("idiom", a, b, why, fixes);
    } else {
        cx.push(TIP, a, b, why, fixes);
    }
}

/// Verbs followed by an -ing form, never by "to" + verb.
const GERUND_VERBS: &[&str] = &[
    "avoid",
    "avoids",
    "avoided",
    "avoiding",
    "enjoy",
    "enjoys",
    "enjoyed",
    "enjoying",
    "finish",
    "finishes",
    "finished",
    "finishing",
    "mind",
    "minds",
    "minded",
    "postpone",
    "postpones",
    "postponed",
    "quit",
    "quits",
    "deny",
    "denies",
    "denied",
    "consider",
    "considers",
    "considered",
    "considering",
    "suggest",
    "suggests",
    "suggested",
    "suggesting",
    "recommend",
    "recommends",
    "recommended",
    "recommending",
    "involve",
    "involves",
    "involved",
    "involving",
    "keep",
    "keeps",
    "kept",
    "keeping",
    "delay",
    "delays",
    "delayed",
    "imagine",
    "imagines",
    "imagined",
    "practise",
    "practises",
    "practised",
];
/// Verbs that take an object and then "to" + verb ("allow them to use"): never the bare verb.
const TO_INF_OBJECT: &[&str] = &[
    "allow",
    "allows",
    "allowed",
    "allowing",
    "enable",
    "enables",
    "enabled",
    "enabling",
    "encourage",
    "encourages",
    "encouraged",
    "encouraging",
    "permit",
    "permits",
    "permitted",
    "force",
    "forces",
    "forced",
    "require",
    "requires",
    "required",
    "ask",
    "asks",
    "asked",
    "tell",
    "tells",
    "told",
    "want",
    "wants",
    "wanted",
    "expect",
    "expects",
    "expected",
    "invite",
    "invites",
    "invited",
    "remind",
    "reminds",
    "reminded",
    "persuade",
    "persuaded",
    "advise",
    "advised",
    "teach",
    "teaches",
    "taught",
    "cause",
    "causes",
    "caused",
];
const OBJ_PRON: &[&str] = &["me", "him", "her", "us", "them"];

/// A plain verb at `j` used as a verb here: a verb in the lexicon, not also a noun or adjective
/// unless an object follows ("to change the plan").
fn bare_verb(s: &S<'_>, j: usize) -> bool {
    let b = s.bits(j);
    if !plain_word(s, j) || b & L::VERB == 0 || s.is(j, &["be", "have"]) {
        return false;
    }
    if b & (L::NOMINAL | L::ADJ | L::PAST) == 0 {
        return true;
    }
    matches!(s.tag(j + 1), Tag::Det | Tag::Poss | Tag::Num | Tag::Pron) || s.is(j + 1, OBJ_PRON)
}

fn verb_patterns(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        // "was recommended to", and "have considered to determine" (a purpose, not the verb's
        // object).
        let passive = i > 0 && matches!(s.tag(s.skip_back(i)), Tag::Be | Tag::Have);
        // "avoid to use", "suggested to organize" → the -ing form
        let loose_verb = |j: usize| plain_word(s, j) && s.bits(j) & L::VERB != 0 && s.bits(j) & L::ADJ == 0;
        let after_to = if w.starts_with("keep") || w == "kept" {
            bare_verb(s, i + 2)
        } else {
            loose_verb(i + 2)
        };
        if GERUND_VERBS.contains(&w) && !passive && s.is(i + 1, &["to"]) && after_to {
            // "keep to the plan", "risk to health": "to" + noun; "consider to be" is fine.
            if s.is(i + 2, &["be"])
                || (w.starts_with("risk") && i > 0 && matches!(s.tag(i - 1), Tag::Det | Tag::Adj))
            {
                continue;
            }
            let base = s.w(i + 2);
            let Some(ing) = s.lex.ing_of(base) else { continue };
            let (a, _) = s.span(i + 1);
            let (_, b) = s.span(i + 2);
            let lemma = s.lex.verb_base(w).unwrap_or_else(|| w.to_string());
            cx.push(
                "verb_pattern",
                a,
                b,
                format!(
                    "\"{lemma}\" is followed by the -ing form of a verb, not by \"to\": \"{lemma} {ing}\"."
                ),
                vec![ing],
            );
            continue;
        }
        // "make them to go", "let students to choose" → no "to"
        if matches!(
            w,
            "make" | "makes" | "made" | "making" | "let" | "lets" | "letting"
        ) && !passive
            && (s.is(i + 1, OBJ_PRON) || s.is(i + 1, PERSON_PLURALS))
            && s.is(i + 2, &["to"])
            && bare_verb(s, i + 3)
        {
            let (a, _) = s.span(i + 2);
            let (_, b) = s.span(i + 3);
            let lemma = if w.starts_with('l') { "let" } else { "make" };
            cx.push(
                "verb_pattern",
                a,
                b,
                format!(
                    "After \"{lemma}\" + a person, the verb comes without \"to\": \"{lemma} them {}\". (In the passive it takes \"to\": \"they were made to wait\".)",
                    s.w(i + 3)
                ),
                vec![s.surface(i + 3)],
            );
            continue;
        }
        // "have students writes", "let them chooses": after have/make/let/help + a person, the
        // bare verb.
        if matches!(
            w,
            "have" | "has" | "had" | "make" | "makes" | "made" | "let" | "lets" | "help" | "helps" | "helped"
        ) && !passive
            && (s.is(i + 1, OBJ_PRON) || s.is(i + 1, PERSON_PLURALS))
            && s.word(i + 2)
            && s.bits(i + 2) & L::VERB_S != 0
            && s.bits(i + 2) & L::NOMINAL == 0
        {
            if let Some(base) = s.lex.verb_base(s.w(i + 2)) {
                let (a, b) = s.span(i + 2);
                let lemma = s.lex.verb_base(w).unwrap_or_else(|| w.to_string());
                cx.push(
                    "verb_pattern",
                    a,
                    b,
                    format!(
                        "After \"{lemma}\" + a person, the verb takes its base form, without -s: \"{lemma} them {base}\"."
                    ),
                    vec![match_case(&s.surface(i + 2), &base)],
                );
                continue;
            }
        }
        // "allow them use", "want them go" → "to" is needed
        if TO_INF_OBJECT.contains(&w)
            && s.is(i + 1, OBJ_PRON)
            && bare_verb(s, i + 2)
            && s.bits(i + 2) & L::ADJ == 0
        {
            let (a, b) = s.span(i + 2);
            let lemma = s.lex.verb_base(w).unwrap_or_else(|| w.to_string());
            cx.push(
                "verb_pattern",
                a,
                b,
                format!(
                    "After \"{lemma}\" + a person, the next verb takes \"to\": \"{lemma} them to {}\".",
                    s.w(i + 2)
                ),
                vec![format!("to {}", s.surface(i + 2))],
            );
        }
    }
}

/// Time words after "since" that are a point in time, not a reason ("since 2010", "since the
/// 1990s", "since then").
fn since_point(s: &S<'_>, i: usize) -> bool {
    let n = i + 1;
    if s.tag(n) == Tag::Num
        || s.is(
            n,
            &[
                "then",
                "childhood",
                "birth",
                "yesterday",
                "last",
                "early",
                "ancient",
                "independence",
            ],
        )
    {
        return true;
    }
    if s.is(n, &["at"]) && s.is(n + 1, &["least"]) {
        return true;
    }
    if s.is(n, &["the", "its", "their", "his", "her", "our"]) {
        // "since the 1990s", "since the beginning", "since the war" — but not "since the rule
        // changed" (a reason, with its own verb)
        let end = (n..s.len())
            .find(|&j| s.punct(j) || matches!(s.tag(j), Tag::Conj | Tag::Sub | Tag::Wh))
            .unwrap_or(s.len());
        return !(n + 1..end).any(|j| finite_at(s, j) || matches!(s.tag(j), Tag::Verb | Tag::Ing));
    }
    false
}

fn for_duration(s: &S<'_>, i: usize) -> bool {
    const TIME: &[&str] = &[
        "years",
        "decades",
        "centuries",
        "months",
        "weeks",
        "generations",
        "ages",
    ];
    let n = i + 1;
    (s.is(n, &["decades", "centuries", "generations", "ages"]) && s.punct(n + 1))
        || (s.is(n, &["the"]) && s.is(n + 1, &["past", "last"]) && (s.is(n + 2, TIME) || s.is(n + 3, TIME)))
        || (s.is(n, &["many", "several"]) && s.is(n + 1, TIME))
}

fn since_for(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 1..s.len() {
        let since = s.is(i, &["since"]) && since_point(s, i);
        let dur = s.is(i, &["for"]) && for_duration(s, i);
        if !since && !dur {
            continue;
        }
        // The finite verb of the clause before "since"/"for" (no comma, conjunction or
        // subordinator between).
        let mut v = None;
        let mut j = i;
        while j > 0 {
            j -= 1;
            if s.punct(j)
                || matches!(s.tag(j), Tag::Sub | Tag::Wh | Tag::Conj)
                || s.is(j, &["that", "which", "who"])
            {
                break;
            }
            if matches!(s.tag(j), Tag::Have | Tag::Modal | Tag::Past | Tag::Do) {
                break; // already a perfect, a modal or a past: fine
            }
            if matches!(s.tag(j), Tag::Be | Tag::VerbS)
                || (s.tag(j) == Tag::Verb && j > 0 && matches!(s.tag(j - 1), Tag::Subj | Tag::Plural))
            {
                v = Some(j);
            }
        }
        let Some(v) = v else { continue };
        let vw = s.w(v);
        if s.tag(v) == Tag::Be && !s.is(v, &["is", "are", "am"]) {
            continue;
        }
        if dur && s.tag(v) == Tag::Be && !s.is(i + 1, &["the"]) {
            continue; // "the term is for ten years"
        }
        let fix = match vw {
            "is" => "has been".to_string(),
            "are" | "am" => "have been".to_string(),
            _ => {
                let Some(base) = s.lex.verb_base(vw) else { continue };
                let Some(pp) = s.lex.participle_of(&base) else {
                    continue;
                };
                if s.tag(v) == Tag::VerbS {
                    format!("has {pp}")
                } else {
                    format!("have {pp}")
                }
            }
        };
        let (a, b) = s.span(v);
        cx.push(
            TIP,
            a,
            b,
            format!(
                "With \"{}\" and a time that reaches up to now, English uses the present perfect: \"{fix}\" (\"has lived here since 2010\", \"have studied for years\"), not the present tense.",
                s.w(i)
            ),
            vec![match_case(&s.surface(v), &fix)],
        );
    }
}

fn past_of(s: &S<'_>, base: &str) -> String {
    match crate::lexicon::IRREGULAR.iter().find(|(b, _, _)| *b == base) {
        Some((_, p, _)) => p.split('|').next().unwrap_or(p).to_string(),
        None => s.lex.participle_of(base).unwrap_or_default(),
    }
}

const EMBED: &[&str] = &[
    "know",
    "knows",
    "knew",
    "understand",
    "understands",
    "understood",
    "explain",
    "explains",
    "explained",
    "ask",
    "asks",
    "asked",
    "wonder",
    "wonders",
    "wondered",
    "determine",
    "determines",
    "determined",
    "show",
    "shows",
    "showed",
    "describe",
    "describes",
    "described",
    "examine",
    "examines",
    "examined",
    "consider",
    "considers",
    "decide",
    "decided",
    "discuss",
    "discusses",
    "discussed",
    "learn",
    "learned",
    "see",
    "tell",
    "tells",
    "told",
    "unclear",
    "clear",
    "sure",
    "unsure",
    "investigate",
    "investigates",
    "investigated",
    "explore",
    "explores",
    "explored",
    "of",
    "about",
    "on",
    "out",
    "check",
    "checks",
    "checked",
    "find",
    "found",
    "wondering",
    "asking",
    "explaining",
    "understanding",
    "showing",
    "describing",
    "regarding",
];

fn question_order(cx: &mut Ctx<'_>, s: &S<'_>) {
    let last = s.len().saturating_sub(1);
    let question = s.tag(last) == Tag::Punct('?');
    // Embedded question with question order: "explain how can we improve it."
    for i in 0..s.len() {
        if question || !s.is(i, EMBED) || !s.is(i + 1, &["how", "what", "why", "where", "when"]) {
            continue;
        }
        let aux = i + 2;
        let at = s.tag(aux);
        if !matches!(at, Tag::Modal | Tag::Be | Tag::Have | Tag::Do) || s.w(aux).contains('\'') {
            continue;
        }
        let subj = aux + 1;
        let subj_end = if (s.tag(subj) == Tag::Subj && !s.is(subj, &["you"]))
            || (s.is(subj, &["this", "that", "these", "those"])
                && (!matches!(s.tag(subj + 1), Tag::Noun | Tag::Plural | Tag::Adj)
                    || s.bits(subj + 1) & L::ING != 0))
        {
            subj + 1
        } else if matches!(s.tag(subj), Tag::Det | Tag::Poss) && !(at == Tag::Be && s.is(i + 1, &["what"])) {
            match super::noun_phrase(s, subj, false) {
                Some(np) => np.end,
                None => continue,
            }
        } else {
            continue;
        };
        let after = s.tag(subj_end);
        let (fix_tail, end_tok) = match at {
            Tag::Modal
                if matches!(after, Tag::Verb | Tag::Be | Tag::Have) || s.bits(subj_end) & L::VERB != 0 =>
            {
                (None, aux)
            }
            Tag::Have if matches!(after, Tag::Part | Tag::Past) => (None, aux),
            Tag::Be if !s.punct(subj_end) => (None, aux),
            Tag::Do if s.word(subj_end) && s.bits(subj_end) & L::VERB != 0 => {
                let base = s.w(subj_end);
                let form = match s.w(aux) {
                    "does" => s.lex.third_person(base),
                    "did" => past_of(s, base),
                    _ => base.to_string(),
                };
                if form.is_empty() {
                    continue;
                }
                (Some(form), subj_end)
            }
            _ => continue,
        };
        let (a, _) = s.span(aux);
        let (_, b) = s.span(if fix_tail.is_some() { end_tok } else { subj_end - 1 });
        let subject = s.t.slice(s.span(subj).0, s.span(subj_end - 1).1);
        let fix = match fix_tail {
            Some(v) => format!("{subject} {v}"),
            None => format!("{subject} {}", s.surface(aux)),
        };
        cx.push(
            TIP,
            a,
            b,
            format!(
                "Inside a sentence, a question after \"{}\" keeps statement order (subject before verb): \"…{} {fix}…\", not question order.",
                s.surface(i),
                s.w(i + 1)
            ),
            vec![fix],
        );
    }
    // A direct question in statement order: "What it means?" → "What does it mean?"
    let f = first_word(s);
    if question && s.is(f, &["what", "why", "how", "where", "when"]) {
        let subj = f + 1;
        if s.tag(subj) == Tag::Subj && !s.is(subj, &["you", "i"])
            || matches!(s.tag(subj), Tag::Det | Tag::Poss)
        {
            let subj_end = if s.tag(subj) == Tag::Subj {
                subj + 1
            } else {
                match super::noun_phrase(s, subj, false) {
                    Some(np) => np.end,
                    None => return,
                }
            };
            let v = subj_end;
            let (aux, base) = match s.tag(v) {
                Tag::VerbS => ("does", s.lex.verb_base(s.w(v))),
                Tag::Past => ("did", s.lex.verb_base(s.w(v))),
                Tag::Verb => ("do", Some(s.w(v).to_string())),
                _ => return,
            };
            let Some(base) = base else { return };
            let (a, _) = s.span(subj);
            let (_, b) = s.span(v);
            let subject = s.t.slice(s.span(subj).0, s.span(subj_end - 1).1);
            cx.push(
                TIP,
                a,
                b,
                format!(
                    "A direct question puts a helping verb before the subject: \"{} {aux} {subject} {base}?\"",
                    s.surface(f)
                ),
                vec![format!("{aux} {subject} {base}")],
            );
        }
    }
}

/// Words a student might write as mass nouns that the lexicon counts: kept for the article rule.
#[allow(dead_code)]
pub(super) fn countable_noun(s: &S<'_>, i: usize) -> bool {
    singular_countable(s, i) && !mass_like(s.w(i))
}

#[cfg(test)]
mod tests {
    use crate::rules::Ctx;
    use crate::text::Text;
    use csm::{DocumentStyle, WritingBlockKind};

    fn found(text: &str) -> Vec<(String, String, Vec<String>)> {
        let t = Text::new(text);
        let mut cx = Ctx {
            t: &t,
            kind: WritingBlockKind::Paragraph,
            level: None,
            style: DocumentStyle::Apa7,
            out: Vec::new(),
        };
        super::super::run(&mut cx);
        cx.out
            .iter()
            .map(|f| (f.rule.clone(), t.slice(f.start, f.end), f.suggestions.clone()))
            .collect()
    }

    fn has(text: &str, rule: &str, flagged: &str, fix: &str) {
        let f = found(text);
        assert!(
            f.iter()
                .any(|(r, w, s)| r == rule && w == flagged && s.first().map(String::as_str) == Some(fix)),
            "{text}: expected {rule} on {flagged:?} → {fix:?}, got {f:?}"
        );
    }

    fn none(text: &str, rule: &str) {
        let f = found(text);
        assert!(
            !f.iter().any(|(r, _, _)| r == rule),
            "{text}: unexpected {rule}: {f:?}"
        );
    }

    #[test]
    fn quantifiers_and_noun_number() {
        has(
            "Many study shows that feedback helps learners.",
            "noun_number",
            "study",
            "studies",
        );
        has(
            "This is one of the reason for the decline.",
            "noun_number",
            "reason",
            "reasons",
        );
        has(
            "Several participant withdrew from the trial.",
            "noun_number",
            "participant",
            "participants",
        );
        has(
            "Every students must submit a form.",
            "noun_number",
            "students",
            "student",
        );
        has(
            "The informations in these sources are useful.",
            "noun_number",
            "informations",
            "information",
        );
        has(
            "They collected many evidences of fraud.",
            "noun_number",
            "evidences",
            "evidence",
        );
        none("Many study participants withdrew.", "noun_number");
        none(
            "Both authenticator outputs are presented to the verifier.",
            "noun_number",
        );
        none("Round your answers to four decimal places.", "noun_number");
        none("This means that the results hold.", "noun_number");
        none(
            "One job takes 2.4 hours, while another takes 6.3 hours.",
            "noun_number",
        );
        none("She researches the history of the region.", "noun_number");
        none("Many study abroad.", "noun_number");
        none("These change the result.", "noun_number");
    }

    #[test]
    fn idioms_verb_patterns_and_tips() {
        has(
            "In other hand, some learners do not read the comments.",
            "idiom",
            "In other hand",
            "On the other hand",
        );
        has(
            "We will discuss about the results later.",
            "preposition",
            "about ",
            "",
        );
        has(
            "Despite of the cost, the school adopted it.",
            "idiom",
            "Despite of",
            "Despite",
        );
        has("The authors mentioned about the limits.", "idiom", " about", "");
        has(
            "Students avoid to use contractions.",
            "verb_pattern",
            "to use",
            "using",
        );
        has(
            "The teacher made them to rewrite the essay.",
            "verb_pattern",
            "to rewrite",
            "rewrite",
        );
        has(
            "The policy allows them use the library.",
            "verb_pattern",
            "use",
            "to use",
        );
        has("I look forward to hear from you.", "idiom", "hear", "hearing");
        has(
            "The factors related with stress were measured.",
            "learner_tip",
            "with",
            "to",
        );
        has("She is a teacher since 2010.", "learner_tip", "is", "has been");
        has(
            "We want to explain how can we improve the essays.",
            "learner_tip",
            "can we",
            "we can",
        );
        has("What it means?", "learner_tip", "it means", "does it mean");
        has(
            "Then you wonder why is this happening.",
            "learner_tip",
            "is this",
            "this is",
        );
        has(
            "It is hard to keep track of where are they in the process.",
            "learner_tip",
            "are they",
            "they are",
        );
        has(
            "Have students writes a short essay.",
            "verb_pattern",
            "writes",
            "write",
        );
        none("They were made to wait.", "verb_pattern");
        none("Users are recommended to change passwords.", "verb_pattern");
        none("We consider to be fair what most people accept.", "verb_pattern");
        none("Since the rule changed, the number has fallen.", "learner_tip");
        none("On the other hand, some learners read every comment.", "idiom");
    }
}
