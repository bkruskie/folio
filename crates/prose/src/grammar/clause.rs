//! A light, deterministic clause parser over the tagger (ADR-0050 §13).
//!
//! It does not build a tree. It answers the questions the sentence-shape rules need:
//!
//! - **Chunks** ([`chunks`]): noun phrases, verb groups (auxiliaries, modals, negation and
//!   contractions looked through; finite or not), prepositions, subordinators, relative words,
//!   conjunctions, adverbs and punctuation.
//! - **Opaque spans** ([`view`]): quotations, brackets, citations, footnotes and links are taken
//!   out of the sentence before it is parsed, so a comma inside them never joins anything.
//! - **Independent clauses** ([`ic_at`]): a subject (a pronoun, "there", a name, a noun phrase
//!   with its prepositional phrases, coordination and a ", which …," clause) and a finite verb
//!   group that a reading of the words confirms.
//! - **Joins** ([`joins`]): for every comma, and every place two words meet with no
//!   punctuation, whether it joins two independent clauses with nothing that could join them
//!   (a coordinating conjunction, a subordinator, a relative word, a reporting verb, a list, a
//!   parenthetical, a "that"-less relative clause…).
//!
//! Every decision errs towards silence: a misread sentence should give no finding rather than
//! a false one.

use super::frames;
use super::{comparative, first_word, possessive, REPORTING, REPORTING_ING, S};
use crate::lexicon::tag as L;
use crate::tagger::Tag;
use crate::text::Tk;

/// Words that open a clause that cannot stand alone.
pub(super) const SUBORDINATORS: &[&str] = &[
    "because",
    "although",
    "though",
    "if",
    "when",
    "whenever",
    "while",
    "whilst",
    "whereas",
    "unless",
    "once",
    "since",
    "until",
    "before",
    "after",
    "as",
    "whether",
    "where",
    "wherever",
    "whichever",
    "whatever",
    "whoever",
];

/// Adverbs that link a clause to the one before ("…; however, the…").
pub(super) const LINKING: &[&str] = &[
    "however",
    "therefore",
    "thus",
    "hence",
    "consequently",
    "moreover",
    "furthermore",
    "nevertheless",
    "nonetheless",
    "instead",
    "meanwhile",
    "accordingly",
    "otherwise",
];

/// Verbs whose object can be a clause without "that" ("believed the legislature was…", "told
/// the students it was…").
pub(super) const COMPLEMENT: &[&str] = &[
    "believe",
    "believed",
    "believes",
    "think",
    "thought",
    "thinks",
    "feel",
    "felt",
    "feels",
    "ensure",
    "ensured",
    "ensures",
    "assume",
    "assumed",
    "assumes",
    "suppose",
    "supposed",
    "say",
    "said",
    "says",
    "argue",
    "argued",
    "argues",
    "claim",
    "claimed",
    "claims",
    "find",
    "found",
    "finds",
    "show",
    "showed",
    "shows",
    "shown",
    "suggest",
    "suggested",
    "suggests",
    "realize",
    "realized",
    "realise",
    "realised",
    "hope",
    "hoped",
    "expect",
    "expected",
    "note",
    "noted",
    "notes",
    "insist",
    "insisted",
    "worried",
    "feared",
    "concluded",
    "know",
    "knew",
    "known",
    "knows",
    "mean",
    "means",
    "meant",
    "see",
    "saw",
    "seen",
    "sees",
    "told",
    "tell",
    "tells",
    "guess",
    "guessed",
    "wish",
    "wished",
    "decide",
    "decided",
    "recognize",
    "recognized",
    "recognise",
    "recognised",
    "agree",
    "agreed",
    "doubt",
    "doubted",
    "imagine",
    "imagined",
    "admit",
    "admitted",
    "predict",
    "predicted",
    "indicate",
    "indicated",
    "indicates",
    "demonstrate",
    "demonstrated",
    "demonstrates",
    "reveal",
    "revealed",
    "reveals",
    "conclude",
    "concludes",
    "warn",
    "warned",
    "remind",
    "reminded",
    "promise",
    "promised",
    "convince",
    "convinced",
    "assure",
    "assured",
    "learn",
    "learned",
    "learnt",
    "discover",
    "discovered",
    "notice",
    "noticed",
    "understand",
    "understood",
    "fear",
    "pretend",
    "pretended",
    "declare",
    "declared",
    "announce",
    "announced",
    "report",
    "reported",
    "reports",
    "estimate",
    "estimated",
    "recall",
    "recalled",
    "recalls",
    "remember",
    "remembered",
    "remembers",
];

/// Adjectives that take a clause without "that" after a person or "it" ("I was sure the plan
/// would work", "it was clear the vote had failed").
const COMPLEMENT_ADJ: &[&str] = &[
    "clear", "likely", "obvious", "evident", "true", "possible", "unlikely", "apparent",
];
/// Adjectives that take a clause without "that" after anyone ("make sure they are…").
const COMPLEMENT_ADJ_ANY: &[&str] = &[
    "sure",
    "certain",
    "aware",
    "confident",
    "afraid",
    "glad",
    "convinced",
    "worried",
    "surprised",
    "pleased",
    "happy",
    "sorry",
];

/// Nouns after which a clause without "that" is a relative or complement clause ("the way they
/// work", "the fact the study was…").
const RELATIVE_NOUNS: &[&str] = &[
    "time",
    "times",
    "way",
    "ways",
    "reason",
    "reasons",
    "day",
    "days",
    "year",
    "years",
    "moment",
    "point",
    "place",
    "places",
    "extent",
    "degree",
    "manner",
    "period",
    "minute",
    "minutes",
    "hours",
    "week",
    "weeks",
    "fact",
    "idea",
    "belief",
    "notion",
    "hope",
    "assumption",
    "sense",
    "chance",
    "month",
    "months",
    "night",
    "morning",
    "evening",
    "instant",
    "everything",
    "anything",
    "something",
    "nothing",
    "all",
    "one",
    "ones",
    "kind",
    "sort",
    "type",
    "amount",
    "much",
    "little",
    "lot",
    "event",
    "case",
    "instant",
    "occasion",
    "situation",
];

/// Nouns of time: a noun phrase ending in one is an adverbial ("the previous week"), not an
/// object.
const TIME_NOUNS: &[&str] = &[
    "day",
    "days",
    "year",
    "years",
    "week",
    "weeks",
    "month",
    "months",
    "time",
    "times",
    "morning",
    "night",
    "evening",
    "decade",
    "decades",
    "century",
    "centuries",
    "hour",
    "hours",
    "minute",
    "minutes",
    "season",
    "summer",
    "winter",
    "spring",
    "fall",
    "autumn",
    "semester",
    "afternoon",
    "weekend",
    "moment",
    "while",
];

/// Words that start a quantity ("tens of thousands of workers").
const QUANTITY: &[&str] = &[
    "tens",
    "hundreds",
    "thousands",
    "millions",
    "billions",
    "dozens",
    "scores",
    "all",
    "some",
    "many",
    "most",
    "none",
    "both",
    "several",
    "few",
    "one",
    "each",
    "either",
    "neither",
    "much",
    "any",
    "half",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "majority",
    "minority",
];

const NP_PREPS: &[&str] = &[
    "of",
    "in",
    "for",
    "on",
    "from",
    "with",
    "about",
    "at",
    "among",
    "between",
    "across",
    "within",
    "without",
    "by",
    "during",
    "under",
    "over",
    "against",
    "toward",
    "towards",
    "into",
    "throughout",
    "near",
    "beyond",
    "behind",
    "after",
    "before",
    "like",
    "per",
    "via",
    "around",
    "along",
];

// ---------------------------------------------------------------------------------------------
// The sentence without its opaque spans

/// The sentence with quotations, brackets, citations, footnotes and links taken out. Indices
/// into the result are not indices into `s`; use the result's own `span`/`surface`.
pub(super) fn view<'a>(s: &S<'a>) -> S<'a> {
    let n = s.len();
    let mut keep = vec![true; n];
    let mut depth = 0usize;
    let mut quote = false;
    for (i, slot) in keep.iter_mut().enumerate() {
        let kind = s.t.toks[s.k[i]].kind;
        if matches!(kind, Tk::Cite | Tk::Note | Tk::Link) {
            *slot = false;
            continue;
        }
        match s.tag(i) {
            Tag::Punct('(' | '[') => {
                depth += 1;
                *slot = false;
            }
            Tag::Punct(')' | ']') => {
                depth = depth.saturating_sub(1);
                *slot = false;
            }
            Tag::Punct('\u{201C}') => {
                quote = true;
                *slot = false;
            }
            Tag::Punct('\u{201D}') => {
                quote = false;
                *slot = false;
            }
            Tag::Punct('"') => {
                quote = !quote;
                *slot = false;
            }
            _ => {
                if depth > 0 || quote {
                    *slot = false;
                }
            }
        }
    }
    // A quotation used as a noun ("The “Port Huron Statement” reflects…") keeps its last word
    // as a stand-in, so the sentence around it still parses.
    let mut i = 0;
    while i < n {
        if matches!(s.tag(i), Tag::Punct('\u{201C}' | '"')) && !keep[i] {
            if let Some(close) = (i + 1..n).find(|&j| matches!(s.tag(j), Tag::Punct('\u{201D}' | '"'))) {
                if close > i + 1
                    && s.word(close - 1)
                    && (close - i) <= 6
                    && i > 0
                    && matches!(s.tag(i - 1), Tag::Det | Tag::Poss | Tag::Adj)
                {
                    keep[close - 1] = true;
                }
                i = close;
            }
        }
        i += 1;
    }
    let k: Vec<usize> = (0..n).filter(|&i| keep[i]).map(|i| s.k[i]).collect();
    let lw = (0..n).filter(|&i| keep[i]).map(|i| s.lw[i].clone()).collect();
    S {
        t: s.t,
        tags: s.tags,
        k,
        lw,
        lex: s.lex,
    }
}

/// Only spaces lie between solid tokens `a` and `b` of the sentence in the real text.
pub(super) fn adjacent(s: &S<'_>, a: usize, b: usize) -> bool {
    let (x, y) = (s.k[a], s.k[b]);
    y > x && s.t.toks[x + 1..y].iter().all(|k| k.kind == Tk::Space)
}

// ---------------------------------------------------------------------------------------------
// Chunks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Np,
    Adjp,
    Vg,
    Prep,
    Sub,
    Rel,
    Conj,
    Adv,
    Comma,
    /// ";", ":", a dash: a clause boundary that needs no conjunction.
    Stop,
    Other,
}

/// Whether a verb group can be the verb of a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fin {
    No,
    /// A past form that is also a participle, or a base form: finite only in some contexts.
    Maybe,
    Yes,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Chunk {
    pub kind: Kind,
    pub a: usize,
    pub b: usize,
    /// The head word (the noun of a noun phrase, the main verb of a verb group); read by the
    /// tests and the debug dump.
    #[cfg_attr(not(test), allow(dead_code))]
    pub head: usize,
    pub fin: Fin,
}

/// A verb group starting at `i` (adverbs and "not" inside it are looked through).
#[derive(Clone, Copy, Debug)]
pub(super) struct Vg {
    pub a: usize,
    pub main: usize,
    pub end: usize,
    pub fin: Fin,
}

/// "today", "now", "tomorrow": not an object.
fn time_word(s: &S<'_>, i: usize) -> bool {
    s.is(
        i,
        &[
            "today",
            "tomorrow",
            "yesterday",
            "now",
            "here",
            "there",
            "tonight",
            "again",
            "ago",
        ],
    )
}

/// A verb that is finite whatever its context: an auxiliary or modal, or an -s form that is
/// not also a plural noun.
pub(super) fn plain_finite(s: &S<'_>, i: usize) -> bool {
    (finite_aux(s, i) && !s.is(i, &["'s", "\u{2019}s"]))
        || (s.tag(i) == Tag::VerbS && s.bits(i) & L::PLURAL == 0)
}

fn finite_aux(s: &S<'_>, i: usize) -> bool {
    match s.tag(i) {
        Tag::Modal | Tag::Do => true,
        Tag::Be => !s.is(i, &["be", "been", "being"]),
        Tag::Have => !s.is(i, &["having"]),
        _ => false,
    }
}

/// Irregular past forms that are never participles ("went", "wrote", "began").
fn past_only(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    crate::lexicon::irregular(w).is_some_and(|(_, p, pp)| *p == w && !pp.split('|').any(|x| x == w))
}

/// A base form that is also its own past ("cut", "put", "set", "read").
fn past_like_base(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    crate::lexicon::irregular(w).is_some_and(|(b, p, _)| *b == w && *p == w)
}

/// A pronoun with a contracted auxiliary: "we're", "it's", "they've", "I'll", "there's".
pub(super) fn contraction(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i).replace('\u{2019}', "'");
    let Some((a, b)) = w.split_once('\'') else {
        return false;
    };
    matches!(
        a,
        "i" | "you" | "he" | "she" | "it" | "we" | "they" | "there" | "that" | "who" | "here" | "what"
    ) && matches!(b, "m" | "re" | "s" | "ve" | "ll" | "d")
}

pub(super) fn verb_group(s: &S<'_>, i: usize) -> Option<Vg> {
    let a = i;
    if !s.word(a) {
        return None;
    }
    let lexical = |j: usize| {
        matches!(
            s.tag(j),
            Tag::Verb | Tag::VerbS | Tag::Past | Tag::Part | Tag::Ing
        )
    };
    let fin = match s.tag(a) {
        Tag::Modal | Tag::Be | Tag::Have | Tag::Do => {
            if finite_aux(s, a) {
                Fin::Yes
            } else {
                Fin::No
            }
        }
        Tag::VerbS => {
            if s.bits(a) & L::PLURAL != 0 {
                Fin::Maybe
            } else {
                Fin::Yes
            }
        }
        Tag::Past => {
            if past_only(s, a)
                || s.bits(a) & L::PART == 0 && s.bits(a) & L::PAST != 0 && !s.w(a).ends_with("ed")
            {
                Fin::Yes
            } else {
                Fin::Maybe
            }
        }
        Tag::Verb => Fin::Maybe,
        Tag::Part | Tag::Ing => Fin::No,
        _ => return None,
    };
    let mut main = a;
    if matches!(s.tag(a), Tag::Modal | Tag::Be | Tag::Have | Tag::Do) {
        loop {
            let n = s.skip_adv(main + 1);
            if s.word(n) && (matches!(s.tag(n), Tag::Be | Tag::Have) || lexical(n)) {
                main = n;
                if lexical(n) {
                    break;
                }
            } else {
                break;
            }
        }
    }
    Some(Vg {
        a,
        main,
        end: main + 1,
        fin,
    })
}

/// A loose noun phrase at `i` (determiner, modifiers, head): its end and head.
fn np_core(s: &S<'_>, i: usize) -> Option<(usize, usize)> {
    if !s.word(i) {
        return if s.tag(i) == Tag::Num {
            Some(num_np(s, i))
        } else {
            None
        };
    }
    let mut j = i;
    if matches!(s.tag(j), Tag::Subj | Tag::Pron) && !s.is(j, &["her"]) {
        return Some((j + 1, j));
    }
    if s.is(j, &["all", "both", "half"]) && matches!(s.tag(j + 1), Tag::Det | Tag::Poss) {
        j += 1;
    }
    // "so many immigrants", "too few recruits"
    if s.is(j, &["so", "too"]) && s.is(j + 1, &["many", "much", "few"]) {
        j += 1;
    }
    let mut det = false;
    if s.is(j, &["a"]) && s.is(j + 1, &["few"]) {
        j += 2;
        det = true;
    } else if matches!(s.tag(j), Tag::Det | Tag::Poss | Tag::Num) || s.is(j, &["her"]) {
        j += 1;
        det = true;
    }
    if possessive(s, j) && s.word(j + 1) {
        j += 1;
        det = true;
    }
    while j + 1 < s.len()
        && s.word(j + 1)
        && (matches!(s.tag(j), Tag::Adj | Tag::Num)
            // "the null and alternative hypotheses"
            || (s.tag(j) == Tag::Adj && s.is(j + 1, &["and", "or"]) && s.tag(j + 2) == Tag::Adj)
            || (s.tag(j) == Tag::Adv && matches!(s.tag(j + 1), Tag::Adj | Tag::Past | Tag::Part))
            || ((s.tag(j) == Tag::Noun
                || s.tag(j) == Tag::Proper
                || (det && matches!(s.tag(j), Tag::Past | Tag::Part | Tag::Ing)))
                && matches!(s.tag(j + 1), Tag::Noun | Tag::Plural | Tag::Proper | Tag::Adj))
            || (possessive(s, j) && j > i)
            // "the civil rights movement had…": a plural modifying a noun, before a verb.
            || (det
                && s.tag(j) == Tag::Plural
                && s.tag(j + 1) == Tag::Noun
                && matches!(
                    s.tag(j + 2),
                    Tag::Be | Tag::Have | Tag::Modal | Tag::Do | Tag::VerbS | Tag::Past
                )))
    {
        if s.tag(j) == Tag::Adj && s.is(j + 1, &["and", "or"]) && s.tag(j + 2) == Tag::Adj {
            j += 2;
            continue;
        }
        // An adjective is a modifier only before a noun-like word.
        if matches!(s.tag(j), Tag::Adj | Tag::Num | Tag::Adv)
            && !matches!(
                s.tag(j + 1),
                Tag::Noun
                    | Tag::Plural
                    | Tag::Proper
                    | Tag::Adj
                    | Tag::Num
                    | Tag::Past
                    | Tag::Part
                    | Tag::Ing
            )
        {
            break;
        }
        j += 1;
    }
    if s.word(j) && matches!(s.tag(j), Tag::Noun | Tag::Plural | Tag::Proper) {
        let mut e = j + 1;
        while s.word(e) && s.tag(e) == Tag::Proper {
            e += 1;
        }
        return Some((e, e - 1));
    }
    // "the others", "the poor", "this", "many": a determiner or adjective standing alone.
    if det
        && j > i
        && s.word(j - 1)
        && (matches!(s.tag(j), Tag::Punct(_) | Tag::Be | Tag::Modal | Tag::Have)
            || (j == i + 1
                && s.is(
                    i,
                    &[
                        "many", "some", "most", "both", "several", "few", "all", "others", "each", "these",
                        "those",
                    ],
                )
                && matches!(s.tag(j), Tag::Past | Tag::VerbS | Tag::Verb | Tag::Adv)))
        && !(j == i + 1
            && s.is(
                i,
                &[
                    "a", "an", "the", "no", "every", "my", "your", "our", "their", "his", "its",
                ],
            ))
    {
        return Some((j, j - 1));
    }
    None
}

fn num_np(s: &S<'_>, i: usize) -> (usize, usize) {
    let mut j = i + 1;
    while s.word(j)
        && matches!(s.tag(j), Tag::Adj | Tag::Noun)
        && matches!(s.tag(j + 1), Tag::Noun | Tag::Plural)
    {
        j += 1;
    }
    if s.word(j) && matches!(s.tag(j), Tag::Noun | Tag::Plural) {
        (j + 1, j)
    } else {
        (i + 1, i)
    }
}

/// Split the sentence into chunks.
pub(super) fn chunks(s: &S<'_>) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut i = 0;
    let one = |kind: Kind, i: usize| Chunk {
        kind,
        a: i,
        b: i + 1,
        head: i,
        fin: Fin::No,
    };
    while i < s.len() {
        let t = s.tag(i);
        let c = match t {
            Tag::Punct(',') => one(Kind::Comma, i),
            Tag::Punct(';' | ':' | '\u{2014}' | '\u{2013}') => one(Kind::Stop, i),
            Tag::Punct(_) | Tag::Other => one(Kind::Other, i),
            Tag::Conj => one(Kind::Conj, i),
            Tag::Sub if s.is(i, &["that"]) => {
                let prev_nominal =
                    i > 0 && matches!(s.tag(i - 1), Tag::Noun | Tag::Plural | Tag::Proper | Tag::Pron);
                one(if prev_nominal { Kind::Rel } else { Kind::Sub }, i)
            }
            Tag::Sub => one(Kind::Sub, i),
            Tag::Wh => one(
                if s.is(i, &["who", "whom", "which", "whose"]) {
                    Kind::Rel
                } else {
                    Kind::Sub
                },
                i,
            ),
            Tag::Prep => one(Kind::Prep, i),
            Tag::To => {
                if s.tag(i + 1) == Tag::Verb || s.tag(i + 1) == Tag::Be || s.tag(i + 1) == Tag::Have {
                    let vg = verb_group(s, i + 1).unwrap_or(Vg {
                        a: i + 1,
                        main: i + 1,
                        end: i + 2,
                        fin: Fin::No,
                    });
                    Chunk {
                        kind: Kind::Vg,
                        a: i,
                        b: vg.end,
                        head: vg.main,
                        fin: Fin::No,
                    }
                } else {
                    one(Kind::Prep, i)
                }
            }
            Tag::Adv | Tag::Neg => one(Kind::Adv, i),
            Tag::Modal
            | Tag::Be
            | Tag::Have
            | Tag::Do
            | Tag::Verb
            | Tag::VerbS
            | Tag::Past
            | Tag::Part
            | Tag::Ing => match verb_group(s, i) {
                Some(vg) => Chunk {
                    kind: Kind::Vg,
                    a: vg.a,
                    b: vg.end,
                    head: vg.main,
                    fin: vg.fin,
                },
                None => one(Kind::Other, i),
            },
            Tag::There => one(Kind::Np, i),
            _ => match np_core(s, i) {
                Some((e, h)) => Chunk {
                    kind: Kind::Np,
                    a: i,
                    b: e,
                    head: h,
                    fin: Fin::No,
                },
                None if t == Tag::Adj => one(Kind::Adjp, i),
                None => one(Kind::Other, i),
            },
        };
        i = c.b.max(i + 1);
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Subjects and independent clauses

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubjKind {
    /// I, he, she, it, we, they, you
    Personal,
    There,
    /// this, these, those, that before a verb
    Demonstrative,
    Name,
    /// A noun phrase with a determiner or a possessive.
    Det,
    /// A noun phrase without a determiner ("union members").
    Bare,
    /// "tens of thousands of workers", "many of the rest"
    Quantity,
    /// No subject: an instruction ("…, round your answers").
    Imperative,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Subj {
    pub a: usize,
    pub end: usize,
    pub head: usize,
    pub kind: SubjKind,
    /// It has a prepositional phrase, a coordinated noun phrase or a ", which …," clause.
    pub long: bool,
}

fn capital(s: &S<'_>, i: usize) -> bool {
    s.word(i) && s.surface(i).chars().next().is_some_and(char::is_uppercase)
}

/// A subject starting at `i`.
pub(super) fn subject(s: &S<'_>, i: usize) -> Option<Subj> {
    if !s.word(i) && s.tag(i) != Tag::Num {
        return None;
    }
    let mk = |end: usize, head: usize, kind: SubjKind| Subj {
        a: i,
        end,
        head,
        kind,
        long: false,
    };
    let mut sj = if s.tag(i) == Tag::Subj {
        mk(i + 1, i, SubjKind::Personal)
    } else if s.tag(i) == Tag::There {
        if !matches!(s.tag(s.skip_adv(i + 1)), Tag::Be | Tag::Modal)
            && !s.is(
                s.skip_adv(i + 1),
                &[
                    "seem", "seems", "seemed", "appear", "appears", "appeared", "remain", "remains",
                    "remained", "exist", "exists", "existed",
                ],
            )
        {
            return None;
        }
        return Some(mk(i + 1, i, SubjKind::There));
    } else if s.is(i, &["this", "these", "those"])
        && matches!(
            s.tag(s.skip_adv(i + 1)),
            Tag::Be | Tag::Have | Tag::Modal | Tag::Do | Tag::VerbS | Tag::Past
        )
    {
        return Some(mk(i + 1, i, SubjKind::Demonstrative));
    } else if s.is(
        i,
        &[
            "about",
            "almost",
            "nearly",
            "roughly",
            "approximately",
            "around",
            "over",
            "some",
            "only",
            "perhaps",
        ],
    ) && s.tag(i + 1) == Tag::Num
    {
        let (e, h) = np_core(s, i + 1)?;
        Subj {
            long: true,
            ..mk(e, h, SubjKind::Quantity)
        }
    } else if s.is(i, QUANTITY) && s.is(i + 1, &["of"]) {
        let (e, h) = np_core(s, i + 2)?;
        Subj {
            long: true,
            ..mk(e, h, SubjKind::Quantity)
        }
    } else if s.tag(i) == Tag::Proper
        || (s.is(i, &["the"]) && s.tag(i + 1) == Tag::Proper && capital(s, i + 1))
    {
        let mut e = i + 1;
        while s.word(e) && (s.tag(e) == Tag::Proper || capital(s, e) && s.tag(e).nominal()) {
            e += 1;
        }
        // "CIO unions", "Union troops": a name used as a modifier.
        if s.word(e) && matches!(s.tag(e), Tag::Noun | Tag::Plural) && !capital(s, e) {
            while s.word(e + 1) && matches!(s.tag(e + 1), Tag::Noun | Tag::Plural) && !capital(s, e + 1) {
                e += 1;
            }
            mk(e + 1, e, SubjKind::Det)
        } else
        // "Frick's favor", "the North's economy"
        if possessive(s, e - 1) {
            let (e2, h) = np_core(s, e).unwrap_or((e, e - 1));
            mk(e2, h, SubjKind::Name)
        } else {
            mk(e, e - 1, SubjKind::Name)
        }
    } else {
        let (e, h) = np_core(s, i)?;
        let det =
            matches!(s.tag(i), Tag::Det | Tag::Poss | Tag::Num) || possessive(s, i) || s.is(i, &["her"]);
        if !det && matches!(s.tag(h), Tag::Pron) {
            mk(e, h, SubjKind::Personal)
        } else {
            mk(e, h, if det { SubjKind::Det } else { SubjKind::Bare })
        }
    };
    // Postmodifiers: prepositional phrases, coordination, a ", which …," clause.
    for _ in 0..4 {
        let e = sj.end;
        // ("Signals to that effect were…": "to" before a noun phrase is a preposition.)
        let to_np = s.tag(e) == Tag::To
            && matches!(s.tag(sj.head), Tag::Noun | Tag::Plural | Tag::Proper)
            && !s.is(
                sj.head,
                &[
                    "due",
                    "according",
                    "thanks",
                    "prior",
                    "next",
                    "close",
                    "owing",
                    "contrary",
                ],
            )
            && matches!(
                s.tag(e + 1),
                Tag::Det | Tag::Poss | Tag::Num | Tag::Proper | Tag::Noun | Tag::Plural | Tag::Adj
            );
        if (s.is(e, NP_PREPS) && s.tag(e) == Tag::Prep) || to_np {
            let mut m = e + 1;
            if s.tag(m) == Tag::Ing && s.word(m + 1) && !s.punct(m + 1) {
                m += 1;
            }
            if s.tag(m) == Tag::Subj {
                break; // "after we came": a clause, not a phrase
            }
            if let Some((e2, _)) = np_core(s, m) {
                sj.end = e2;
                sj.long = true;
                continue;
            }
            break;
        }
        if s.is(e, &["and", "or"]) && !matches!(sj.kind, SubjKind::There | SubjKind::Demonstrative) {
            let n = s.skip_adv(e + 1);
            // not "…and was…": a second verb, not a second subject
            if let Some((e2, _)) = np_core(s, n) {
                if !finite_aux(s, n) {
                    sj.end = e2;
                    sj.long = true;
                    continue;
                }
            }
            break;
        }
        // "careers in business, engineering, medicine, and law were…": a list inside the subject,
        // closed by "and"/"or".
        if s.tag(e) == Tag::Punct(',')
            && np_core(s, e + 1).is_some()
            && !matches!(sj.kind, SubjKind::Personal | SubjKind::There)
        {
            let mut k = e;
            let mut closed = None;
            for _ in 0..8 {
                if s.tag(k) != Tag::Punct(',') {
                    break;
                }
                let m = if s.is(k + 1, &["and", "or"]) { k + 2 } else { k + 1 };
                let Some((e2, _)) = np_core(s, m) else { break };
                if m == k + 2 {
                    closed = Some(e2);
                    break;
                }
                k = e2;
            }
            if let Some(e2) = closed {
                sj.end = e2;
                sj.long = true;
                continue;
            }
        }
        if s.tag(e) == Tag::Punct(',') && s.is(e + 1, &["which", "who", "whose", "whom"]) {
            if let Some(c) = (e + 2..(e + 30).min(s.len())).find(|&j| s.tag(j) == Tag::Punct(',')) {
                if (e + 2..c).any(|j| {
                    matches!(
                        s.tag(j),
                        Tag::VerbS | Tag::Past | Tag::Be | Tag::Have | Tag::Modal | Tag::Verb
                    )
                }) {
                    sj.end = c + 1;
                    sj.long = true;
                    continue;
                }
            }
            break;
        }
        break;
    }
    Some(sj)
}

/// An independent clause found at `p`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ic {
    /// Where the clause's words start (after a linking adverb, if any).
    pub a: usize,
    pub subj: Subj,
    pub vg: Vg,
    /// It opens with a linking adverb ("however").
    pub linked: bool,
}

/// What follows the main verb: an object, a complement, a clause.
pub(super) fn complement(s: &S<'_>, vg: &Vg) -> bool {
    let m = vg.main;
    let n = s.skip_adv(m + 1);
    match s.tag(n) {
        Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Subj | Tag::Proper | Tag::Noun | Tag::Plural => {
            true
        }
        Tag::Adj => true,
        Tag::Sub | Tag::Wh => true,
        Tag::Ing | Tag::Part | Tag::Past => matches!(s.tag(m), Tag::Be | Tag::Have),
        Tag::To => match verb_group(s, n + 1) {
            Some(inner)
                if s.tag(n + 1) == Tag::Verb || s.tag(n + 1) == Tag::Be || s.tag(n + 1) == Tag::Have =>
            {
                complement(s, &inner)
                    || !s.punct(inner.end) && s.tag(inner.end) == Tag::Prep && !s.punct(inner.end + 1)
            }
            _ => false,
        },
        Tag::Prep => !s.punct(n + 1) && s.tag(n) == Tag::Prep && np_core(s, n + 1).is_some(),
        _ => false,
    }
}

/// A finite verb confirmed by its context.
fn confirmed(s: &S<'_>, sj: &Subj, vg: &Vg) -> bool {
    match vg.fin {
        Fin::Yes => {
            // "'s" after a name is a possessive more often than "is".
            !(s.w(vg.a) == "'s" || s.w(vg.a) == "\u{2019}s")
        }
        Fin::No => false,
        Fin::Maybe => {
            let m = vg.a;
            let n = s.skip_adv(m + 1);
            let object = matches!(
                s.tag(n),
                Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Proper
            ) || (matches!(s.tag(n), Tag::Noun | Tag::Plural | Tag::Adj) && !time_word(s, n))
                || (s.tag(n) == Tag::To && matches!(s.tag(n + 1), Tag::Verb | Tag::Be | Tag::Have));
            let personal = matches!(sj.kind, SubjKind::Personal | SubjKind::There);
            match s.tag(m) {
                Tag::Past => {
                    if s.is(n, &["by"]) {
                        return false;
                    }
                    personal
                        || object
                        || (sj.kind == SubjKind::Name && !s.punct(n))
                        // a verb used without an object has no passive participle: "the farmers
                        // suffered" is a clause, not "farmers who were suffered" (WordNet frames)
                        || (intransitive_at(s, m)
                            && (s.punct(n) || matches!(s.tag(n), Tag::Prep | Tag::Adv))
                            && !later_finite(s, n, s.len()))
                        // "tens of thousands of southerners moved into Georgia": a long
                        // subject, a phrase after the verb and no other verb after it
                        || (sj.long && s.tag(n) == Tag::Prep && !later_finite(s, n, s.len()))
                }
                Tag::Verb => {
                    let b = s.bits(m);
                    let plural_subject = (sj.kind == SubjKind::Personal
                        && !s.is(sj.head, &["he", "she", "it", "this", "that", "one"]))
                        || (matches!(s.tag(sj.head), Tag::Plural) && !sj.long);
                    // "he cut", "she put": a base form that is also its past
                    ((personal || s.tag(sj.head) != Tag::Plural) && past_like_base(s, m) && !s.punct(n))
                        || (plural_subject
                            && b & L::VERB != 0
                            && (b & (L::NOMINAL | L::ADJ) == 0
                                || personal
                                || object
                                || s.tag(m + 1) == Tag::Adv)
                            && !s.punct(n))
                }
                Tag::VerbS => {
                    // also a plural noun: only before an object, after a singular subject
                    object && !matches!(s.tag(sj.head), Tag::Plural)
                }
                _ => false,
            }
        }
    }
}

/// An independent clause (subject and confirmed finite verb) starting at `p`, after an
/// optional linking adverb (and its comma).
pub(super) fn ic_at(s: &S<'_>, p: usize) -> Option<Ic> {
    ic_at_with(s, p, false)
}

/// Like [`ic_at`], for the first clause of a segment: there a past form followed by a phrase
/// ("a federal court deadlocked at 4–4", "the battle raged back and forth") is the verb when
/// no other verb follows before the next comma (a subject cannot stand alone there).
fn ic_main(s: &S<'_>, p: usize) -> Option<Ic> {
    ic_at_with(s, p, true)
}

fn ic_at_with(s: &S<'_>, p: usize, lenient: bool) -> Option<Ic> {
    let mut q = p;
    let mut linked = false;
    if s.is(q, LINKING) {
        linked = true;
        q += 1;
        if s.tag(q) == Tag::Punct(',') {
            q += 1;
        }
    }
    // "…, there they found…", "…, then we…"
    if s.is(
        q,
        &[
            "there",
            "then",
            "now",
            "here",
            "today",
            "later",
            "soon",
            "eventually",
            "finally",
            "still",
            "thus",
            "so",
        ],
    ) && (s.tag(q + 1) == Tag::Subj
        // "…, now the project continues…"
        || (s.is(q, &["now", "then", "today", "later", "eventually", "finally", "soon"])
            && !s.is(q + 1, &["that"])
            && matches!(s.tag(q + 1), Tag::Det | Tag::Poss)))
    {
        q += 1;
    }
    if contraction(s, q) {
        let n = s.skip_adv(q + 1);
        let main = if s.word(n) && matches!(s.tag(n), Tag::Part | Tag::Past | Tag::Ing | Tag::Verb) {
            n
        } else {
            q
        };
        let sj = Subj {
            a: q,
            end: q + 1,
            head: q,
            kind: SubjKind::Personal,
            long: false,
        };
        let vg = Vg {
            a: q,
            main,
            end: main + 1,
            fin: Fin::Yes,
        };
        return Some(Ic {
            a: q,
            subj: sj,
            vg,
            linked,
        });
    }
    // "the higher a man's number, the less likely…": a comparative correlative (not "the
    // owner", "the number": nouns).
    if s.is(q, &["the"])
        && comparative(s, q + 1)
        && !matches!(s.tag(q + 1), Tag::Noun | Tag::Plural | Tag::Proper)
    {
        return None;
    }
    let sj = subject(s, q)?;
    let mut v = s.skip_adv(sj.end);
    // "Dolores, meanwhile, excelled…", "the campaigns of 1776, thus, were…": a linking adverb set
    // off by commas between the subject and its verb.
    let mut aside = false;
    if s.tag(v) == Tag::Punct(',')
        && s.is(v + 1, LINKING)
        && s.tag(v + 2) == Tag::Punct(',')
        && !matches!(sj.kind, SubjKind::Imperative)
    {
        v = s.skip_adv(v + 3);
        aside = true;
    }
    // "Federalists so accelerated approval that…"
    if s.is(v, &["so", "thus", "then"])
        && matches!(
            s.tag(v + 1),
            Tag::Past | Tag::VerbS | Tag::Verb | Tag::Modal | Tag::Be | Tag::Have
        )
    {
        v += 1;
    }
    let mut vg = verb_group(s, v)?;
    // (After such an aside, a past form is the verb: "Dolores, meanwhile, excelled in school".)
    let aside_past = aside && s.bits(vg.a) & L::PAST != 0 && matches!(s.tag(vg.a), Tag::Past | Tag::Part);
    if aside_past {
        vg.fin = Fin::Yes;
    }
    // ("The protesters marched to the city hall the leaders were arrested": a determiner right
    // after a noun opens a new subject whose own verb follows; the first past form is a verb.)
    let new_subject_later = vg.fin == Fin::Maybe
        && s.tag(vg.a) == Tag::Past
        && (vg.end + 1..(vg.end + 12).min(s.len())).any(|x| {
            matches!(s.tag(x), Tag::Det | Tag::Poss)
                && matches!(s.tag(x - 1), Tag::Noun | Tag::Plural | Tag::Proper)
                && !(vg.end..x).any(|y| s.punct(y) || matches!(s.tag(y), Tag::Conj | Tag::Sub | Tag::Wh))
                && np_core(s, x).is_some_and(|(e, _)| {
                    finite_aux(s, e) || (s.tag(e) == Tag::VerbS && s.bits(e) & L::PLURAL == 0)
                })
        });
    let lenient_ok = aside_past
        || (lenient && new_subject_later)
        || lenient
            && vg.fin == Fin::Maybe
            && (s.tag(vg.a) == Tag::Past
                || (s.bits(vg.a) & L::PAST != 0 && s.tag(vg.a) == Tag::Verb && !s.w(vg.a).ends_with('s')))
            && !s.is(s.skip_adv(vg.end), &["by"])
            && (!later_finite(s, vg.end, s.len()) || s.tag(s.skip_adv(vg.end)) == Tag::Subj);
    if !lenient_ok && !confirmed(s, &sj, &vg) {
        // "surveys mailed to households … may be biased": a participle phrase inside the
        // subject, then the verb.
        if vg.fin != Fin::Yes
            && matches!(s.tag(vg.a), Tag::Past | Tag::Part | Tag::Ing)
            && !matches!(sj.kind, SubjKind::Personal | SubjKind::There)
        {
            let later = |k: usize| {
                plain_finite(s, k)
                    || (s.tag(k) == Tag::Past
                        && matches!(s.tag(k - 1), Tag::Adv | Tag::Noun | Tag::Plural | Tag::Proper))
            };
            let k = (vg.end..(vg.end + 10).min(s.len()))
                .find(|&k| s.punct(k) || matches!(s.tag(k), Tag::Conj | Tag::Sub | Tag::Wh) || later(k))?;
            if !later(k) {
                return None;
            }
            vg = verb_group(s, k)?;
        } else {
            return None;
        }
    }
    // The verb's number must not contradict the subject's ("…possibly unequal population
    // standard deviations is…" is not a clause start).
    if matches!(sj.kind, SubjKind::Det | SubjKind::Bare) && !sj.long {
        let plural_head = s.tag(sj.head) == Tag::Plural;
        let sg_verb = s.is(
            vg.a,
            &["is", "was", "has", "does", "isn't", "wasn't", "hasn't", "doesn't"],
        ) || (s.tag(vg.a) == Tag::VerbS && s.bits(vg.a) & L::PLURAL == 0);
        let pl_verb = s.is(
            vg.a,
            &[
                "are", "were", "have", "do", "aren't", "weren't", "haven't", "don't",
            ],
        );
        if (plural_head && sg_verb) || (s.tag(sj.head) == Tag::Noun && pl_verb && s.w(sj.head).ends_with('s'))
        {
            return None;
        }
    }
    Some(Ic {
        a: q,
        subj: sj,
        vg,
        linked,
    })
}

/// After `c`, an opening phrase of its own up to the next comma (", in fact,", "in the
/// meantime,", ", exhausted from their journey,", "between 1500 and 1650,"), with no finite verb
/// in it; returns where the words after its comma start.
pub(super) fn opening_phrase(s: &S<'_>, start: usize) -> Option<usize> {
    let close = (start..(start + 12).min(s.len())).find(|&j| s.tag(j) == Tag::Punct(','))?;
    if close == start {
        return None;
    }
    // "one day,", "that year,", "the next morning,": a phrase of time.
    // ("a year later,", "two weeks earlier,", "50 years ago,")
    let later = close <= start + 4
        && close >= start + 2
        && matches!(s.tag(start), Tag::Det | Tag::Num)
        && s.is(close - 1, &["later", "earlier", "ago", "afterward", "afterwards"])
        && (start + 1..close - 1).any(|j| s.is(j, TIME_NOUNS));
    let time_np = later
        || close <= start + 3
            && matches!(s.tag(start), Tag::Det | Tag::Num | Tag::Pron | Tag::Adj)
            && s.is(
                close - 1,
                &[
                    "day",
                    "year",
                    "week",
                    "month",
                    "time",
                    "morning",
                    "night",
                    "evening",
                    "decade",
                    "century",
                    "summer",
                    "winter",
                    "spring",
                    "fall",
                    "autumn",
                    "afternoon",
                    "weekend",
                    "season",
                ],
            );
    let first_ok = matches!(
        s.tag(start),
        Tag::Prep | Tag::Adv | Tag::Past | Tag::Part | Tag::Ing | Tag::Num
    ) || time_np
        || s.is(start, LINKING)
        || s.is(
            start,
            &[
                "initially",
                "finally",
                "regardless",
                "today",
                "yesterday",
                "later",
                "eventually",
            ],
        );
    let no_finite = !(start + 1..close).any(|j| {
        matches!(
            s.tag(j),
            Tag::Be | Tag::Have | Tag::Modal | Tag::Do | Tag::VerbS | Tag::Sub | Tag::Wh | Tag::Conj
        ) && !(s.is(start, &["between", "from"]) && s.is(j, &["and", "to"]) && s.tag(j + 1) == Tag::Num)
    });
    (first_ok && no_finite && !s.is(start, &["of", "than", "like", "as"])).then_some(close + 1)
}

/// An imperative opening the segment: "Limit each paragraph…", "Use the following data…".
fn imperative_at(s: &S<'_>, p: usize) -> bool {
    capital(s, p) && imperative_verb(s, p)
}

/// A base form with its object after it, as an instruction starts: "Plot the data", "Write out
/// all numbers", "round your answers".
fn imperative_verb(s: &S<'_>, p: usize) -> bool {
    // "Write out all numbers": a particle between the verb and its object.
    let o = if s.is(p + 1, &["out", "up", "down", "off", "back", "in"]) && s.tag(p + 1) == Tag::Prep {
        p + 2
    } else {
        p + 1
    };
    s.word(p)
        && s.bits(p) & L::VERB != 0
        && matches!(s.tag(p), Tag::Verb | Tag::Noun | Tag::Other)
        && (s.bits(p) & L::NOMINAL == 0 || matches!(s.tag(o), Tag::Det | Tag::Poss))
        && matches!(s.tag(o), Tag::Det | Tag::Poss | Tag::Pron | Tag::Num)
}

/// After an instruction, a comma and another instruction ("Use the data to calculate the
/// answers, round your answers to four places"; "…, then follow with numerals"): two
/// sentences, as with any other clause (ADR-0050 §15).
fn imperative_join(s: &S<'_>, m: &Main, c: usize, b: usize) -> Option<Join> {
    let then = s.is(c + 1, &["then"]);
    let q = if then { c + 2 } else { c + 1 };
    // ("…, then follow with numerals": after "then", a verb with a phrase is an instruction too.)
    let verb = imperative_verb(s, q)
        || (then && s.word(q) && s.bits(q) & L::VERB != 0 && matches!(s.tag(q + 1), Tag::Prep | Tag::Adv))
        // "…, assume that commute times are…"
        || (s.tag(q) == Tag::Verb && s.is(q, COMPLEMENT) && s.is(q + 1, &["that"]));
    if q >= b || !verb || s.tag(q) == Tag::Noun && s.tag(q - 1) != Tag::Punct(',') {
        return None;
    }
    // A series closed by ", and …" ("Open the file, select the text, and press Delete.").
    if (c + 1..b).any(|x| {
        s.tag(x) == Tag::Punct(',')
            && s.is(x + 1, &["and", "or"])
            && (imperative_verb(s, x + 2) || s.is(x + 2, &["then"]) || ic_at(s, x + 2).is_some())
    }) {
        return None;
    }
    // ("Plot the mean, median and mode": a list, not a clause.)
    if s.tag(q) == Tag::Noun && !matches!(s.tag(q + 1), Tag::Det | Tag::Poss | Tag::Pron) {
        return None;
    }
    let subj = Subj {
        a: q,
        end: q,
        head: q,
        kind: SubjKind::Imperative,
        long: false,
    };
    Some(Join {
        at: At::Comma(c),
        left: m.p,
        left_whole: m.whole,
        imperative: m.imperative,
        right: Ic {
            a: c + 1,
            subj,
            vg: Vg {
                a: q,
                main: q,
                end: q + 1,
                fin: Fin::Yes,
            },
            linked: false,
        },
        phrase: false,
    })
}

// ---------------------------------------------------------------------------------------------
// Joins

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// The comma at this index.
    Comma(usize),
    /// No punctuation before the word at this index.
    Fused(usize),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Join {
    pub at: At,
    /// Where the first clause starts.
    pub left: usize,
    /// The first clause starts its segment (the sentence, or after ";" or ":").
    pub left_whole: bool,
    pub imperative: bool,
    pub right: Ic,
    /// The second clause follows an opening phrase of its own ("in the meantime, the AFL…").
    pub phrase: bool,
}

/// Which clause of the segment is the main clause, if any, and from where.
#[derive(Clone, Copy, Debug)]
struct Main {
    p: usize,
    v: usize,
    whole: bool,
    imperative: bool,
    /// The subject is a personal pronoun ("it", "we"…).
    personal: bool,
}

/// The positions where two independent clauses meet with nothing to join them.
pub(super) fn joins(s: &S<'_>) -> Vec<Join> {
    let mut out = Vec::new();
    let n = s.len();
    let start = first_word(s);
    if start >= n {
        return out;
    }
    // "The more…, the more…", questions, "Only…", "Not only…".
    if (s.is(start, &["the"]) && comparative(s, start + 1))
        || s.is(start, &["only", "not", "no"])
        || matches!(
            s.tag(start),
            Tag::Wh | Tag::Have | Tag::Be | Tag::Do | Tag::Modal | Tag::Neg
        )
    {
        return out;
    }
    let mut seg = start;
    while seg < n {
        let end = (seg..n)
            .find(|&j| {
                matches!(
                    s.tag(j),
                    Tag::Punct(';' | ':' | '\u{2014}' | '\u{2013}' | '?' | '!')
                )
            })
            .unwrap_or(n);
        segment(s, seg, end, &mut out);
        seg = end + 1;
        while seg < n && !s.word(seg) && s.tag(seg) != Tag::Num {
            seg += 1;
        }
    }
    out
}

fn segment(s: &S<'_>, a: usize, b: usize, out: &mut Vec<Join>) {
    if b <= a + 2 {
        return;
    }
    // A segment opened by a subordinator ("Because…, …", "When … …"): its first clause is not
    // a main clause.
    // ("The same day the Force Bill was signed, Senator Clay…", "Every time we meet, …": a
    // noun of time opening a clause without "when".)
    let time_clause = {
        let mut k = a;
        if matches!(s.tag(k), Tag::Det) || s.is(k, &["every", "each"]) {
            k += 1;
        }
        while (matches!(s.tag(k), Tag::Adj) || s.is(k, &["same", "first", "last", "next", "very"]))
            && !s.is(
                k,
                &[
                    "day", "moment", "time", "year", "week", "month", "night", "morning", "minute", "instant",
                ],
            )
        {
            k += 1;
        }
        k > a
            && k <= a + 3
            && s.is(
                k,
                &[
                    "day", "moment", "time", "year", "week", "month", "night", "morning", "minute", "instant",
                ],
            )
            && matches!(s.tag(k + 1), Tag::Det | Tag::Subj | Tag::Poss | Tag::Proper)
            && (k + 2..b).any(|j| s.tag(j) == Tag::Punct(','))
    };
    let opening_sub = s.is(a, SUBORDINATORS)
        || (s.is(a, &["now"]) && s.is(a + 1, &["that"]))
        || (s.is(a, &["even"]) && s.is(a + 1, &["though", "if", "when"]))
        || time_clause;
    let mut main: Option<Main> = None;
    let mut cands: Vec<usize> = Vec::new();
    // "But Henry Ford built…", "And yet…": a conjunction opening the sentence.
    let a = if s.tag(a) == Tag::Conj && s.word(a + 1) {
        a + 1
    } else {
        a
    };
    if !opening_sub {
        cands.push(a);
        // "Then 350,000 steelworkers went…"
        if s.tag(a) == Tag::Adv && s.word(a + 1) && !s.is(a, LINKING) {
            cands.push(a + 1);
        }
    }
    let words = (a..b).filter(|&j| s.word(j)).count();
    // "so … (that)", "such … (that)" without its "that" yet: the clause after may be it.
    let so_such = |to: usize| {
        (a..to).any(|j| s.is(j, &["so", "such"]) && !(j + 1..to).any(|x| s.is(x, &["that", "as"])))
    };
    let mut found: Vec<Join> = Vec::new();
    let mut i = a;
    while i < b {
        // Find the main clause first: at the segment start or after a comma that ends opening
        // material.
        if main.is_none() {
            // ("Second, although, once in power, Jefferson nudged…": still the "although"
            // clause, whose main clause comes later.)
            // ("After regaining power and aligning himself with the military, Mao launched…",
            // "Although tired, they…": a subordinator before an -ing phrase, an adjective or a
            // participle, closed by a comma, is a phrase and owes no verb.)
            // ("As a result, the company owner made…", "As the writer, you control…": "as"
            // before a noun phrase and a comma is a phrase too.)
            let phrase_sub = |j: usize| {
                (matches!(s.tag(j + 1), Tag::Ing | Tag::Adj | Tag::Part) || s.is(j, &["as"]))
                    && (j + 1..i).any(|x| s.tag(x) == Tag::Punct(','))
            };
            // ("Once students find a solution…, they will…": a base form after a plural or a
            // pronoun is the subordinate clause's verb.)
            let fin = |x: usize| {
                plain_finite(s, x)
                    || matches!(s.tag(x), Tag::Past | Tag::VerbS)
                    || (s.tag(x) == Tag::Verb && matches!(s.tag(x - 1), Tag::Subj | Tag::Plural))
            };
            let in_sub = (a..i).any(|j| s.is(j, SUBORDINATORS) && !phrase_sub(j) && !(j + 1..i).any(fin));
            // "Led by an Ottawa man named Pontiac, …", "Stung by the criticism, …": an opening
            // participle phrase is not the main clause.
            let participle_opener = i == a
                && s.bits(i) & (L::PART | L::PAST) != 0
                && s.is(
                    i + 1,
                    &["by", "in", "to", "with", "from", "as", "on", "at", "for"],
                );
            if cands.contains(&i) && !in_sub && !participle_opener {
                if let Some(ic) = ic_main(s, i).filter(|ic| !gap_in_opener(s, i, ic)) {
                    if ic.vg.main < b {
                        main = Some(Main {
                            p: i,
                            v: ic.vg.main,
                            whole: i == a,
                            imperative: false,
                            personal: ic.subj.kind == SubjKind::Personal,
                        });
                        i = ic.vg.main + 1;
                        continue;
                    }
                } else if i == a && imperative_at(s, i) {
                    main = Some(Main {
                        p: i,
                        v: i,
                        whole: true,
                        imperative: true,
                        personal: false,
                    });
                    i += 1;
                    continue;
                } else if let Some(v) = loose_main(s, i, b) {
                    main = Some(Main {
                        p: i,
                        v,
                        whole: i == a,
                        imperative: false,
                        personal: false,
                    });
                    i = v + 1;
                    continue;
                }
            }
            if s.tag(i) == Tag::Punct(',') {
                cands.push(i + 1);
            }
            // "…is similar to nominal scale data but there is a big difference…": with no main
            // clause read yet, a clause after "but", "yet" or "so" (or "and" with a pronoun) can
            // be one.
            if s.tag(i) == Tag::Conj
                && !opening_sub
                && !(a..i).any(|j| s.tag(j) == Tag::Sub || s.is(j, SUBORDINATORS))
                && (s.is(i, &["but", "yet", "so"])
                    || (s.is(i, &["and"]) && matches!(s.tag(i + 1), Tag::Subj | Tag::There)))
            {
                cands.push(i + 1);
            }
            i += 1;
            continue;
        }
        let Some(m) = main else { break };
        #[cfg(test)]
        if i == m.v + 1 {
            tests::WHY.with(|w| w.borrow_mut().push((m.p, "MAIN")));
            tests::WHY.with(|w| w.borrow_mut().push((m.v, "MAINV")));
        }
        let joined = if s.tag(i) == Tag::Punct(',') {
            comma_join(s, &m, i, b, so_such(i)).or_else(|| {
                if m.imperative {
                    imperative_join(s, &m, i, b)
                } else {
                    None
                }
            })
        } else if i > m.v && s.word(i) && !s.punct(i - 1) && words >= 6 && !so_such(i) {
            fused_join(s, &m, i, a, b)
        } else {
            None
        };
        if let Some(j) = joined {
            main = Some(Main {
                p: j.right.a,
                v: j.right.vg.main,
                whole: false,
                imperative: j.right.subj.kind == SubjKind::Imperative,
                personal: j.right.subj.kind == SubjKind::Personal,
            });
            i = j.right.vg.main + 1;
            found.push(j);
            continue;
        }
        i += 1;
    }
    // Four or more clauses joined by commas ("the Party controlled Congress, Adams was
    // president, the Act was in place, and…"), or three with no "and": a series, which many
    // styles allow.
    // (Joins after the series' closing ", and …" clause are not part of it.)
    let clause_after = |p: usize| {
        ic_at(s, p).is_some() || (s.is(p, &["then"]) && imperative_verb(s, p + 1)) || imperative_verb(s, p)
    };
    let closing = (a..b)
        .filter(|&c| s.tag(c) == Tag::Punct(',') && s.is(c + 1, &["and", "or"]) && clause_after(c + 2))
        .max();
    let before = |j: &Join| matches!(j.at, At::Comma(c) if closing.is_none_or(|k| c < k));
    if let Some(first) = found.iter().filter(|j| before(j)).map(|j| j.left).min() {
        let end = closing.unwrap_or(b);
        let clause_commas = (first..end)
            .filter(|&c| s.tag(c) == Tag::Punct(',') && !s.is(c - 1, LINKING) && clause_after(c + 1))
            .count();
        if clause_commas >= 2 {
            found.retain(|j| !before(j));
        }
    }
    out.extend(found);
}

/// "Amid disputes over the direction the company should take, Jobs clashed…": inside an opening
/// prepositional phrase, a clause whose verb is mostly used with an object and has none before
/// the comma is a relative clause without "that" (WordNet's frames), not the main clause.
fn gap_in_opener(s: &S<'_>, i: usize, ic: &Ic) -> bool {
    s.tag(i) == Tag::Prep
        && s.tag(s.skip_adv(ic.vg.end)) == Tag::Punct(',')
        && !object_after(s, &ic.vg)
        && frames::of(s.w(ic.vg.main), None).is_some_and(frames::Frames::transitive)
}

/// A clause whose subject the parser cannot read ("Between one-quarter and one-third of the
/// work force was…" is not this, but "Keystroke logging and social engineering attacks are…"
/// is): it does not open like a phrase, and a plainly finite verb follows a noun or a pronoun
/// before any comma, subordinator or relative word.
fn loose_main(s: &S<'_>, p: usize, b: usize) -> Option<usize> {
    if matches!(
        s.tag(p),
        Tag::Prep
            | Tag::Sub
            | Tag::To
            | Tag::Ing
            | Tag::Part
            | Tag::Past
            | Tag::Wh
            | Tag::Adv
            | Tag::Conj
            | Tag::Verb
    ) || s.punct(p)
        || s.is(p, LINKING)
    {
        return None;
    }
    (p + 1..b.min(p + 16))
        .take_while(|&j| !s.punct(j) && !matches!(s.tag(j), Tag::Sub | Tag::Wh) && !s.is(j, &["that"]))
        .find(|&j| {
            plain_finite(s, j)
                && matches!(
                    s.tag(j - 1),
                    Tag::Noun | Tag::Plural | Tag::Proper | Tag::Subj | Tag::Pron | Tag::Adv
                )
        })
}

/// Between the main verb and `to`: a subordinator, "that" or a question word whose clause the
/// words at `to` may complete or continue ("He said that if taxes rose, growth…", "…century
/// if, like their counterparts, they served…", "…meaning that 10 percent of the time, it…").
fn opener_open(s: &S<'_>, from: usize, to: usize, fused: bool) -> bool {
    (from..to).any(|j| {
        let opener = s.is(j, SUBORDINATORS) || s.is(j, &["that", "what", "how", "why", "who", "which"]);
        if !opener {
            return false;
        }
        // "such as", "as well as", "as a result": not a clause; "as they left": one.
        if s.is(j, &["as"])
            && (j > 0 && s.is(j - 1, &["such", "so", "well", "just"])
                || !matches!(s.tag(j + 1), Tag::Subj | Tag::Det | Tag::Poss | Tag::Proper))
        {
            return false;
        }
        // "that" as a determiner ("that solution") opens nothing.
        if s.is(j, &["that"]) && s.tag(j) == Tag::Det {
            return false;
        }
        // Its clause needs a finite verb before `to`; without one, it goes on after `to`.
        let fin = (j + 1..to).any(|x| {
            plain_finite(s, x)
                || matches!(s.tag(x), Tag::Past | Tag::VerbS)
                || (s.tag(x) == Tag::Verb && x > j + 1 && matches!(s.tag(x - 1), Tag::Subj | Tag::Plural))
        });
        if !fin {
            // ("…a courier for a ring of spies passing secrets to the Russian KGB", "…the
            // address delivered before the Convention of 1894": a preposition, not a clause.)
            let prepositional = !fused
                && s.is(j, &["as", "before", "after", "since", "until"])
                && matches!(
                    s.tag(j + 1),
                    Tag::Det | Tag::Poss | Tag::Num | Tag::Proper | Tag::Adj
                )
                && !(j + 1..to).any(|x| matches!(s.tag(x), Tag::Subj | Tag::Wh | Tag::Sub | Tag::Verb));
            return !prepositional;
        }
        // Conditions and times take a main clause after them ("…that when they get letters,
        // they put…"); so does any subordinator after "that", a conjunction or a comma.
        let conditional = s.is(
            j,
            &[
                "if",
                "when",
                "whenever",
                "once",
                "unless",
                "while",
                "whilst",
                "before",
                "after",
                "until",
                "where",
                "wherever",
                "whether",
                "since",
                "whichever",
                "whatever",
                "whoever",
            ],
        );
        let after_link =
            j > 0 && (s.is(j - 1, &["that"]) || matches!(s.tag(j - 1), Tag::Conj | Tag::Punct(',')));
        if fused {
            // With no comma, a condition or time clause attached to the first clause ("…, when
            // warriors killed colonists in a strike they also attacked…") ends where the next
            // subject starts; only one inside "that …" or after a conjunction takes it.
            let embedded = j > 0 && (s.is(j - 1, &["that"]) || s.tag(j - 1) == Tag::Conj);
            return embedded && !s.is(j, &["that", "who", "which"]);
        }
        (conditional || after_link) && !s.is(j, &["that", "who", "which"])
    })
}

/// The comma at `c` after the main clause `m`: does it join a second independent clause?
/// (In unit tests the reason for a "no" is recorded for `tests::debug`, ADR-0050 §17.)
fn comma_join(s: &S<'_>, m: &Main, c: usize, b: usize, so_such: bool) -> Option<Join> {
    let r = comma_join_why(s, m, c, b, so_such);
    #[cfg(test)]
    if let Err(why) = &r {
        tests::WHY.with(|w| w.borrow_mut().push((c + 1, why)));
    }
    r.ok()
}

fn comma_join_why(s: &S<'_>, m: &Main, c: usize, b: usize, so_such: bool) -> Result<Join, &'static str> {
    if c < m.p + 3 || c + 1 >= b || so_such {
        return Err("too-short");
    }
    // "…is not only overwhelming, it's hard…": the second half of "not only … (but)".
    if (m.p..c).any(|j| s.is(j, &["not"]) && s.is(j + 1, &["only"])) {
        return Err("not-only");
    }
    // "That is, …", "The good part is, …": a clause cannot end on its auxiliary.
    if m.v + 1 == c && matches!(s.tag(m.v), Tag::Be | Tag::Have | Tag::Do | Tag::Modal) {
        return Err("ends-on-auxiliary");
    }
    let next = c + 1;
    if matches!(s.tag(next), Tag::Conj | Tag::Sub | Tag::Wh)
        || s.punct(next)
        || s.is(next, &["that", "then", "whose"])
    {
        return Err("next-joins");
    }
    // "the existing, identity proofed record": a comma between modifiers.
    if matches!(s.tag(c - 1), Tag::Det | Tag::Poss)
        || (matches!(s.tag(c - 1), Tag::Adj | Tag::Ing)
            && matches!(s.tag(c - 2), Tag::Det | Tag::Poss | Tag::Adj))
    {
        return Err("between-modifiers");
    }
    // The stretch since the last comma (or the main verb): what the comma closes.
    let start_of = |end: usize| {
        (m.v + 1..end)
            .rev()
            .find(|&j| s.tag(j) == Tag::Punct(','))
            .map_or(m.v + 1, |j| j + 1)
    };
    let fin_in =
        |x: usize, y: usize| (x..y).any(|j| plain_finite(s, j) || matches!(s.tag(j), Tag::Past | Tag::VerbS));
    let mut piece = start_of(c);
    // Where the piece's own words end (a relative clause after them does not count).
    let mut fin_end = c;
    // ("…, and except for Hill's division, which remained…, Jackson hurried…": a relative
    // clause closed by the comma belongs to the piece before it; "…, and for Latinos,
    // especially Mexican Americans, he…": so does a phrase with no verb.)
    for _ in 0..3 {
        if piece <= m.v + 2 {
            break;
        }
        let back = start_of(piece - 1);
        let rel = s.is(piece, &["which", "who", "whom", "whose"]);
        let phrase_after_conj = !fin_in(piece, fin_end)
            && matches!(s.tag(piece), Tag::Adv | Tag::Prep)
            && (back..piece - 1).any(|j| s.tag(j) == Tag::Conj);
        if !rel && !phrase_after_conj {
            break;
        }
        fin_end = piece - 1;
        piece = back;
    }
    // ("…called him an “authentic hero,” and for Latinos…": a conjunction inside the piece,
    // before an opening phrase with no verb, owns what follows.)
    if let Some(q) = (piece..fin_end).rev().find(|&j| s.tag(j) == Tag::Conj) {
        if q > piece
            && matches!(s.tag(q + 1), Tag::Prep | Tag::Adv | Tag::Num | Tag::Sub)
            && !fin_in(q + 1, fin_end)
        {
            piece = q;
        }
    }
    let piece_finite = fin_in(piece, fin_end);
    // ("…may include the history of the area, economics, the number and depth of wells
    // previously drilled…": after a short noun phrase between two commas, the next piece is the
    // next item of a list.)
    let list_before = piece > m.v + 1
        && s.tag(piece - 1) == Tag::Punct(',')
        && c - piece <= 4
        && (piece..c).all(|j| {
            matches!(
                s.tag(j),
                Tag::Det | Tag::Poss | Tag::Adj | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num
            )
        })
        && matches!(
            s.tag(c + 1),
            Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Adj
        );
    if list_before {
        return Err("np-list");
    }
    let list_item = s.tag(piece) == Tag::Conj
        && matches!(
            s.tag(piece + 1),
            Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Adj | Tag::Proper | Tag::Num
        )
        && !s.is(c - 1, TIME_NOUNS);
    // ("…as smooth and easy as possible, this…": "as" before an adjective compares.)
    // (Not "as soon as people begin…": the second "as" must not open a clause.)
    let comparison = s.is(piece, &["as"])
        && matches!(s.tag(piece + 1), Tag::Adj | Tag::Adv)
        && (piece + 2..c)
            .find(|&k| s.is(k, &["as"]))
            .is_some_and(|k| k + 1 == c || matches!(s.tag(k + 1), Tag::Adj | Tag::Adv | Tag::Num));
    if (s.tag(piece) == Tag::Conj && !list_item && !piece_finite)
        || (s.is(piece, SUBORDINATORS) && !comparison)
    {
        return Err("piece-owned");
    }
    // "…, that is, …", "…, in other words, …", "…, for example, …": an explanation follows.
    let w = |k: usize| s.w(k);
    if (w(piece) == "that" && w(piece + 1) == "is" && piece + 2 == c)
        || (w(piece) == "in" && w(piece + 1) == "other" && w(piece + 2) == "words")
        || (w(piece) == "for" && matches!(w(piece + 1), "example" | "instance") && piece + 2 == c)
        || (matches!(w(piece), "namely" | "i.e." | "e.g." | "ie" | "eg") && piece + 1 == c)
    {
        return Err("explanation");
    }
    if opener_open(s, m.v + 1, c, false) {
        return Err("clause-open");
    }
    // A conjunction that joins a clause right before the comma ("…, and, …").
    if (m.v + 1..c).any(|j| s.tag(j) == Tag::Conj && (j + 1 == c || s.tag(j + 1) == Tag::Punct(','))) {
        return Err("conjunction-before");
    }
    // Reported speech: "Smith argued, …", "…, he said."
    if s.is(c - 1, REPORTING)
        || (s.is(c - 2, REPORTING) && matches!(s.tag(c - 1), Tag::Pron | Tag::Subj | Tag::Adv))
        // "Today, I'm proud to say, the…"
        || (s.tag(c - 2) == Tag::To && (s.is(c - 1, REPORTING) || s.is(c - 1, COMPLEMENT)))
    {
        return Err("reported-speech");
    }
    let (right, phrase) = match ic_at(s, next) {
        Some(r) => (r, false),
        None => {
            // ", in the meantime, the AFL…", ", meanwhile, there were…", ", raising too few
            // crops, they…" (the finding then covers the phrase: it can belong to either side).
            let after = opening_phrase(s, next).ok_or("cj-no-phrase")?;
            (ic_at(s, after).ok_or("cj-no-ic-after-phrase")?, true)
        }
    };
    if right.vg.main >= b || s.is(right.a, &["that", "which", "who"]) {
        return Err("no-clause-after");
    }
    // "the existing, identity proofed record": a modifier, a comma, more of the noun phrase.
    if right.subj.kind == SubjKind::Bare
        && s.bits(c - 1) & (L::ADJ | L::ING) != 0
        && matches!(s.tag(c - 2), Tag::Det | Tag::Poss)
    {
        return Err("modifier-continues");
    }
    // A parenthetical: ", it seems,", ", we believe,", ", he said."
    let tail = s.skip_adv(right.vg.main + 1);
    let aside = s.is(right.vg.main, COMPLEMENT)
        || s.is(right.vg.main, REPORTING)
        || s.is(
            right.vg.main,
            &["seems", "seem", "seemed", "appears", "appear", "appeared"],
        );
    if !phrase && right.vg.main <= right.a + 2 && aside && (s.punct(tail) || tail >= b) {
        return Err("parenthetical");
    }
    if s.is(right.vg.main, REPORTING) && (s.punct(tail) || tail >= b) {
        return Err("reporting-after");
    }
    // "…Adams, a result denounced by…": an appositive, not a clause.
    if s.is(right.a, &["a", "an"])
        && s.tag(right.vg.main) == Tag::Past
        && s.bits(right.vg.main) & L::PART != 0
    {
        return Err("appositive");
    }
    // "We came, we saw, and we left": a list of short clauses.
    if c - m.p <= 6
        && (c + 1..b).any(|j| {
            s.tag(j) == Tag::Punct(',') && s.is(j + 1, &["and", "or", "but"]) && ic_main(s, j + 2).is_some()
        })
    {
        return Err("short-clause-list");
    }
    Ok(Join {
        at: At::Comma(c),
        left: m.p,
        left_whole: m.whole,
        imperative: m.imperative,
        right,
        phrase,
    })
}

/// Words that name a role before a name ("governor Calvin Coolidge", "his son John").
const TITLES: &[&str] = &[
    "governor",
    "president",
    "senator",
    "general",
    "judge",
    "king",
    "queen",
    "prince",
    "princess",
    "secretary",
    "minister",
    "chief",
    "leader",
    "author",
    "writer",
    "son",
    "daughter",
    "wife",
    "husband",
    "brother",
    "sister",
    "father",
    "mother",
    "colleague",
    "professor",
    "captain",
    "colonel",
    "lieutenant",
    "admiral",
    "bishop",
    "pope",
    "emperor",
    "representative",
    "congressman",
    "congresswoman",
    "justice",
    "attorney",
    "ambassador",
    "commander",
    "director",
    "founder",
    "poet",
    "novelist",
    "artist",
    "explorer",
    "journalist",
    "editor",
    "activist",
    "abolitionist",
    "reformer",
    "candidate",
    "nominee",
    "chairman",
    "chairwoman",
    "mayor",
    "officer",
    "sergeant",
    "student",
    "teacher",
    "friend",
    "partner",
    "pastor",
    "reverend",
    "rabbi",
    "doctor",
    "dr",
    "mr",
    "mrs",
    "ms",
    "saint",
    "st",
    "lord",
    "lady",
    "sir",
    "dame",
    "uncle",
    "aunt",
    "cousin",
    "nephew",
    "niece",
    "grandson",
    "granddaughter",
    "leader",
    "speaker",
    "spokesman",
    "spokeswoman",
    "economist",
    "historian",
    "scientist",
    "philosopher",
    "theologian",
    "physician",
    "lawyer",
    "merchant",
    "planter",
    "slave",
    "chief",
    "warrior",
];

/// Nouns that open a sentence-opening phrase ("In addition, …", "In the meantime, …", "In
/// time, …", "At that point, …").
const OPENER_NOUNS: &[&str] = &[
    "addition",
    "fact",
    "contrast",
    "general",
    "particular",
    "short",
    "sum",
    "summary",
    "turn",
    "response",
    "time",
    "meantime",
    "practice",
    "theory",
    "reality",
    "effect",
    "conclusion",
    "retrospect",
    "return",
    "comparison",
    "total",
    "case",
    "cases",
    "end",
    "past",
    "meanwhile",
    "point",
    "years",
    "decade",
    "decades",
    "century",
    "centuries",
    "spring",
    "summer",
    "fall",
    "autumn",
    "winter",
    "war",
    "beginning",
    "first",
    "time",
    "moment",
    "aftermath",
    "wake",
    "interim",
    "future",
    "addition",
    "practice",
    "contrast",
    "example",
    "instance",
    "result",
    "consequence",
    "words",
    "sense",
    "way",
    "view",
    "light",
    "spite",
    "years",
    "months",
    "weeks",
    "days",
    "period",
    "era",
    "age",
];

/// A sentence-opening phrase at `p` ("in the meantime", "in 1858", "between 1500 and 1650",
/// "during the war", "at that point") followed by a comma; returns where its clause starts.
fn opening_pp(s: &S<'_>, p: usize) -> Option<usize> {
    // "…the Senate a year later, the Supreme Court…", "…50 years ago, this company…": a phrase
    // of time ending in "later", "earlier" or "ago".
    if matches!(s.tag(p), Tag::Det | Tag::Num) || s.is(p, &["several", "many", "some", "few"]) {
        let close = (p + 1..(p + 5).min(s.len())).find(|&j| s.punct(j))?;
        let ok = s.tag(close) == Tag::Punct(',')
            && close >= p + 2
            && s.is(close - 1, &["later", "earlier", "ago", "afterward", "afterwards"])
            && (p + 1..close - 1).all(|j| s.is(j, TIME_NOUNS) || matches!(s.tag(j), Tag::Num | Tag::Adj))
            && (p + 1..close - 1).any(|j| s.is(j, TIME_NOUNS));
        return ok.then_some(close + 1);
    }
    if s.tag(p) != Tag::Prep {
        return None;
    }
    let after = opening_phrase(s, p)?;
    let comma = after - 1;
    let always = s.is(
        p,
        &[
            "during",
            "after",
            "before",
            "within",
            "throughout",
            "since",
            "until",
            "between",
            "despite",
        ],
    ) && comma <= p + 7;
    // The phrase's last word is a year or a word that opens sentences ("in 1858,", "in the
    // meantime,", "in addition,"), and the phrase is short.
    let head_ok = comma <= p + 4 && (s.tag(comma - 1) == Tag::Num || s.is(comma - 1, OPENER_NOUNS));
    // "in late April 1919,", "by 1805,": a date anywhere in a short phrase; "in the process,",
    // "at that point,", "in an observational study,": a determiner and a noun.
    let dated = comma <= p + 5 && (p + 1..comma).any(|j| s.tag(j) == Tag::Num);
    let np = comma <= p + 5
        && matches!(s.tag(p + 1), Tag::Det | Tag::Poss)
        && !s.is(
            p + 1,
            &["all", "both", "each", "every", "some", "any", "many", "most"],
        )
        && matches!(s.tag(comma - 1), Tag::Noun | Tag::Plural | Tag::Ing)
        && (p + 2..comma - 1).all(|j| matches!(s.tag(j), Tag::Adj | Tag::Noun | Tag::Num));
    (s.is(
        p,
        &["in", "at", "on", "by", "for", "from", "over", "with", "under"],
    ) && (head_ok || dated || np)
        || always)
        .then_some(after)
}

/// Two words meeting at `p` with no punctuation after the main clause `m`: does a second
/// independent clause start there? (In unit tests the reason for a "no" is recorded for
/// `tests::debug`.)
fn fused_join(s: &S<'_>, m: &Main, p: usize, a: usize, b: usize) -> Option<Join> {
    let r = fused_join_why(s, m, p, a, b);
    #[cfg(test)]
    if let Err(why) = &r {
        tests::WHY.with(|w| w.borrow_mut().push((p, why)));
    }
    r.ok()
}

fn fused_join_why(s: &S<'_>, m: &Main, p: usize, a: usize, b: usize) -> Result<Join, &'static str> {
    let prev = s.tag(p - 1);
    if !s.word(p) {
        return Err("not-a-word");
    }
    // The first clause can end here: on a noun, a pronoun, a number, an adverb, an adjective
    // after "be", a participle after an auxiliary.
    let ends = match prev {
        Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Pron => true,
        Tag::Adv => {
            !s.is(p - 1, LINKING)
                && !s.is(
                    p - 1,
                    &[
                        "so", "too", "very", "only", "even", "just", "rather", "quite", "not", "also",
                        "still", "more", "most", "less", "how", "however", "then", "now", "once", "well",
                        "almost", "far", "much",
                    ],
                )
        }
        Tag::Adj => {
            p >= 2
                && (matches!(s.tag(p - 2), Tag::Be | Tag::Adv)
                    || s.tag(p - 2) == Tag::Conj && matches!(s.tag(p - 3), Tag::Adj)
                    // "as smooth and easy as possible"
                    || (s.is(p - 2, &["as"]) && (p.saturating_sub(7)..p - 2).any(|j| s.is(j, &["as"]))))
        }
        Tag::Past | Tag::Part => {
            p >= 2
                && (matches!(s.tag(p - 2), Tag::Be | Tag::Adv | Tag::Have)
                    // "…unions atrophied in the meantime, the AFL…" (but not a verb then a
                    // pronoun: "Nixon forgot he was…" has a clause without "that", and the verbs
                    // that take one are too many to list)
                    || (matches!(s.tag(p - 2), Tag::Subj | Tag::Noun | Tag::Plural | Tag::Proper) && opening_pp(s, p).is_some()))
        }
        _ => false,
    };
    // "…the Russian KGB however, she had no…", "…nine states had ratified however, two…": a
    // linking adverb and its comma right after a word that can end a clause start the second
    // sentence (inside a sentence it would follow a comma: "…, however, …").
    let linking = s.is(p, LINKING)
        && s.tag(p + 1) == Tag::Punct(',')
        && matches!(
            prev,
            Tag::Noun
                | Tag::Plural
                | Tag::Proper
                | Tag::Num
                | Tag::Pron
                | Tag::Adv
                | Tag::Adj
                | Tag::Past
                | Tag::Part
                | Tag::Verb
                | Tag::VerbS
        )
        && !s.is(p - 1, LINKING)
        && !s.is(
            p - 1,
            &["that", "there", "than", "as", "so", "how", "and", "or", "but"],
        );
    if linking {
        let mut r = clause_after(s, p + 2, b).ok_or("linking-no-ic")?;
        r.linked = true;
        if r.vg.main >= b {
            return Err("linking-no-ic");
        }
        if s.is(a, SUBORDINATORS) && !(a..p).any(|j| s.tag(j) == Tag::Punct(',')) {
            return Err("linking-in-sub");
        }
        // (An open clause before it — "as a courier for…" is only a phrase — unless a pronoun
        // opens the second sentence.)
        if opener_open(s, m.v + 1, p, true) && r.subj.kind != SubjKind::Personal {
            return Err("linking-opener-open");
        }
        return Ok(Join {
            at: At::Fused(p),
            left: m.p,
            left_whole: m.whole,
            imperative: m.imperative,
            right: r,
            phrase: false,
        });
    }
    if !ends
        || s.is(
            p - 1,
            &[
                "that",
                "there",
                "than",
                "as",
                "whereby",
                "wherein",
                "whereupon",
                "whence",
            ],
        )
    {
        return Err("no-end");
    }
    if s.is(
        p,
        &[
            "that", "you", "no", "all", "both", "each", "more", "less", "most", "many", "much", "few",
            "several", "such", "other", "another", "any", "some", "enough", "one", "her", "whose", "which",
            "whom", "what",
        ],
    ) && !(s.is(p, &["some", "many", "most", "all", "both", "several", "few", "other"])
        && (s.is(p + 1, &["of"]) || matches!(s.tag(p + 1), Tag::Plural | Tag::Adj)))
        // "…during the war many continued to serve…": a quantity word standing alone before a
        // plainly finite verb.
        && !(s.is(p, &["many", "most", "some", "several", "few"])
            && s.tag(p + 1) == Tag::Past)
    {
        return Err("closed-opener");
    }
    // ("Let the students choose…", "Have the class vote…": right after an instruction's verb,
    // a clause is its object.)
    if m.imperative && p == m.v + 1 {
        return Err("after-instruction-verb");
    }
    // The second clause may open with a phrase of its own: "…atrophied in the meantime, the
    // AFL had…".
    let (right, phrase) = match ic_at(s, p) {
        Some(r) if r.a == p => (r, false),
        Some(_) => return Err("ic-not-at-p"),
        // "…North Carolina raising too few crops, they relied…": an -ing phrase before a
        // pronoun; "…the next three exercises nationally, 80 percent…": an adverb in -ly.
        None if (s.tag(p) == Tag::Ing && matches!(prev, Tag::Noun | Tag::Plural | Tag::Proper))
            || (s.tag(p) == Tag::Adv
                && s.w(p).ends_with("ly")
                && !s.is(p, LINKING)
                && s.tag(p + 1) == Tag::Punct(',')) =>
        {
            let after = opening_phrase(s, p).ok_or("no-opener")?;
            let r = ic_at(s, after).filter(|r| r.a == after).ok_or("no-ic-after-opener")?;
            // ("…was not only a time of downturns resulting from…, it was also…")
            if (a..p).any(|j| s.is(j, &["not"]) && s.is(j + 1, &["only"])) {
                return Err("not-only");
            }
            if s.tag(p) == Tag::Ing && r.subj.kind != SubjKind::Personal {
                return Err("ing-opener-not-pronoun");
            }
            if r.linked {
                return Err("linking-after-phrase");
            }
            (r, true)
        }
        // "Test the claim at the 10 percent level assume that…": a second instruction.
        None if m.imperative
            && s.tag(p) == Tag::Verb
            && s.bits(p) & L::VERB != 0
            && (imperative_verb(s, p) || (s.is(p, COMPLEMENT) && s.is(p + 1, &["that"])))
            && matches!(prev, Tag::Noun | Tag::Plural)
            && !s.is(m.v, COMPLEMENT)
            && !s.is(
                m.v,
                &["have", "let", "make", "help", "see", "watch", "hear", "feel", "get", "notice"],
            )
            && !s.is(p, &["need", "dare"])
            // (Only noun phrases and prepositional phrases between the two: not "Use this
            // lesson to have students analyze…", "…would help the emergency personnel find…".)
            && (m.v + 1..p).all(|j| {
                matches!(
                    s.tag(j),
                    Tag::Det | Tag::Poss | Tag::Adj | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Prep
                ) || (s.tag(j) == Tag::Adv && !s.is(j, &["not", "never"]))
                    // "Use the data to calculate the following answers round…" (but not "to
                    // have students analyze…", "to help students understand…")
                    || (s.tag(j) == Tag::To && s.tag(j + 1) == Tag::Verb)
                    || (s.tag(j) == Tag::Verb
                        && s.tag(j - 1) == Tag::To
                        && !s.is(
                            j,
                            &["have", "let", "make", "help", "see", "watch", "hear", "feel", "get", "notice"],
                        ))
            }) =>
        {
            let subj = Subj {
                a: p,
                end: p,
                head: p,
                kind: SubjKind::Imperative,
                long: false,
            };
            (
                Ic {
                    a: p,
                    subj,
                    vg: Vg {
                        a: p,
                        main: p,
                        end: p + 1,
                        fin: Fin::Yes,
                    },
                    linked: false,
                },
                false,
            )
        }
        None => {
            let after = opening_pp(s, p).ok_or("no-pp")?;
            let r = ic_at(s, after).ok_or("no-ic-after-pp")?;
            // "…collected in 2019, however, the analysis…": the linking word starts the second
            // sentence, so the comma is the place (the comma rule reports it).
            if r.linked {
                return Err("linking-after-phrase");
            }
            (r, true)
        }
    };
    if right.vg.main >= b {
        return Err("clause-beyond-segment");
    }
    // ("…at one location, an organizational method called vertical integration": after a
    // phrase and its comma, a noun phrase with a participle is an appositive.)
    if phrase
        && matches!(right.subj.kind, SubjKind::Det | SubjKind::Bare)
        && right.vg.fin != Fin::Yes
        && s.bits(right.vg.main) & L::PART != 0
        && (s.is(s.skip_adv(right.vg.main + 1), &["by", "as", "for", "to"])
            || s.is(
                right.vg.main,
                &[
                    "called",
                    "named",
                    "termed",
                    "known",
                    "labeled",
                    "labelled",
                    "dubbed",
                    "titled",
                    "entitled",
                    "nicknamed",
                    "considered",
                    "regarded",
                    "described",
                    "designed",
                    "intended",
                    "used",
                    "based",
                ],
            ))
    {
        return Err("phrase-appositive");
    }
    let sj = right.subj;
    // A name only after a lower-case word that is not a title ("governor Calvin Coolidge").
    if (capital(s, p) || s.tag(p) == Tag::Proper)
        && !(s.is(p, &["i"]) && s.tag(p) == Tag::Subj)
        && (prev == Tag::Proper
            || capital(s, p - 1)
            || s.is(p - 1, TITLES)
            || (prev == Tag::Num && p >= 2 && matches!(s.tag(p - 2), Tag::Det | Tag::Poss)))
    {
        return Err("name-continues");
    }
    // After an active verb, a noun phrase is its object ("had placed restrictions on…", "had
    // helped the United States win…"); only a pronoun subject starts a clause there.
    if !phrase
        && matches!(prev, Tag::Past | Tag::Part | Tag::Verb | Tag::VerbS)
        && !(p >= 2
            && (s.tag(p - 2) == Tag::Be || (s.tag(p - 2) == Tag::Adv && p >= 3 && s.tag(p - 3) == Tag::Be)))
        && sj.kind != SubjKind::Personal
    {
        return Err("object-of-verb");
    }
    // "…the armed forces executive agencies…": a bare noun after a noun may continue it; after
    // an adverb it must start with a noun ("…more quickly readers call…").
    // ("…in a pitched battle Georgians over the border were…": a capitalised plural after a
    // lower-case noun is a name, not the rest of the noun.)
    let name_after_noun = capital(s, p)
        && !capital(s, p - 1)
        && !s.is(p - 1, TITLES)
        && (matches!(prev, Tag::Noun | Tag::Plural)
            || (prev == Tag::Adj && p >= 2 && matches!(s.tag(p - 2), Tag::Be | Tag::Adv)))
        && matches!(s.tag(sj.head), Tag::Plural | Tag::Proper)
        && (p..=sj.head).all(|j| capital(s, j));
    if sj.kind == SubjKind::Bare
        && !phrase
        && !name_after_noun
        && (matches!(prev, Tag::Noun | Tag::Plural | Tag::Proper | Tag::Adj | Tag::Num)
            || !matches!(s.tag(p), Tag::Noun | Tag::Plural))
    {
        return Err("noun-continues");
    }
    // A subordinate clause opening the segment without a comma ("When Coolidge left office the
    // economy…"): a missing comma, not two sentences.
    if s.is(a, SUBORDINATORS) && !(a..p).any(|j| s.tag(j) == Tag::Punct(',')) {
        return Err("opening-subordinate");
    }
    // After a conjunction with no verb of its own yet ("…, and in addition there is…", "but
    // more often we…"), the clause belongs to the conjunction.
    if let Some(k) = (m.v + 1..p)
        .rev()
        .find(|&j| s.tag(j) == Tag::Conj || s.tag(j) == Tag::Punct(','))
    {
        let k = if s.tag(k) == Tag::Punct(',') && k > 0 && s.tag(k - 1) == Tag::Conj {
            k - 1
        } else {
            k
        };
        let conj_at = if s.tag(k) == Tag::Conj {
            Some(k)
        } else if k + 1 < p && s.tag(k + 1) == Tag::Conj {
            Some(k + 1)
        } else {
            None
        };
        // (Not "spending and increasing deficits he…": the conjunction joins noun phrases.)
        if let Some(q) = conj_at {
            let opener = matches!(
                s.tag(q + 1),
                Tag::Prep | Tag::Adv | Tag::Num | Tag::Punct(',') | Tag::Sub
            ) || s.is(q + 1, LINKING)
                || s.is(
                    q + 1,
                    &[
                        "more", "most", "less", "even", "still", "then", "now", "yet", "also", "so",
                    ],
                );
            if opener && !(q + 1..p).any(|x| plain_finite(s, x) || matches!(s.tag(x), Tag::Past | Tag::VerbS))
            {
                return Err("conjunction-owns");
            }
        }
    }
    if opener_open(s, m.v + 1, p, true) {
        return Err("clause-open");
    }
    // Reported speech and thought without "that": "told the students it was…", "by saying he…",
    // "believed the legislature was…", "so sure the plan…".
    // (The verb is right before, or only adverbs or a short indirect object lie between.)
    const DITRANSITIVE: &[&str] = &[
        "told",
        "tell",
        "tells",
        "telling",
        "showed",
        "show",
        "shows",
        "showing",
        "reminded",
        "remind",
        "informed",
        "inform",
        "warned",
        "warn",
        "assured",
        "assure",
        "taught",
        "teach",
        "convinced",
        "convince",
        "promised",
        "promise",
        "asked",
        "ask",
        "persuaded",
        "notified",
        "advised",
        "wrote",
    ];
    if (m.personal && s.is(p - 1, COMPLEMENT_ADJ)) || s.is(p - 1, COMPLEMENT_ADJ_ANY) {
        return Err("complement-adjective");
    }
    let first = (m.p..p)
        .rev()
        .take(6)
        .find(|&j| s.is(j, COMPLEMENT) || s.is(j, REPORTING) || s.is(j, REPORTING_ING));
    if let Some(j) = first {
        let between_adv = (j + 1..p).all(|x| matches!(s.tag(x), Tag::Adv | Tag::Neg));
        let short_np = s.is(j, DITRANSITIVE)
            && p - j <= 5
            && (j + 1..p).all(|x| {
                matches!(
                    s.tag(x),
                    Tag::Det
                        | Tag::Poss
                        | Tag::Adj
                        | Tag::Noun
                        | Tag::Plural
                        | Tag::Proper
                        | Tag::Pron
                        | Tag::Num
                )
            });
        if between_adv || short_np {
            return Err("reported-clause");
        }
    }
    // A noun of time, place, manner or reason takes a clause without a relative word.
    if s.is(p - 1, RELATIVE_NOUNS) {
        return Err("relative-noun");
    }
    // A relative clause without "that" after a noun: "the evidence they found was weak", "the
    // change they sought.", "a key it shares with the RP", "a fort it called Fort Caroline".
    let nominal_prev = matches!(prev, Tag::Noun | Tag::Plural | Tag::Proper | Tag::Pron | Tag::Num);
    if nominal_prev && !phrase {
        if !s.is(right.vg.main, COMPLEMENT) && later_finite(s, right.vg.end, b) {
            return Err("relative-later-verb");
        }
        // "terms they think they might use": the gap can be inside the verb's own clause.
        if s.is(right.vg.main, COMPLEMENT) {
            let mut n = s.skip_adv(right.vg.main + 1);
            if s.is(n, &["that"]) {
                n += 1;
            }
            if let Some(inner) = ic_at(s, n) {
                if !object_after(s, &inner.vg) || later_finite(s, inner.vg.end, b) {
                    return Err("relative-inner-gap");
                }
            }
        }
        if !object_after(s, &right.vg)
            && !complete_without_object(s, &right.vg)
            && !passive_complete(s, &right.vg)
            && sj.kind != SubjKind::Quantity
        {
            return Err("relative-gap");
        }
        // ("…and others took up their cause": a particle and its object leave no gap.)
        let particle = s.is(right.vg.main + 1, &["up", "over", "out", "off", "back", "on"])
            && matches!(s.tag(right.vg.main + 2), Tag::Det | Tag::Poss);
        let idiom = particle
            || s.is(right.vg.main, &["took", "takes", "take"])
                && s.is(
                    right.vg.main + 1,
                    &[
                        "place",
                        "part",
                        "office",
                        "control",
                        "power",
                        "effect",
                        "advantage",
                        "care",
                        "shape",
                        "hold",
                    ],
                );
        if !idiom
            && s.is(
                right.vg.main,
                &[
                    "called",
                    "named",
                    "termed",
                    "considered",
                    "deemed",
                    "made",
                    "took",
                    "takes",
                    "take",
                    "cost",
                    "costs",
                    "need",
                    "needs",
                    "needed",
                    "want",
                    "wants",
                    "wanted",
                ],
            )
        {
            return Err("relative-two-complements");
        }
    }
    if s.is(right.vg.main, REPORTING) && s.punct(s.skip_adv(right.vg.main + 1)) {
        return Err("reporting-after");
    }
    Ok(Join {
        at: At::Fused(p),
        left: m.p,
        left_whole: m.whole,
        imperative: m.imperative,
        right,
        phrase,
    })
}

/// What a clause after a noun must have to be read as a new sentence rather than a relative
/// clause without "that": an object or complement right after its verb (no gap).
pub(super) fn object_after(s: &S<'_>, vg: &Vg) -> bool {
    let m = vg.main;
    let mut n = s.skip_adv(m + 1);
    // "took up their cause", "set out the rules": a particle before the object.
    if s.is(n, &["up", "out", "down", "off", "back"])
        && matches!(s.tag(n + 1), Tag::Det | Tag::Poss)
        && !matches!(s.tag(m), Tag::Be | Tag::Have | Tag::Modal | Tag::Do)
    {
        n += 1;
    }
    // ("the previous week" is a time phrase; "longer hours" is an object.)
    let time_np = (s.tag(n) == Tag::Det || s.is(n, &["last", "next", "previous", "following", "same"]))
        && np_core(s, n).is_some_and(|(_, h)| s.is(h, TIME_NOUNS));
    if time_word(s, n) || time_np {
        return false;
    }
    match s.tag(n) {
        Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Proper | Tag::Noun | Tag::Plural | Tag::Ing => {
            true
        }
        Tag::Subj => true,
        Tag::Adj => {
            matches!(s.tag(m), Tag::Be) || matches!(s.tag(n + 1), Tag::Noun | Tag::Plural | Tag::Proper)
        }
        Tag::Sub | Tag::Wh => s.is(m, COMPLEMENT),
        Tag::To => {
            matches!(s.tag(n + 1), Tag::Verb | Tag::Be | Tag::Have)
                && verb_group(s, n + 1).is_some_and(|inner| object_after(s, &inner))
        }
        _ => false,
    }
}

/// A clause at `q`, possibly after an opening phrase ("during the first year…, the CIA…") or a
/// subordinate clause with its comma ("if you were to say…, you would…").
fn clause_after(s: &S<'_>, q: usize, b: usize) -> Option<Ic> {
    if let Some(r) = ic_at(s, q).filter(|r| r.a == q) {
        return Some(r);
    }
    if let Some(after) = opening_phrase(s, q) {
        if let Some(r) = ic_at(s, after).filter(|r| r.a == after) {
            return Some(r);
        }
    }
    if s.is(q, SUBORDINATORS) {
        let c = (q + 2..b.min(q + 40)).find(|&j| s.tag(j) == Tag::Punct(','))?;
        if (q + 1..c).any(|x| plain_finite(s, x) || matches!(s.tag(x), Tag::Past | Tag::VerbS)) {
            return ic_at(s, c + 1).filter(|r| r.a == c + 1);
        }
    }
    None
}

/// A passive with nothing missing after it: "…this move was met with active resistance",
/// "…the three women were arrested." After a noun, such a clause is a new sentence: a relative
/// clause without "that" leaves a gap, and a passive only leaves one with a verb of giving or
/// telling ("the book the students were given") or a stranded preposition.
fn passive_complete(s: &S<'_>, vg: &Vg) -> bool {
    let m = vg.main;
    let pp_after = |n: usize| {
        s.tag(n) == Tag::Prep
            && matches!(
                s.tag(n + 1),
                Tag::Det
                    | Tag::Poss
                    | Tag::Noun
                    | Tag::Plural
                    | Tag::Proper
                    | Tag::Num
                    | Tag::Adj
                    | Tag::Pron
            )
            && !time_word(s, n + 1)
            && !np_core(s, n + 1).is_some_and(|(_, h)| s.is(h, TIME_NOUNS))
    };
    // "…Georgians over the border were on high alert": "be" with a phrase after it.
    if s.tag(m) == Tag::Be && pp_after(s.skip_adv(m + 1)) {
        return true;
    }
    // "…many continued to serve in agricultural work": an infinitive with nothing missing.
    let n = s.skip_adv(m + 1);
    if s.tag(n) == Tag::To && matches!(s.tag(n + 1), Tag::Verb | Tag::Be) {
        if let Some(inner) = verb_group(s, n + 1) {
            if inner.main > m && (complete_without_object(s, &inner) || passive_complete(s, &inner)) {
                return true;
            }
        }
    }
    if !matches!(s.tag(m), Tag::Part | Tag::Past) || !(vg.a..m).any(|k| s.tag(k) == Tag::Be) {
        return false;
    }
    if s.is(
        m,
        &[
            "given",
            "sent",
            "told",
            "offered",
            "shown",
            "asked",
            "taught",
            "promised",
            "paid",
            "awarded",
            "granted",
            "denied",
            "allowed",
            "assigned",
            "lent",
            "handed",
            "charged",
            "owed",
            "called",
            "named",
            "considered",
            "made",
            "left",
            "brought",
            "provided",
        ],
    ) {
        return false;
    }
    let n = s.skip_adv(m + 1);
    if s.punct(n) {
        return true;
    }
    s.tag(n) == Tag::Prep
        && matches!(
            s.tag(n + 1),
            Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Adj | Tag::Pron
        )
        && !time_word(s, n + 1)
        && !np_core(s, n + 1).is_some_and(|(_, h)| s.is(h, TIME_NOUNS))
}

/// A verb almost always used without an object or a clause (WordNet's frames): "rose", "came",
/// "suffered" is not one.
fn intransitive_at(s: &S<'_>, i: usize) -> bool {
    s.word(i) && frames::of(s.w(i), None).is_some_and(|f| f.object <= 10 && f.alone >= 80 && f.clause <= 20)
}

/// A verb that WordNet's frames say is mostly used without an object ("rose", "depends",
/// "came"), followed by nothing that could leave a gap: the end of the clause, an adverb, or a
/// preposition with its own object ("…it did not account for the change", "prices rose in
/// 1980"). Such a clause after a noun is a new sentence, not a relative clause without "that"
/// (ADR-0050 §15). A preposition left without an object ("the survey the results came from")
/// is a gap.
pub(super) fn complete_without_object(s: &S<'_>, vg: &Vg) -> bool {
    let m = vg.main;
    if !s.word(m) || matches!(s.tag(m), Tag::Be | Tag::Have | Tag::Do | Tag::Modal) {
        return false;
    }
    let n = s.skip_adv(m + 1);
    let np_follows = |k: usize| {
        matches!(
            s.tag(k),
            Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Pron | Tag::Adj
        )
    };
    // ("worked on a few months earlier": a time phrase after the preposition leaves it stranded.)
    let time_after = |k: usize| {
        time_word(s, k)
            || np_core(s, k).is_some_and(|(_, h)| s.is(h, TIME_NOUNS))
            || (s.is(k, &["a"]) && s.is(k + 1, &["few", "couple"]))
    };
    if s.tag(n) == Tag::Prep && np_follows(n + 1) && !time_after(n + 1) {
        // "account for the change": a prepositional verb with its object.
        if frames::of(s.w(m), Some(s.w(n))).is_some() {
            return true;
        }
        return frames::of(s.w(m), None).is_some_and(|f| f.intransitive());
    }
    let ends = s.punct(n) || matches!(s.tag(n), Tag::Conj) || (n > m + 1 && s.tag(n - 1) == Tag::Adv);
    ends && frames::of(s.w(m), None).is_some_and(|f| f.intransitive() && f.clause <= 20)
}

/// A plainly finite verb later in the same stretch (before punctuation, a conjunction or a
/// subordinator): the clause before it was a relative clause inside the subject.
fn later_finite(s: &S<'_>, from: usize, b: usize) -> bool {
    for j in from..b.min(from + 14) {
        if s.punct(j) || matches!(s.tag(j), Tag::Conj | Tag::Sub | Tag::Wh) || s.is(j, &["that"]) {
            return false;
        }
        let plain = (finite_aux(s, j) && !s.is(j, &["'s", "\u{2019}s"]))
            || (s.tag(j) == Tag::VerbS && s.bits(j) & L::PLURAL == 0);
        if plain
            && j > 0
            && matches!(
                s.tag(j - 1),
                Tag::Noun | Tag::Plural | Tag::Proper | Tag::Adv | Tag::Pron | Tag::Num
            )
        {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Fragments and relative clauses

/// For a sentence opened by a phrase ("Including…", "Such as…", "Because of…", an -ing word): a
/// finite verb that is not the verb of a clause embedded in the phrase ("…about how many times
/// they have visited", "…, which ended the war"). Each subordinator, relative or question word
/// takes the next verb group as its own. Chunks before `from` (the opening words) are skipped.
/// With `strict`, a verb must be plainly finite.
pub(super) fn main_finite(s: &S<'_>, from: usize, strict: bool) -> bool {
    let mut owed = 0usize;
    let mut last = None;
    for c in chunks(s).into_iter().filter(|c| c.a >= from) {
        let k = last.replace(c.kind);
        let last = k;
        match c.kind {
            // ("if that claim were true": one clause, one verb owed)
            // ("how to interpret…" owes nothing)
            Kind::Sub | Kind::Rel
                if !matches!(last, Some(Kind::Sub | Kind::Rel)) && s.tag(c.b) != Tag::To =>
            {
                owed += 1
            }
            Kind::Vg if c.fin != Fin::No => {
                if owed > 0 {
                    owed -= 1;
                } else if !strict || c.fin == Fin::Yes {
                    return true;
                }
            }
            // (a subordinate clause's verb comes before its comma: "as slaves, the Spanish
            // rebuilt…")
            Kind::Comma => owed = 0,
            _ => {}
        }
    }
    false
}

/// For a subordinate clause opening the sentence ("Because the votes were counted…"), whether a
/// main clause follows it anywhere: a piece after a comma with a finite verb or an instruction
/// in it, or a subject with a finite verb right after the subordinate clause's own words (a
/// missing comma). Generous on purpose: a fragment is reported only when no main clause is
/// possible.
pub(super) fn main_after_sub(s: &S<'_>, a: usize) -> bool {
    let n = s.len();
    // "Unless otherwise noted all figures…", "When asked, …": a subordinator without a subject
    // of its own; any clause after it is the main clause.
    let r = s.skip_adv(a + 1);
    let c1 = (a + 2..n).find(|&j| s.tag(j) == Tag::Punct(','));
    let reduced = matches!(s.tag(r), Tag::Past | Tag::Part | Tag::Ing)
        || (s.tag(r) == Tag::Adj && matches!(s.tag(r + 1), Tag::Punct(_) | Tag::Prep | Tag::To));
    // ("While in general, …" too, but only after its comma: "While in general you should
    // write…" is the subordinate clause's own subject and verb.)
    let after_comma = |p: usize| s.tag(r) != Tag::Prep || c1.is_some_and(|c| p > c);
    if (reduced || s.tag(r) == Tag::Prep) && (r + 1..n).any(|p| after_comma(p) && any_clause(s, p)) {
        return true;
    }
    let stop = c1.unwrap_or(n);
    // The subordinate clause's own subject and verb, before the first comma.
    let own = (a + 1..stop).find_map(|j| {
        if contraction(s, j) {
            return Some(j);
        }
        let sj = subject(s, j)?;
        let vg = verb_group(s, s.skip_adv(sj.end))?;
        (vg.fin != Fin::No && vg.main < stop).then_some(vg.main)
    });
    // After each comma: a piece that does not open with a relative word, a subordinator or a
    // conjunction, with a verb that can be finite, or an instruction.
    let sep = |j: usize| matches!(s.tag(j), Tag::Punct(',' | '\u{2014}' | '\u{2013}'));
    let mut c = (a + 2..n).find(|&j| sep(j));
    // The piece before this comma was an aside inside the subordinate clause (", including…,",
    // ", who…,", ", with…,"): a verb opening this piece is the subordinate clause's own verb
    // ("While many historians, including several in the South, disagree…").
    let mut aside = false;
    // The piece before this comma had no verb (an item of a list).
    let mut list_before = c1.is_some_and(|c| !(a + 1..c).any(|j| s.tag(j).verbal()));
    while let Some(ci) = c {
        let next = (ci + 1..n).find(|&j| sep(j)).unwrap_or(n);
        let p = ci + 1;
        let opens_sub = matches!(s.tag(p), Tag::Conj | Tag::Sub | Tag::Wh)
            || (s.is(p, &["that", "which", "who"]) && s.tag(p) != Tag::Det);
        let continues_sub = aside && own.is_none();
        aside = matches!(s.tag(p), Tag::Prep | Tag::Ing)
            || s.is(
                p,
                &[
                    "including",
                    "such",
                    "especially",
                    "particularly",
                    "which",
                    "who",
                    "whom",
                    "whose",
                ],
            );
        // ", and" closing a list of noun phrases ("questions of freedom, equality, and justice
        // were central…"): the verb after it can be the main clause's.
        let list_end = s.tag(p) == Tag::Conj
            && !matches!(s.tag(p + 1), Tag::Sub | Tag::Wh)
            && list_before
            && maybe_finite_in(s, p, next);
        list_before = !(p..next).any(|j| s.tag(j).verbal() || s.tag(j) == Tag::Ing);
        if list_end {
            return true;
        }
        if !opens_sub && !continues_sub {
            let q = s.skip_adv(p);
            if imperative_like(s, q)
                || s.is(p, &["please", "be", "let", "do", "don't", "see", "note"])
                || (s.word(q) && s.bits(q) & L::VERB != 0 && s.punct(q + 1) && q + 2 >= next)
                // an instruction the tagger read as a noun: "If possible, avoid jargon.",
                // "When in doubt, leave it out."
                || (s.word(q)
                    && s.bits(q) & L::VERB != 0
                    && !matches!(s.tag(q), Tag::Det | Tag::Prep | Tag::Sub | Tag::Conj | Tag::Wh)
                    && (s.word(q + 1) || s.tag(q + 1) == Tag::Subj))
                || maybe_finite_in(s, p, next)
            {
                return true;
            }
            if (p..next).any(|j| {
                (s.word(j) && s.bits(j) & L::VERB_S != 0 && matches!(s.tag(j + 1), Tag::Det | Tag::Poss))
                    || contraction(s, j)
                    || (s.tag(j) == Tag::Subj
                        && s.word(s.skip_adv(j + 1))
                        && s.bits(s.skip_adv(j + 1)) & L::VERBAL != 0)
                    || plain_finite(s, j)
                    || (matches!(s.tag(j), Tag::Past | Tag::VerbS)
                        && !(j > p && s.is(j - 1, &["which", "who", "that"])))
                    || (s.word(j)
                        && (j > p || s.tag(ci) != Tag::Punct(','))
                        && s.bits(j) & (L::VERB_S | L::PAST | L::VERB) != 0
                        && (matches!(
                            s.tag(s.skip_back(j)),
                            Tag::Subj | Tag::Plural | Tag::Noun | Tag::Proper
                        ) || s.is(
                            s.skip_back(j),
                            &[
                                "most", "many", "some", "all", "both", "several", "few", "others", "these",
                                "those",
                            ],
                        ))
                        && !matches!(s.tag(j), Tag::Plural | Tag::Noun | Tag::Adj)
                        && !(j > p && s.is(s.skip_back(j), &["which", "who", "that"])))
            }) {
                return true;
            }
        }
        c = (next < n).then_some(next);
    }
    let Some(v) = own else {
        // No clause of its own and nothing after a comma: "When that was over.", "When asked."
        return false;
    };
    // An inverted main clause: "Only when the data are normal can we use this test."
    if (v + 1..stop).any(|p| {
        matches!(s.tag(p), Tag::Modal | Tag::Be | Tag::Have | Tag::Do)
            && matches!(s.tag(p + 1), Tag::Subj | Tag::There)
            && !s.is(p, &["to"])
    }) {
        return true;
    }
    // No comma: a clause right after the subordinate clause's own words.
    for p in v + 1..stop {
        let prev = s.tag(p - 1);
        let ends = matches!(
            prev,
            Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Pron | Tag::Adv | Tag::Past | Tag::Part
        ) || (prev == Tag::Adj && p >= 2 && matches!(s.tag(p - 2), Tag::Be | Tag::Adv))
            || s.is(
                p - 1,
                &[
                    "more", "less", "most", "much", "well", "down", "up", "out", "off", "over", "back",
                    "away", "on",
                ],
            );
        // (Not inside a compound noun: "the response rate was high".)
        let compound = matches!(prev, Tag::Noun | Tag::Proper) && matches!(s.tag(p), Tag::Noun | Tag::Plural);
        // "If all else fails just take the commas out…": an instruction after a missing comma.
        if matches!(
            prev,
            Tag::Adv | Tag::VerbS | Tag::Past | Tag::Noun | Tag::Plural | Tag::Pron
        ) && s.tag(p) == Tag::Verb
            && matches!(s.tag(p + 1), Tag::Det | Tag::Poss | Tag::Pron)
        {
            return true;
        }
        if !ends
            || compound
            || s.is(p - 1, RELATIVE_NOUNS)
            || s.is(p - 1, COMPLEMENT)
            || s.is(p - 1, COMPLEMENT_ADJ)
            || s.is(p - 1, COMPLEMENT_ADJ_ANY)
            || s.is(p - 1, REPORTING)
        {
            continue;
        }
        // Right after a verb, a noun phrase is its object unless the next verb is plainly finite
        // or the new subject a pronoun: "…supported the ideas presented in…" is one clause;
        // "When Coolidge left office the economy collapsed" is two.
        let q = if s.is(p, LINKING) { s.skip_adv(p + 1) } else { p };
        let after_verb = matches!(prev, Tag::Past | Tag::Part);
        if subject(s, q).is_some_and(|sj| {
            verb_group(s, s.skip_adv(sj.end)).is_some_and(|vg| {
                vg.fin == Fin::Yes || vg.fin == Fin::Maybe && (!after_verb || s.tag(q) == Tag::Subj)
            })
        }) || (s.tag(q) == Tag::There && finite_aux(s, s.skip_adv(q + 1)))
        {
            return true;
        }
    }
    false
}

/// A word in `p..next` that the lexicon allows as a finite verb (an -s form or a past), after a
/// word that can end a subject ("the standard deviation of the mean decreases", "some found
/// work"), whatever the tagger chose for it: a fragment is reported only when no main clause is
/// possible (ADR-0050 §15).
fn maybe_finite_in(s: &S<'_>, p: usize, next: usize) -> bool {
    (p + 1..next.min(s.len())).any(|j| {
        let prev = s.skip_back(j);
        s.word(j)
            && (s.bits(j) & (L::VERB_S | L::PAST) != 0
                || past_like_base(s, j)
                || finite_aux(s, j)
                || crate::lexicon::irregular(s.w(j)).is_some_and(|(_, past, _)| *past == s.w(j)))
            && prev >= p
            && !s.is(prev, &["which", "who", "whom", "that", "to", "whose"])
            && (matches!(
                s.tag(prev),
                Tag::Noun | Tag::Plural | Tag::Proper | Tag::Subj | Tag::Pron | Tag::Num
            ) || (s.tag(prev) == Tag::Adj
                && s.bits(prev) & L::NOMINAL != 0
                && s.tag(prev - 1) == Tag::Det)
                || s.is(
                    prev,
                    &[
                        "some", "many", "most", "all", "both", "several", "few", "others", "these", "those",
                        "each", "one", "this",
                    ],
                ))
    })
}

fn any_clause(s: &S<'_>, p: usize) -> bool {
    let q = if s.is(p, LINKING) { s.skip_adv(p + 1) } else { p };
    subject(s, q).is_some_and(|sj| verb_group(s, s.skip_adv(sj.end)).is_some_and(|vg| vg.fin != Fin::No))
        || (s.tag(q) == Tag::There && finite_aux(s, s.skip_adv(q + 1)))
}

fn imperative_like(s: &S<'_>, p: usize) -> bool {
    s.word(p)
        && s.bits(p) & L::VERB != 0
        && matches!(
            s.tag(p + 1),
            Tag::Det | Tag::Poss | Tag::Pron | Tag::Num | Tag::Adj | Tag::Prep | Tag::Adv
        )
}

/// After a noun phrase ending at `e`, a relative clause ("that the committee reviewed", "who
/// attended the lecture", "in which the United States took a leading role", or one without a
/// relative word: "a person with a broken leg wears a cast"), then the sentence's own verb:
/// returns that verb's index.
pub(super) fn verb_after_relative(s: &S<'_>, e: usize) -> Option<usize> {
    let n = s.len();
    let mut j = e;
    let mut zero = false;
    if s.is(j, &["that", "which", "who", "whom", "whose"]) {
        j += 1;
        if s.is(j - 1, &["whose"]) {
            let (e2, _) = np_core(s, j)?;
            j = e2;
        }
    } else if s.tag(j) == Tag::Prep && s.is(j + 1, &["which", "whom"]) {
        j += 2;
    } else if matches!(s.tag(j), Tag::Det | Tag::Poss | Tag::Subj) {
        zero = true;
    } else {
        return None;
    }
    // Its own subject (object relatives) or straight its verb (subject relatives).
    let vstart = if let Some(vg) =
        verb_group(s, s.skip_adv(j)).filter(|vg| vg.fin == Fin::Yes || vg.fin == Fin::Maybe && !zero)
    {
        if zero {
            return None;
        }
        vg
    } else {
        let sj = subject(s, j)?;
        if sj.long && zero {
            // "a person with a broken leg": allowed, the verb must still be plainly finite
        }
        let vg = verb_group(s, s.skip_adv(sj.end))?;
        if vg.fin == Fin::No || (zero && vg.fin != Fin::Yes && !confirmed(s, &sj, &vg)) {
            return None;
        }
        vg
    };
    if s.is(vstart.main, COMPLEMENT) || s.is(vstart.main, REPORTING) {
        return None;
    }
    // Skip the relative clause's object and phrases up to the next plainly finite verb.
    let mut k = vstart.end;
    let limit = (k + 12).min(n);
    while k < limit {
        if s.punct(k) || matches!(s.tag(k), Tag::Conj | Tag::Sub | Tag::Wh) || s.is(k, &["that"]) {
            return None;
        }
        let plain = finite_aux(s, k) && !s.is(k, &["'s", "\u{2019}s"])
            || (s.tag(k) == Tag::VerbS && s.bits(k) & L::PLURAL == 0);
        if plain {
            return (k > vstart.end || !zero).then_some(k);
        }
        if matches!(s.tag(k), Tag::Past | Tag::Verb) && s.bits(k) & L::NOMINAL == 0 {
            // another lexical verb: we cannot tell which clause it belongs to
            return None;
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagger;
    use crate::text::Text;

    thread_local! {
        /// Why `fused_join` declined at each place (for `debug`).
        pub(super) static WHY: std::cell::RefCell<Vec<(usize, &'static str)>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn with<R>(text: &str, f: impl FnOnce(&S<'_>) -> R) -> R {
        let t = Text::new(text);
        let tags = tagger::tag(&t);
        let all = super::super::sentences(&t, &tags);
        let v = view(&all[0]);
        f(&v)
    }

    fn joined(text: &str) -> Vec<String> {
        with(text, |s| {
            joins(s)
                .iter()
                .map(|j| match j.at {
                    At::Comma(c) => format!(", {}", s.surface(c + 1)),
                    At::Fused(p) => format!("{} {}", s.surface(p - 1), s.surface(p)),
                })
                .collect()
        })
    }

    #[test]
    fn chunks_find_noun_phrases_and_verb_groups() {
        with("The new rules have not been tested by the committee.", |s| {
            let c = chunks(s);
            let kinds: Vec<Kind> = c.iter().map(|c| c.kind).collect();
            assert_eq!(kinds, vec![Kind::Np, Kind::Vg, Kind::Prep, Kind::Np, Kind::Other]);
            assert_eq!(c[1].fin, Fin::Yes);
            assert_eq!(s.w(c[1].head), "tested");
        });
        with("They can't agree.", |s| {
            let c = chunks(s);
            assert_eq!(c[1].kind, Kind::Vg);
            assert_eq!(c[1].fin, Fin::Yes);
        });
    }

    #[test]
    fn comma_splices_and_fused_sentences() {
        assert_eq!(
            joined("The results were clear, the hypothesis was supported."),
            vec![", the"]
        );
        assert_eq!(
            joined("The results were clear the hypothesis was supported."),
            vec!["clear the"]
        );
        assert_eq!(
            joined("Roosevelt was uneasy about the high spending he cut spending on relief programs."),
            vec!["spending he"]
        );
        assert_eq!(
            joined("The data were collected in 2019, however, the analysis was delayed."),
            vec![", however"]
        );
    }

    #[test]
    fn what_is_not_a_join() {
        for ok in [
            "The results were clear, and the hypothesis was supported.",
            "Because the results were clear, the hypothesis was supported.",
            "The evidence they found was weak and the study was repeated.",
            "We came, we saw, and we left.",
            "The study, which was funded by the council, was repeated in 2020.",
            "The researchers argued, however, that the effect was small.",
            "He said that if taxes rose, growth would fall.",
            "The committee reviewed the change they sought.",
            "The group met (as it had, the year before) in the same hall.",
            "She wrote “the war was over, the troops were home” in her diary.",
            "The more students read, the more they learn.",
            "The students told the teacher they were ready for the test.",
            "The method was so simple the students could use it at home.",
            "This is the way they work in most large companies today.",
        ] {
            assert!(joined(ok).is_empty(), "{ok}: {:?}", joined(ok));
        }
    }

    /// Run-ons found since the tagger and parser slice of ADR-0050 §17 (sentences written for
    /// these tests).
    #[test]
    fn run_ons_at_linking_words_openers_and_names() {
        let cases = [
            // a linking adverb with its comma, no comma before it
            ("The survey closed in March however, the results were never published.", "March however"),
            ("The council approved the plan instead, during the next session, the mayor vetoed the budget.", "plan instead"),
            ("The sample was very small therefore, if the effect is real, we need more data.", "small therefore"),
            // an opening phrase of the second sentence
            ("The archive opened to the public a year later, the first visitors arrived.", "public a|, the"),
            ("The committee rejected the proposal in the first meeting, the members wanted more evidence.", "proposal in"),
            ("The settlers built a fort near the river hoping for protection, they stayed for two years.", "river hoping"),
            ("Attendance fell in the spring unexpectedly, the students stayed at home.", "spring unexpectedly"),
            // a second clause with nothing missing after a noun
            ("The protesters marched to the city hall the leaders were arrested.", "hall the"),
            ("The fire spread across the valley the residents were in danger.", "valley the"),
            ("The factory closed in the winter many continued to work at home.", "winter many"),
            // names at the join
            ("The army crossed the river Georgians were on high alert.", "river Georgians"),
            ("The colonists won their freedom george Washington and others took up their cause.", "freedom george"),
            ("Signals were sent from inside the Nixon camp this was a serious offense.", "camp this"),
            ("Her mother opened a small shop for her children Dolores, meanwhile, excelled in school.", "children Dolores"),
            // instructions
            ("Test the claim at the 5 percent level assume that the times are normal.", "level assume"),
            ("Test the claim at the 5 percent level, assume that the times are normal.", ", assume"),
            // main clauses the parser used to miss
            ("As a result, the owner trained every worker the project became a success.", "worker the"),
            ("We trained everyone in clear writing, now the project continues with the letters.", ", now"),
        ];
        for (text, want) in cases {
            let got = joined(text);
            assert!(
                got.iter().any(|g| want.split('|').any(|w| w == g)),
                "{text}: {got:?}"
            );
        }
    }

    /// Must-not-flag sentences for each new path (ADR-0050 §17).
    #[test]
    fn new_paths_leave_correct_sentences_alone() {
        for ok in [
            "It was, however, too late to change the plan.",
            "The plan worked well however you measured it.",
            "They chose the train instead, which was cheaper.",
            "The results were weak however, because the sample was small.",
            "The treaty was signed in 1783, the year the war ended.",
            "He returned to the city a year later, tired and poor.",
            "The data were collected in the field, analysed in the lab and published in 2020.",
            "The book the students were given was long.",
            "The house the family was living in was sold.",
            "The problems many encountered were serious.",
            "The war Americans fought was long.",
            "Use this lesson to have students analyze the speech.",
            "Suppose five customers pool their money.",
            "Help the emergency personnel find the fire.",
            "Let the students choose a topic for the essay.",
            "The Marquis de Lafayette fought alongside the army.",
            "A Type I error occurs when the null hypothesis is rejected.",
            "It ended when soldiers commanded by World War I officers set fire to the camp.",
            "Today, I'm proud to say, the program is the largest of its kind.",
            "The same day the bill was signed, the senator left for Kentucky.",
            "Data are collected at that point in the study.",
            "The money went to the poor whereby the city hoped to reduce crime.",
            "France had helped, and the 1778 Treaty of Alliance was still in effect.",
            "When the war ended, many went home.",
            "The cotton gin also helped the planters.",
            "Now that you have read the pointers, it is time to write.",
            "But the point is, as soon as people understand the rules, everybody will write better.",
            "The results were as good as possible, given the small sample.",
            "Christianity had been in decline since the last of the twelve apostles had died.",
            "The 1930s was not only a time of downturns resulting from the depression, it was also a time of drought.",
            "The plant concentrated every step at one location, an organizational method called vertical integration.",
        ] {
            assert!(joined(ok).is_empty(), "{ok}: {:?}", joined(ok));
        }
    }

    #[test]
    fn subject_verb_across_relative_clauses() {
        with("The studies that the committee reviewed was flawed.", |s| {
            assert_eq!(
                verb_after_relative(s, 2).map(|v| s.w(v).to_string()),
                Some("was".into())
            );
        });
        with("The students who attended the lecture was late.", |s| {
            assert_eq!(
                verb_after_relative(s, 2).map(|v| s.w(v).to_string()),
                Some("was".into())
            );
        });
        with("The students who said the lecture was long left early.", |s| {
            assert_eq!(verb_after_relative(s, 2), None);
        });
    }

    #[test]
    fn fragments_need_a_main_clause() {
        with("Because the votes were counted twice.", |s| {
            assert!(!main_after_sub(s, 0))
        });
        with(
            "Because the votes were counted twice, the result was delayed.",
            |s| assert!(main_after_sub(s, 0)),
        );
        with("When Coolidge left office the economy collapsed.", |s| {
            assert!(main_after_sub(s, 0))
        });
        with("If you need help, call the office.", |s| {
            assert!(main_after_sub(s, 0))
        });
    }

    /// `FOLIO_CLAUSE_DEBUG=<file> cargo test -p prose --lib clause::tests::debug -- --ignored
    /// --nocapture`: tags, chunks and joins for each line of the file, and why each place was
    /// not a join ("why: <position>:<reason>", with MAIN/MAINV where a main clause starts and
    /// has its verb).
    #[test]
    #[ignore]
    fn debug() {
        let Ok(path) = std::env::var("FOLIO_CLAUSE_DEBUG") else {
            return;
        };
        for line in std::fs::read_to_string(path).unwrap_or_default().lines() {
            if line.trim().is_empty() {
                continue;
            }
            with(line, |s| {
                let tags: Vec<String> = (0..s.len())
                    .map(|i| format!("{}/{:?}", s.surface(i), s.tag(i)))
                    .collect();
                eprintln!("\n{line}\n  {}", tags.join(" "));
                let ch: Vec<String> = chunks(s)
                    .iter()
                    .map(|c| {
                        format!(
                            "[{:?}{} {}]",
                            c.kind,
                            if c.fin == Fin::No {
                                ""
                            } else if c.fin == Fin::Yes {
                                "+"
                            } else {
                                "?"
                            },
                            (c.a..c.b).map(|i| s.surface(i)).collect::<Vec<_>>().join(" ")
                        )
                    })
                    .collect();
                eprintln!("  {}", ch.join(" "));
                let ics: Vec<String> = (0..s.len())
                    .filter_map(|p| {
                        ic_at(s, p)
                            .filter(|ic| ic.a == p)
                            .map(|ic| format!("{}..{}", s.surface(p), s.surface(ic.vg.main)))
                    })
                    .collect();
                eprintln!("  ic: {}", ics.join(", "));
                WHY.with(|w| w.borrow_mut().clear());
                let _ = joins(s);
                let why: Vec<String> =
                    WHY.with(|w| w.borrow().iter().map(|(p, r)| format!("{p}:{r}")).collect());
                eprintln!("  why: {}", why.join(" "));
                eprintln!("  joins: {:?}", joined(line));
                eprintln!("  main after sub: {}", main_after_sub(s, first_word(s)));
            });
        }
    }
}
