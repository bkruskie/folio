//! A small rule-and-lexicon part-of-speech tagger. Closed-class words (determiners, pronouns,
//! auxiliaries, prepositions…) come from lists here; open-class words get their possible parts of
//! speech from the lexicon (WordNet + SCOWL word forms), then the context picks one: after a
//! determiner a noun, after a modal a verb, after "has" a participle, and so on. Deterministic and
//! fast (one pass, no model). It only needs to be good enough for conservative grammar rules:
//! every rule that uses it also checks the words themselves.

use crate::lexicon::{self, tag as L};
use crate::text::{Text, Tk};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// a, an, the, this, that, these, those, each, every, some, any, no…
    Det,
    /// my, your, his, her, its, our, their, whose
    Poss,
    /// he, she, it, they, we, I, you (as subjects)
    Subj,
    /// me, him, us, them, and other pronouns (someone, everything…)
    Pron,
    Modal,
    Be,
    Have,
    Do,
    /// "not", "n't", "never"
    Neg,
    To,
    Prep,
    /// and, or, but, nor, yet
    Conj,
    /// because, although, if, when, while…
    Sub,
    /// who, which, what, whom, where, how, why
    Wh,
    /// existential "there"
    There,
    Noun,
    Plural,
    Proper,
    Verb,
    VerbS,
    Past,
    Part,
    Ing,
    Adj,
    Adv,
    Num,
    Punct(char),
    /// citation, footnote, link, anything else
    Other,
}

impl Tag {
    pub fn nominal(self) -> bool {
        matches!(self, Tag::Noun | Tag::Plural | Tag::Proper)
    }
    /// A verb form, finite or not ("-ing" forms excluded).
    pub fn verbal(self) -> bool {
        matches!(
            self,
            Tag::Be | Tag::Have | Tag::Do | Tag::Modal | Tag::VerbS | Tag::Past | Tag::Verb | Tag::Part
        )
    }
}

/// A word's tag and what the lexicon allowed for it.
#[derive(Debug, Clone, Copy)]
pub struct Tagged {
    pub tag: Tag,
    /// Lexicon bits (0 for closed-class words and unknown words).
    pub bits: u16,
}

pub const DETS: &[&str] = &[
    "a", "an", "the", "this", "these", "those", "each", "every", "some", "any", "no", "another", "either",
    "neither", "both", "all", "many", "much", "few", "several", "most", "such", "fewer", "less", "more",
    "enough", "various", "numerous", "certain", "own", "other",
];
const POSS: &[&str] = &["my", "your", "his", "its", "our", "their", "whose"];
const SUBJ: &[&str] = &["i", "he", "she", "it", "we", "they", "you"];
const PRON: &[&str] = &[
    "me",
    "him",
    "us",
    "them",
    "her",
    "myself",
    "yourself",
    "himself",
    "herself",
    "itself",
    "ourselves",
    "themselves",
    "someone",
    "somebody",
    "something",
    "anyone",
    "anybody",
    "anything",
    "everyone",
    "everybody",
    "everything",
    "nobody",
    "nothing",
    "none",
    "one",
    "ones",
    "mine",
    "yours",
    "hers",
    "ours",
    "theirs",
    "whoever",
    "whatever",
];
const MODALS: &[&str] = &[
    "can",
    "could",
    "may",
    "might",
    "must",
    "shall",
    "should",
    "will",
    "would",
    "cannot",
    "can't",
    "couldn't",
    "won't",
    "wouldn't",
    "shouldn't",
    "mustn't",
    "mightn't",
];
const BE: &[&str] = &[
    "be", "am", "is", "are", "was", "were", "been", "being", "isn't", "aren't", "wasn't", "weren't", "'s",
];
const HAVE: &[&str] = &["have", "has", "had", "having", "hasn't", "haven't", "hadn't"];
const DO: &[&str] = &["do", "does", "did", "don't", "doesn't", "didn't"];
const NEG: &[&str] = &["not", "never", "n't"];
pub const PREPS: &[&str] = &[
    "of",
    "in",
    "on",
    "at",
    "by",
    "for",
    "with",
    "from",
    "into",
    "onto",
    "about",
    "over",
    "under",
    "between",
    "among",
    "amongst",
    "amid",
    "amidst",
    "through",
    "during",
    "after",
    "before",
    "against",
    "without",
    "within",
    "across",
    "towards",
    "toward",
    "around",
    "behind",
    "beyond",
    "despite",
    "upon",
    "via",
    "per",
    "like",
    "unlike",
    "near",
    "along",
    "above",
    "below",
    "beside",
    "besides",
    "throughout",
    "inside",
    "outside",
    "except",
    "regarding",
    "concerning",
    "including",
    "following",
    "than",
    "versus",
    "vs",
    "until",
    "till",
    "since",
    "off",
    "out",
    "up",
    "down",
];
const CONJ: &[&str] = &["and", "or", "but", "nor", "yet", "so"];
pub const SUBS: &[&str] = &[
    "because", "although", "though", "if", "when", "whenever", "while", "whilst", "whereas", "unless",
    "once", "whether", "where", "wherever", "as", "that",
];
const WH: &[&str] = &["who", "whom", "which", "what", "why", "how"];
const ADVS: &[&str] = &[
    "also",
    "then",
    "therefore",
    "however",
    "thus",
    "hence",
    "still",
    "already",
    "always",
    "often",
    "only",
    "even",
    "just",
    "very",
    "too",
    "quite",
    "rather",
    "almost",
    "now",
    "here",
    "later",
    "soon",
    "again",
    "perhaps",
    "instead",
    "else",
    "first",
    "further",
    "furthermore",
    "moreover",
    "indeed",
    "nevertheless",
    "nonetheless",
    "meanwhile",
    "afterwards",
    "sometimes",
    "usually",
    "generally",
    "largely",
    "mostly",
    "hardly",
    "barely",
    "scarcely",
    "well",
    "so",
    "far",
    "once",
    "twice",
    "ever",
    "yet",
    "together",
    "away",
    "back",
    "ago",
    "otherwise",
    "therein",
    "thereby",
    "arguably",
    "possibly",
    "probably",
];
const NUMS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    "twenty", "thirty", "forty", "fifty", "hundred", "thousand", "million", "billion", "dozen",
];

pub fn closed(lw: &str) -> Option<Tag> {
    let lw = lw.replace('\u{2019}', "'");
    let s = lw.as_str();
    Some(if s == "to" {
        Tag::To
    } else if s == "there" {
        Tag::There
    } else if MODALS.contains(&s) {
        Tag::Modal
    } else if BE.contains(&s) {
        Tag::Be
    } else if HAVE.contains(&s) {
        Tag::Have
    } else if DO.contains(&s) {
        Tag::Do
    } else if NEG.contains(&s) {
        Tag::Neg
    } else if SUBJ.contains(&s) {
        Tag::Subj
    } else if POSS.contains(&s) || s == "her" {
        Tag::Poss
    } else if DETS.contains(&s) {
        Tag::Det
    } else if PRON.contains(&s) {
        Tag::Pron
    } else if CONJ.contains(&s) {
        Tag::Conj
    } else if WH.contains(&s) {
        Tag::Wh
    } else if SUBS.contains(&s) {
        Tag::Sub
    } else if PREPS.contains(&s) {
        Tag::Prep
    } else if ADVS.contains(&s) {
        Tag::Adv
    } else if NUMS.contains(&s) {
        Tag::Num
    } else {
        return None;
    })
}

/// Tag every token of the passage (non-word tokens get `Punct`/`Num`/`Other`).
/// Parts of speech of an inflected form from its stem: "-s"/"-es"/"-ies" (plural of a noun, -s
/// form of a verb), "-ed"/"-d"/"-ied" (past and participle), "-ing".
fn inflected_bits(lex: &lexicon::Lexicon, lw: &str) -> u16 {
    let stem_bits = |stem: &str| lex.bits_lower(stem);
    let mut out = 0;
    let s_stems: Vec<String> = [
        lw.strip_suffix("ies").map(|x| format!("{x}y")),
        lw.strip_suffix("es").map(str::to_string),
        lw.strip_suffix('s').map(str::to_string),
    ]
    .into_iter()
    .flatten()
    .collect();
    for st in &s_stems {
        let b = stem_bits(st);
        if b & L::NOUN != 0 {
            out |= L::PLURAL;
        }
        if b & L::VERB != 0 {
            out |= L::VERB_S;
        }
    }
    let mut ed_stems: Vec<String> = [
        lw.strip_suffix("ied").map(|x| format!("{x}y")),
        lw.strip_suffix("ed").map(str::to_string),
        lw.strip_suffix('d').map(str::to_string),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(x) = lw.strip_suffix("ed") {
        let c: Vec<char> = x.chars().collect();
        if c.len() >= 2 && c[c.len() - 1] == c[c.len() - 2] {
            ed_stems.push(c[..c.len() - 1].iter().collect());
        }
    }
    if ed_stems.iter().any(|st| stem_bits(st) & L::VERB != 0) {
        out |= L::PAST | L::PART;
    }
    if let Some(x) = lw.strip_suffix("ing") {
        let c: Vec<char> = x.chars().collect();
        let mut st = vec![x.to_string(), format!("{x}e")];
        if c.len() >= 2 && c[c.len() - 1] == c[c.len() - 2] {
            st.push(c[..c.len() - 1].iter().collect());
        }
        if st.iter().any(|t| stem_bits(t) & L::VERB != 0) {
            out |= L::ING;
        }
    }
    out
}

/// An "-ing" word whose stem is a verb ("running", "making", "evening"), not "king" or "thing".
fn ing_of_verb(lex: &lexicon::Lexicon, lw: &str) -> bool {
    let Some(x) = lw.strip_suffix("ing") else {
        return false;
    };
    let c: Vec<char> = x.chars().collect();
    let mut st = vec![x.to_string(), format!("{x}e")];
    if c.len() >= 2 && c[c.len() - 1] == c[c.len() - 2] {
        st.push(c[..c.len() - 1].iter().collect());
    }
    x.chars().count() >= 2 && st.iter().any(|t| lex.bits_lower(t) & L::VERB != 0)
}

/// A participle of an irregular verb ("run", "come", "become", "put").
fn irregular_participle(lw: &str) -> bool {
    lexicon::IRREGULAR
        .iter()
        .any(|(_, _, pp)| pp.split('|').any(|a| a == lw))
}

/// A past form of an irregular verb that is never its participle ("went", "came", "took";
/// not "found", "made", "had").
fn past_only_irregular(lw: &str) -> bool {
    let alts = |x: &str| x.split('|').any(|a| a == lw);
    lexicon::IRREGULAR.iter().any(|(_, p, _)| alts(p))
        && !lexicon::IRREGULAR.iter().any(|(_, _, pp)| alts(pp))
}

pub fn tag(t: &Text) -> Vec<Tagged> {
    let lex = lexicon::get();
    let n = t.toks.len();
    let mut out: Vec<Tagged> = Vec::with_capacity(n);
    // First pass: closed classes and lexicon bits.
    for (i, k) in t.toks.iter().enumerate() {
        let tg = match k.kind {
            Tk::Word => {
                let lw = t.tok_lower(i);
                // "in May it…": a month, not a modal, inside a sentence.
                if lw == "may" && t.tok_str(i) == "May" && !t.sentences.iter().any(|s| s.t0 == i) {
                    out.push(Tagged {
                        tag: Tag::Proper,
                        bits: 0,
                    });
                    continue;
                }
                // "the Marquis de Lafayette", "Ludwig van Beethoven": a name particle between
                // two capitalised words.
                if matches!(
                    t.tok_str(i).as_str(),
                    "de" | "van"
                        | "von"
                        | "da"
                        | "du"
                        | "di"
                        | "del"
                        | "della"
                        | "der"
                        | "den"
                        | "la"
                        | "le"
                        | "ibn"
                        | "bin"
                        | "al"
                ) && i >= 2
                    && i + 2 < t.toks.len()
                    && t.toks[i - 2].kind == Tk::Word
                    && t.toks[i + 2].kind == Tk::Word
                    && t.tok_str(i - 2).chars().next().is_some_and(char::is_uppercase)
                    && t.tok_str(i + 2).chars().next().is_some_and(char::is_uppercase)
                {
                    out.push(Tagged {
                        tag: Tag::Proper,
                        bits: 0,
                    });
                    continue;
                }
                // "a Type I error", "World War I": "I" right after a capitalised name inside a
                // sentence is a numeral.
                if t.tok_str(i) == "I" && !t.sentences.iter().any(|s| s.t0 == i) && i >= 2 {
                    let j = i - 2;
                    let pw = t.tok_str(j);
                    if t.toks[i - 1].kind == Tk::Space
                        && t.toks[j].kind == Tk::Word
                        && pw.chars().next().is_some_and(char::is_uppercase)
                        && !t.sentences.iter().any(|s| s.t0 == j)
                        && closed(&pw.to_lowercase()).is_none()
                    {
                        out.push(Tagged {
                            tag: Tag::Proper,
                            bits: 0,
                        });
                        continue;
                    }
                }
                if let Some(c) = closed(&lw) {
                    // "that" before a noun is a determiner; otherwise a conjunction.
                    Tagged { tag: c, bits: 0 }
                } else {
                    // (A word written in lower case does not take the parts of speech of an
                    // acronym: "this led to" is not "LED".)
                    let mut bits = if t.tok_str(i) == lw && lex.exact(&lw).is_some() {
                        lex.bits_lower_word(&lw)
                    } else {
                        lex.bits_lower(&lw)
                    };
                    // A known form the word list gives no part of speech ("concerns",
                    // "activities", "associations"): from its stem.
                    if bits & !(L::US | L::UK | L::RARE) == 0 && lex.lookup(&lw).is_some() {
                        bits |= inflected_bits(lex, &lw);
                    }
                    // "matters", "programs": a plural whose stem is also a verb is also that
                    // verb's -s form (the word list marks some only as plurals).
                    if bits & L::PLURAL != 0 && bits & L::VERB_S == 0 && lw.ends_with('s') {
                        let stem = if let Some(x) = lw.strip_suffix("ies") {
                            format!("{x}y")
                        } else if lw.ends_with("ches")
                            || lw.ends_with("shes")
                            || lw.ends_with("sses")
                            || lw.ends_with("xes")
                        {
                            lw[..lw.len() - 2].to_string()
                        } else {
                            lw[..lw.len() - 1].to_string()
                        };
                        if lex.bits_lower(&stem) & L::VERB != 0 {
                            bits |= L::VERB_S;
                        }
                    }
                    // "won their freedom john Quincy Adams…": a name typed in lower case (the word
                    // list knows it only with a capital).
                    let surface = t.tok_str(i);
                    if surface == lw
                        && lw.chars().count() >= 4
                        && lex.exact(&lw).is_none()
                        && lex.capitalised(&lw).is_some()
                        && bits != 0
                    {
                        out.push(Tagged {
                            tag: Tag::Proper,
                            bits,
                        });
                        continue;
                    }
                    // "king", "thing", "morning": an -ing noun whose stem is no verb is not an
                    // -ing form.
                    if bits & L::ING != 0 && bits & L::NOMINAL != 0 && !ing_of_verb(lex, &lw) {
                        bits &= !L::ING;
                    }
                    // "was run by", "has come": an irregular participle the word list may not mark.
                    if bits & L::VERB != 0 && irregular_participle(&lw) {
                        bits |= L::PART;
                    }
                    // "spread", "cut", "set": a base form that is also its own past.
                    if bits & L::VERB != 0
                        && lexicon::IRREGULAR
                            .iter()
                            .any(|(b, p, _)| *b == lw && p.split('|').any(|a| a == lw))
                    {
                        bits |= L::PAST;
                    }
                    // "went", "came", "took": a past that is never the participle.
                    if bits & L::PART != 0 && past_only_irregular(&lw) {
                        bits &= !L::PART;
                    }
                    Tagged {
                        tag: Tag::Other,
                        bits,
                    }
                }
            }
            Tk::Number => Tagged {
                tag: Tag::Num,
                bits: 0,
            },
            Tk::Punct(c) => Tagged {
                tag: Tag::Punct(c),
                bits: 0,
            },
            _ => Tagged {
                tag: Tag::Other,
                bits: 0,
            },
        };
        out.push(tg);
    }
    // Second pass: open-class words, left to right with the previous solid tag.
    let solid: Vec<usize> = (0..n)
        .filter(|&i| !matches!(t.toks[i].kind, Tk::Space | Tk::Break))
        .collect();
    let starts: Vec<usize> = t.sentences.iter().map(|s| s.t0).collect();
    // "One matter…", "one school": "one" before a noun is a number, not a pronoun.
    for (si, &i) in solid.iter().enumerate() {
        if t.toks[i].kind == Tk::Word && t.tok_lower(i) == "one" {
            if let Some(&j) = solid.get(si + 1) {
                if t.toks[j].kind == Tk::Word && out[j].tag == Tag::Other && out[j].bits & L::NOMINAL != 0 {
                    out[i].tag = Tag::Num;
                }
            }
        }
    }
    for (si, &i) in solid.iter().enumerate() {
        if t.toks[i].kind != Tk::Word || out[i].tag != Tag::Other {
            continue;
        }
        let sentence_start = starts.contains(&i)
            || si == 0
            || matches!(out[solid[si - 1]].tag, Tag::Punct('"' | '\u{201C}' | '(' | '['))
                && (si < 2 || starts.contains(&solid[si - 1]));
        // A bracketed aside is looked through: "The consumer price index (CPI) measures…".
        let mut back = si;
        if si > 0 && out[solid[si - 1]].tag == Tag::Punct(')') {
            let mut depth = 0usize;
            let mut j = si;
            while j > 0 {
                j -= 1;
                match out[solid[j]].tag {
                    Tag::Punct(')') => depth += 1,
                    Tag::Punct('(') => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                if starts.contains(&solid[j]) {
                    break;
                }
            }
            if depth == 0 && j > 0 && j + 12 >= si {
                back = j;
            }
        }
        let mut prev = if back > 0 {
            out[solid[back - 1]].tag
        } else {
            Tag::Punct('.')
        };
        let mut prev2 = if back > 1 {
            out[solid[back - 2]].tag
        } else {
            Tag::Punct('.')
        };
        // A full stop inside a sentence ("et al.", "e.g.") does not end anything.
        if prev == Tag::Punct('.') && !sentence_start && si > 1 {
            prev = prev2;
            prev2 = if si > 2 {
                out[solid[si - 3]].tag
            } else {
                Tag::Punct('.')
            };
        }
        let next_bits = solid.get(si + 1).map(|&j| out[j]).map(|x| (x.tag, x.bits));
        let next2 = solid.get(si + 2).map(|&j| out[j]).map(|x| (x.tag, x.bits));
        let word = t.tok_str(i);
        let lw = t.tok_lower(i);
        if matches!(lw.as_str(), "et" | "al") {
            out[i].tag = Tag::Proper;
            continue;
        }
        let ctx = Ctx {
            det_num: back > 2 && out[solid[back - 3]].tag == Tag::Det,
            prev_sg_det: back > 0
                && matches!(
                    t.tok_lower(solid[back - 1]).as_str(),
                    "this" | "that" | "each" | "every" | "another" | "a" | "an" | "one"
                ),
            prev_mass: back > 0
                && matches!(
                    t.tok_lower(solid[back - 1]).as_str(),
                    "data"
                        | "staff"
                        | "police"
                        | "people"
                        | "media"
                        | "public"
                        | "team"
                        | "government"
                        | "committee"
                        | "family"
                        | "majority"
                        | "couple"
                        | "cattle"
                        | "clergy"
                        | "personnel"
                        | "faculty"
                        | "jury"
                        | "crew"
                        | "audience"
                        | "group"
                        | "class"
                        | "board"
                        | "council"
                        | "army"
                        | "navy"
                ),
            next_of: solid.get(si + 1).is_some_and(|&j| t.tok_lower(j) == "of"),
            prev,
            prev2,
            next: next_bits,
            next2,
            sentence_start,
        };
        out[i].tag = choose(&word, &lw, out[i].bits, &ctx);
    }
    // Ordinals after a determiner are adjectives ("the first wave").
    for (si, &i) in solid.iter().enumerate() {
        if si > 0
            && out[solid[si - 1]].tag == Tag::Det
            && matches!(
                t.tok_lower(i).as_str(),
                "first" | "second" | "third" | "last" | "next" | "final" | "latter" | "former"
            )
            && solid
                .get(si + 1)
                .is_some_and(|&j| t.toks[j].kind == Tk::Word && out[j].bits & L::NOMINAL != 0)
        {
            out[i].tag = Tag::Adj;
            if let Some(&j) = solid.get(si + 1) {
                if out[j].bits & L::NOMINAL != 0 && !matches!(out[j].tag, Tag::Noun | Tag::Plural) {
                    out[j].tag = if out[j].bits & L::PLURAL != 0 && t.tok_lower(j).ends_with('s') {
                        Tag::Plural
                    } else {
                        Tag::Noun
                    };
                }
            }
        }
    }
    // "own" after a subject and before its object is the verb ("80 percent of adults own an
    // automobile", "they own the land"), not the determiner of "their own land".
    for (si, &i) in solid.iter().enumerate() {
        if si > 0 && t.toks[i].kind == Tk::Word && t.tok_lower(i) == "own" {
            let before = out[solid[si - 1]].tag;
            let after = solid.get(si + 1).map(|&j| out[j].tag);
            if matches!(before, Tag::Plural | Tag::Subj | Tag::Proper)
                && matches!(
                    after,
                    Some(Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Adj | Tag::Num)
                )
            {
                out[i].tag = Tag::Verb;
                out[i].bits |= L::VERB;
            }
        }
    }
    // "so many immigrants", "so quickly": "so" before a quantity, an adjective or an adverb.
    for (si, &i) in solid.iter().enumerate() {
        // (Not after a comma or a conjunction: "…, so many students failed" joins clauses.)
        let after_word = si > 0
            && t.toks[solid[si - 1]].kind == Tk::Word
            && !matches!(out[solid[si - 1]].tag, Tag::Conj | Tag::Sub);
        if t.toks[i].kind == Tk::Word && t.tok_lower(i) == "so" && after_word {
            if let Some(&j) = solid.get(si + 1) {
                if matches!(t.tok_lower(j).as_str(), "many" | "much" | "few" | "little")
                    || (t.toks[j].kind == Tk::Word && matches!(out[j].tag, Tag::Adj | Tag::Adv))
                {
                    out[i].tag = Tag::Adv;
                }
            }
        }
    }
    // "that": a determiner before a noun ("that effect"), else a conjunction or relative.
    for (si, &i) in solid.iter().enumerate() {
        if t.toks[i].kind == Tk::Word && t.tok_lower(i) == "that" {
            if let Some(&j) = solid.get(si + 1) {
                if matches!(out[j].tag, Tag::Noun | Tag::Adj) && out[j].bits & L::VERBAL == 0 {
                    out[i].tag = Tag::Det;
                }
                // "at that point", "for that reason", "in that case": after a preposition, before
                // a singular noun that no verb follows.
                let pw = if si > 0 {
                    t.tok_lower(solid[si - 1])
                } else {
                    String::new()
                };
                let after_prep = si > 0
                    && matches!(out[solid[si - 1]].tag, Tag::Prep | Tag::To)
                    && !matches!(
                        pw.as_str(),
                        "except" | "but" | "save" | "given" | "than" | "like" | "so" | "now" | "provided"
                    );
                let next_verb = solid.get(si + 2).is_some_and(|&k| {
                    matches!(
                        out[k].tag,
                        Tag::Verb
                            | Tag::VerbS
                            | Tag::Past
                            | Tag::Modal
                            | Tag::Be
                            | Tag::Have
                            | Tag::Do
                            | Tag::Neg
                    )
                });
                if after_prep
                    && t.toks[j].kind == Tk::Word
                    && out[j].bits & L::NOUN != 0
                    && matches!(out[j].tag, Tag::Noun | Tag::Verb | Tag::Adj)
                    // ("in that students learn…": "in that" can mean "because".)
                    && (!next_verb || pw != "in")
                {
                    out[i].tag = Tag::Det;
                    out[j].tag = Tag::Noun;
                }
            }
        }
    }
    out
}

struct Ctx {
    /// A determiner before a number before the previous word ("the 10 percent level").
    det_num: bool,
    /// The previous word is a singular determiner ("this helps": a verb, not a plural noun).
    prev_sg_det: bool,
    /// The previous word is a noun that can take a plural verb ("the data show").
    prev_mass: bool,
    /// The next word is "of".
    next_of: bool,
    prev: Tag,
    prev2: Tag,
    next: Option<(Tag, u16)>,
    next2: Option<(Tag, u16)>,
    sentence_start: bool,
}

fn choose(word: &str, lw: &str, bits: u16, c: &Ctx) -> Tag {
    let (prev, prev2, next, next2, sentence_start) = (c.prev, c.prev2, c.next, c.next2, c.sentence_start);
    // ("similar to nominal scale data": "to" before a word that cannot be a verb is a
    // preposition.)
    let prev = if prev == Tag::To && bits & L::VERB == 0 && bits != 0 {
        Tag::Prep
    } else {
        prev
    };
    let cap = word.chars().next().is_some_and(char::is_uppercase);
    if bits == 0 {
        // Unknown to the lexicon.
        if cap && !sentence_start {
            return Tag::Proper;
        }
        if lw.ends_with("ly") {
            return Tag::Adv;
        }
        if lw.ends_with("ing") {
            return Tag::Ing;
        }
        if lw.ends_with("ed") {
            return if after_aux(prev, prev2) {
                Tag::Part
            } else {
                Tag::Past
            };
        }
        if cap {
            return Tag::Proper;
        }
        return if lw.ends_with('s') && !lw.ends_with("ss") {
            Tag::Plural
        } else {
            Tag::Noun
        };
    }
    if cap && !sentence_start && bits & (L::NOMINAL | L::VERBAL | L::ADJ | L::ADV) == 0 {
        return Tag::Proper;
    }
    // "the Iroquois League", "the Freedman's Aid Society": inside a sentence, a capitalised word
    // that can be a noun is a name, not a verb (not after ":" or "I").
    if cap
        && !sentence_start
        && bits & L::NOMINAL != 0
        && bits & L::VERBAL != 0
        && !matches!(
            prev,
            Tag::Punct(':' | '"' | '\u{201C}') | Tag::Subj | Tag::Modal | Tag::To
        )
    {
        return Tag::Proper;
    }
    let has = |b: u16| bits & b != 0;
    let nominal_ctx = matches!(prev, Tag::Det | Tag::Poss | Tag::Adj | Tag::Num | Tag::Prep);
    // ("but not proof", "and not evidence": "not" after a conjunction or a comma negates a
    // phrase, not a verb.)
    let neg_phrase = prev == Tag::Neg && matches!(prev2, Tag::Conj | Tag::Punct(','));
    let verbal_ctx = (matches!(prev, Tag::Subj | Tag::Modal | Tag::To | Tag::Do | Tag::Neg) && !neg_phrase)
        || (prev == Tag::Adv && matches!(prev2, Tag::Subj | Tag::Modal | Tag::To | Tag::Do | Tag::Neg));
    let next_verbish = next.is_some_and(|(t, b)| {
        matches!(t, Tag::Be | Tag::Have | Tag::Modal | Tag::Do)
            || (t == Tag::Other && b & (L::VERB_S | L::PAST) != 0 && b & L::NOMINAL == 0)
    });
    let next_nominal = next.is_some_and(|(t, b)| {
        matches!(t, Tag::Det | Tag::Poss | Tag::Num)
            || (t == Tag::Other && b & L::NOMINAL != 0 && b & L::VERBAL == 0)
    });

    // An adjective between a determiner and a noun: "the large number", "the main question".
    // ("Neither model fits the data": "fits" is the verb, so "model" is the noun.)
    let next_is_verb = next.is_some_and(|(_, b)| b & (L::VERB_S | L::VERB | L::PAST) != 0)
        && next2.is_some_and(|(t, _)| matches!(t, Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj | Tag::Num));
    if has(L::ADJ)
        && matches!(prev, Tag::Det | Tag::Poss | Tag::Adv | Tag::Adj)
        && next.is_some_and(|(t, b)| t == Tag::Other && b & L::NOMINAL != 0)
        && !(has(L::NOMINAL) && next_is_verb)
        && !(prev == Tag::Adv && matches!(prev2, Tag::Subj) && has(L::PAST | L::VERB_S))
    {
        return Tag::Adj;
    }
    // After "is", "was": an adjective reading wins ("it was clear that…", "the rate was high").
    if has(L::ADJ)
        && !has(L::PAST | L::PART | L::ING)
        && (prev == Tag::Be || (matches!(prev, Tag::Adv | Tag::Neg) && prev2 == Tag::Be))
    {
        return Tag::Adj;
    }
    // -ing and participles first (their own forms).
    if has(L::ING) && lw.ends_with("ing") {
        if nominal_ctx
            && !matches!(prev, Tag::Prep)
            && next.is_some_and(|(t, _)| matches!(t, Tag::Prep | Tag::Punct(_) | Tag::Be | Tag::Modal))
        {
            return Tag::Noun;
        }
        // "the high spending he…", "their funding they…": a noun before a new subject.
        if matches!(prev, Tag::Det | Tag::Poss | Tag::Adj)
            && has(L::NOMINAL)
            && next.is_some_and(|(t, _)| {
                matches!(
                    t,
                    Tag::Subj | Tag::Conj | Tag::Sub | Tag::Wh | Tag::Have | Tag::Do | Tag::VerbS
                )
            })
        {
            return Tag::Noun;
        }
        return Tag::Ing;
    }
    // "have found", "has set": after "have" a word that can be a participle is one.
    if has(L::PART) && (prev == Tag::Have || (prev == Tag::Adv && prev2 == Tag::Have)) {
        return Tag::Part;
    }
    // "are classified as…": after "be", a participle that is also a noun is a passive.
    if has(L::PART)
        && has(L::NOMINAL)
        && !has(L::ADJ)
        && (prev == Tag::Be || (prev == Tag::Adv && prev2 == Tag::Be))
    {
        return Tag::Part;
    }
    // "Professional careers…": an adjective opening the sentence before a noun.
    if sentence_start
        && has(L::ADJ)
        && !has(L::VERBAL)
        && next.is_some_and(|(t, b)| t == Tag::Other && b & L::NOMINAL != 0)
    {
        return Tag::Adj;
    }
    // "they also faced religious prejudice": a subject, an adverb, then a verb.
    let subject_adv = prev == Tag::Adv
        && matches!(
            prev2,
            Tag::Subj | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Pron
        );
    if has(L::PAST | L::PART) && !has(L::NOMINAL) {
        if after_aux(prev, prev2) {
            return Tag::Part;
        }
        if matches!(prev, Tag::Det | Tag::Poss | Tag::Adv)
            && has(L::PART)
            && !(subject_adv && has(L::PAST))
            && next.is_some_and(|(t, b)| t == Tag::Other && b & L::NOMINAL != 0)
        {
            return Tag::Adj;
        }
        if matches!(
            prev,
            Tag::Subj | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Pron | Tag::Wh
        ) || (prev == Tag::Adv && matches!(prev2, Tag::Subj | Tag::Noun | Tag::Plural | Tag::Proper))
        {
            return if has(L::PAST) { Tag::Past } else { Tag::Part };
        }
        if has(L::ADJ) && !has(L::PAST) {
            return Tag::Adj;
        }
        return if has(L::PAST) && !matches!(prev, Tag::Prep | Tag::Punct(',')) {
            Tag::Past
        } else {
            Tag::Part
        };
    }
    let can_noun = has(L::NOMINAL);
    let can_verb = has(L::VERB | L::VERB_S | L::PAST);
    let noun_tag =
        if has(L::PLURAL) && !has(L::NOUN) || (has(L::PLURAL) && lw.ends_with('s') && !lw.ends_with("ss")) {
            Tag::Plural
        } else if cap && !sentence_start {
            Tag::Proper
        } else {
            Tag::Noun
        };
    let verb_tag = if has(L::VERB_S) && lw.ends_with('s') {
        Tag::VerbS
    } else if has(L::PAST) && !has(L::VERB) {
        Tag::Past
    } else {
        Tag::Verb
    };
    if can_noun && can_verb {
        if verbal_ctx {
            return verb_tag;
        }
        // "this helps the reader": a singular determiner before an -s form that is also a
        // plural noun, followed by an object.
        if c.prev_sg_det
            && verb_tag == Tag::VerbS
            && next.is_some_and(|(t, _)| matches!(t, Tag::Det | Tag::Poss | Tag::Pron | Tag::Num))
        {
            return verb_tag;
        }
        if nominal_ctx {
            // "the results show": a noun after a determiner, unless a noun precedes it already.
            if matches!(prev, Tag::Adj) && next_nominal && has(L::ADJ) {
                return Tag::Adj;
            }
            return noun_tag;
        }
        if matches!(prev, Tag::Noun | Tag::Plural | Tag::Proper) {
            // "attendance records were…" (compound) vs "the study shows…" (verb); "the
            // principle aim of" (few verbs take "of").
            if next_verbish || (c.next_of && matches!(prev2, Tag::Det | Tag::Poss | Tag::Adj)) {
                return noun_tag;
            }
            // "the Nixon camp", "changed American culture": a lower-case base form after a
            // name inside a noun phrase continues it.
            if verb_tag == Tag::Verb
                && prev == Tag::Proper
                && !cap
                && matches!(
                    prev2,
                    Tag::Det | Tag::Poss | Tag::Adj | Tag::Prep | Tag::Past | Tag::Verb | Tag::VerbS
                )
                && !next.is_some_and(|(t, _)| matches!(t, Tag::Pron | Tag::To | Tag::Neg))
            {
                return noun_tag;
            }
            // "the cotton gin also helped…": a base form before an adverb and a past or -s verb
            // is not a verb itself.
            if verb_tag == Tag::Verb
                && prev == Tag::Noun
                && next.is_some_and(|(t, _)| t == Tag::Adv)
                && next2.is_some_and(|(t, b)| {
                    t == Tag::Other && b & (L::PAST | L::VERB_S) != 0 && b & L::NOMINAL == 0
                })
            {
                return noun_tag;
            }
            // "the consumer price index": a base form cannot be the verb of a singular noun
            // after a determiner, so it continues the compound.
            if verb_tag == Tag::Verb
                && prev == Tag::Noun
                && !c.prev_mass
                // ("the fire spread across…": a base form that is also its own past is a verb.)
                && !has(L::PAST)
                && (matches!(prev2, Tag::Det | Tag::Poss | Tag::Adj | Tag::Noun)
                    || (prev2 == Tag::Num && c.det_num))
                && !next.is_some_and(|(t, _)| {
                    matches!(
                        t,
                        Tag::Det | Tag::Poss | Tag::Pron | Tag::To | Tag::Adv | Tag::Neg
                    )
                })
                && !matches!(lw, "need" | "dare")
            {
                return noun_tag;
            }
            return verb_tag;
        }
        // "Using the function, reject the null hypothesis": after a comma, before a
        // determiner, a base form is an instruction.
        if prev == Tag::Punct(',')
            && has(L::VERB)
            && next.is_some_and(|(t, _)| matches!(t, Tag::Det | Tag::Poss))
        {
            return verb_tag;
        }
        if sentence_start || matches!(prev, Tag::Punct(_) | Tag::Conj | Tag::Sub) {
            if next_verbish || next.is_some_and(|(t, _)| matches!(t, Tag::Prep | Tag::Punct(_))) {
                return noun_tag;
            }
            // "consumer goods and services the CPI…": after a plural and "and", a plural.
            if prev == Tag::Conj
                && prev2 == Tag::Plural
                && verb_tag == Tag::VerbS
                && has(L::PLURAL)
                && !next.is_some_and(|(t, _)| matches!(t, Tag::Pron | Tag::Subj | Tag::Poss | Tag::To))
            {
                return noun_tag;
            }
            // ("…and sells them": no noun takes an object pronoun.)
            if matches!(prev, Tag::Conj | Tag::Sub)
                && (next_nominal || next.is_some_and(|(t, _)| t == Tag::Pron))
            {
                return verb_tag;
            }
            return noun_tag;
        }
        if matches!(prev, Tag::Wh | Tag::Pron | Tag::Adv) {
            return verb_tag;
        }
        return noun_tag;
    }
    if can_noun {
        if has(L::ADJ) && (next_nominal || matches!(prev, Tag::Be | Tag::Adv)) {
            return Tag::Adj;
        }
        // "independent groups consist of…": an adjective before a noun and a verb.
        if has(L::ADJ)
            && !cap
            && next.is_some_and(|(t, b)| t == Tag::Other && b & L::NOMINAL != 0)
            && next2.is_some_and(|(t, b)| t == Tag::Other && b & L::VERBAL != 0 && b & L::NOMINAL == 0)
        {
            return Tag::Adj;
        }
        return noun_tag;
    }
    if can_verb {
        if has(L::ADJ) && (matches!(prev, Tag::Be | Tag::Det | Tag::Poss | Tag::Adv) && !verbal_ctx) {
            return Tag::Adj;
        }
        return verb_tag;
    }
    if has(L::ADJ | L::COMPAR | L::SUPER) {
        if has(L::ADV) && !next_nominal && !matches!(prev, Tag::Be | Tag::Det) {
            return Tag::Adv;
        }
        return Tag::Adj;
    }
    if has(L::ADV) {
        return Tag::Adv;
    }
    if cap {
        Tag::Proper
    } else {
        Tag::Noun
    }
}

fn after_aux(prev: Tag, prev2: Tag) -> bool {
    matches!(prev, Tag::Be | Tag::Have)
        || (matches!(prev, Tag::Adv | Tag::Neg) && matches!(prev2, Tag::Be | Tag::Have))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(s: &str) -> Vec<(String, Tag)> {
        let t = Text::new(s);
        let g = tag(&t);
        t.toks
            .iter()
            .enumerate()
            .filter(|(_, k)| k.kind == Tk::Word)
            .map(|(i, _)| (t.tok_str(i), g[i].tag))
            .collect()
    }

    #[test]
    fn common_patterns() {
        let g = tags("The results show that the study was repeated.");
        assert_eq!(g[1].1, Tag::Plural);
        assert_eq!(g[2].1, Tag::Verb);
        assert_eq!(g[5].1, Tag::Noun);
        assert_eq!(g[7].1, Tag::Part);
        let g = tags("Students can study at home.");
        assert_eq!(g[2].1, Tag::Verb);
        let g = tags("The study shows a decline.");
        assert_eq!(g[1].1, Tag::Noun);
        assert_eq!(g[2].1, Tag::VerbS);
    }

    /// Noun and verb readings decided by context (ADR-0050 §17).
    #[test]
    fn ambiguous_words_in_context() {
        let tag_of = |s: &str, w: &str| {
            tags(s)
                .into_iter()
                .find(|(x, _)| x == w)
                .map_or(Tag::Other, |(_, t)| t)
        };
        assert_eq!(
            tag_of("Signals came from inside the Nixon camp.", "camp"),
            Tag::Noun
        );
        assert_eq!(
            tag_of("The cotton gin also helped the planters.", "gin"),
            Tag::Noun
        );
        assert_eq!(tag_of("This led to a debate.", "led"), Tag::Past);
        assert_eq!(tag_of("In the north many went home.", "went"), Tag::Past);
        assert_eq!(tag_of("A Type I error is serious.", "I"), Tag::Proper);
        assert_eq!(tag_of("We stopped at that point in the study.", "that"), Tag::Det);
        assert_eq!(tag_of("Signals to that effect were sent.", "that"), Tag::Det);
        assert_eq!(tag_of("The king was crowned in May.", "king"), Tag::Noun);
        assert_eq!(
            tag_of(
                "It covers consumer goods and services the agency tracks.",
                "services"
            ),
            Tag::Plural
        );
        assert_eq!(
            tag_of("The independent groups consist of two samples.", "independent"),
            Tag::Adj
        );
        assert_eq!(tag_of("It is not present in the sample.", "present"), Tag::Adj);
        assert_eq!(tag_of("The college was run by ministers.", "run"), Tag::Part);
        assert_eq!(
            tag_of("The influx of so many immigrants changed the city.", "so"),
            Tag::Adv
        );
        assert_eq!(
            tag_of("It was grounds for suspicion but not proof of guilt.", "proof"),
            Tag::Noun
        );
        assert_eq!(
            tag_of(
                "They fought with the Iroquois League against the British.",
                "League"
            ),
            Tag::Proper
        );
        // unchanged: real verbs
        assert_eq!(tag_of("The students never study on Sundays.", "study"), Tag::Verb);
        assert_eq!(
            tag_of("The test was hard, so many students failed.", "so"),
            Tag::Conj
        );
        assert_eq!(
            tag_of("In that students learn by doing, the method works.", "that"),
            Tag::Sub
        );
        assert_eq!(tag_of("He buys goods and sells them.", "sells"), Tag::VerbS);
    }
}
