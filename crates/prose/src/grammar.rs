//! Folio's own grammar rules that need parts of speech (`tagger`): subject–verb agreement over a
//! noun phrase, verb forms after modals and auxiliaries, there/their/they're, your/you're,
//! its/it's, then/than, affect/effect, articles, pronoun number, comma splices and fused
//! sentences, fragments, countable and uncountable nouns, double negatives and a list of commonly
//! confused words. Every rule is conservative: it needs both the words and their tags to agree,
//! and it says nothing when unsure.

use crate::lexicon::{self, tag as L, Lexicon};
use crate::rules::{match_case, Ctx};
use crate::tagger::{self, Tag, Tagged};
use crate::text::{Text, Tk};

/// A sentence as a list of solid tokens (words, numbers, punctuation) with tags.
struct S<'a> {
    t: &'a Text,
    tags: &'a [Tagged],
    /// Token indices of the sentence's solid tokens.
    k: Vec<usize>,
    lw: Vec<String>,
    lex: &'static Lexicon,
}

impl S<'_> {
    fn len(&self) -> usize {
        self.k.len()
    }
    fn tag(&self, i: usize) -> Tag {
        self.k
            .get(i)
            .map(|&j| self.tags[j].tag)
            .unwrap_or(Tag::Punct('.'))
    }
    fn bits(&self, i: usize) -> u16 {
        self.k.get(i).map(|&j| self.tags[j].bits).unwrap_or(0)
    }
    fn w(&self, i: usize) -> &str {
        self.lw.get(i).map(String::as_str).unwrap_or("")
    }
    fn word(&self, i: usize) -> bool {
        self.k.get(i).is_some_and(|&j| self.t.toks[j].kind == Tk::Word)
    }
    fn surface(&self, i: usize) -> String {
        self.t.tok_str(self.k[i])
    }
    fn span(&self, i: usize) -> (usize, usize) {
        let k = self.t.toks[self.k[i]];
        (k.start, k.end)
    }
    fn range(&self, a: usize, b: usize) -> (usize, usize) {
        (self.span(a).0, self.span(b).1)
    }
    fn is(&self, i: usize, words: &[&str]) -> bool {
        words.contains(&self.w(i))
    }
    fn punct(&self, i: usize) -> bool {
        matches!(self.tag(i), Tag::Punct(_)) || i >= self.len()
    }
    /// Only nouns in the lexicon (no verb or adjective reading).
    fn nominal_only(&self, i: usize) -> bool {
        let b = self.bits(i);
        self.word(i) && b & L::NOMINAL != 0 && b & (L::VERBAL | L::ADJ | L::ADV) == 0
    }
    fn nominal_any(&self, i: usize) -> bool {
        self.word(i) && (self.bits(i) & L::NOMINAL != 0 || self.tag(i).nominal())
    }
    /// Skip adverbs and "not" from `i`.
    fn skip_adv(&self, mut i: usize) -> usize {
        while i < self.len() && matches!(self.tag(i), Tag::Adv | Tag::Neg) {
            i += 1;
        }
        i
    }
}

fn sentences<'a>(t: &'a Text, tags: &'a [Tagged]) -> Vec<S<'a>> {
    let lex = lexicon::get();
    t.sentences
        .iter()
        .map(|s| {
            let k: Vec<usize> = (s.t0..s.t1)
                .filter(|&i| !matches!(t.toks[i].kind, Tk::Space | Tk::Break))
                .collect();
            let lw = k.iter().map(|&i| t.tok_lower(i)).collect();
            S { t, tags, k, lw, lex }
        })
        .collect()
}

pub fn run(cx: &mut Ctx<'_>) {
    let tags = tagger::tag(cx.t);
    let t = cx.t;
    for s in sentences(t, &tags) {
        agreement(cx, &s);
        verb_form(cx, &s);
        there_their(cx, &s);
        your_youre(cx, &s);
        its(cx, &s);
        then_than(cx, &s);
        affect_effect(cx, &s);
        articles(cx, &s);
        pronoun_number(cx, &s);
        countable(cx, &s);
        double_negative(cx, &s);
        confusables(cx, &s);
        if cx.body_text() {
            comma_splice(cx, &s);
            fused(cx, &s);
            fragment(cx, &s);
        }
    }
}

fn first_word(s: &S<'_>) -> usize {
    let mut i = 0;
    while i < s.len() && !s.word(i) && s.tag(i) != Tag::Num {
        i += 1;
    }
    i
}

// ---------------------------------------------------------------------------------------------
// Noun phrases and agreement

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Num {
    Sg,
    Pl,
}

const SG_DETS: &[&str] = &[
    "a", "an", "this", "that", "each", "every", "another", "either", "neither", "one",
];
const PL_DETS: &[&str] = &[
    "these", "those", "both", "many", "several", "few", "various", "numerous", "two", "three", "four",
    "five", "six", "seven", "eight", "nine", "ten", "fewer",
];
/// Nouns whose verb may be singular or plural, or that do not show number.
const EITHER: &[&str] = &[
    "data",
    "media",
    "criteria",
    "series",
    "species",
    "means",
    "news",
    "staff",
    "police",
    "committee",
    "team",
    "government",
    "family",
    "council",
    "audience",
    "public",
    "jury",
    "board",
    "class",
    "crew",
    "couple",
    "majority",
    "minority",
    "group",
    "number",
    "percent",
    "percentage",
    "proportion",
    "rest",
    "half",
    "total",
    "lot",
    "variety",
    "range",
    "handful",
    "set",
    "body",
    "amount",
    "part",
    "fraction",
    "kind",
    "type",
    "sort",
    "statistics",
    "mathematics",
    "economics",
    "politics",
    "physics",
    "ethics",
    "headquarters",
    "research",
    "faculty",
    "personnel",
    "people",
    "sheep",
    "fish",
    "aircraft",
    "none",
    "all",
    "most",
    "some",
];
const PLURAL_WORDS: &[&str] = &["people", "children", "men", "women", "police"];
/// Words that open a prepositional phrase inside a subject ("the effect of these policies").
const NP_PREPS: &[&str] = &[
    "of", "in", "for", "on", "from", "with", "about", "at", "among", "between", "across", "within",
    "without", "by", "during", "after", "before", "under", "over",
];

struct Np {
    end: usize,
    num: Num,
    head: usize,
}

/// A simple noun phrase starting at `i`: determiner, modifiers, head noun, up to two
/// prepositional phrases.
fn noun_phrase(s: &S<'_>, i: usize, with_pp: bool) -> Option<Np> {
    let mut j = i;
    let mut det: Option<Num> = None;
    if matches!(s.tag(j), Tag::Det | Tag::Poss | Tag::Num) || s.is(j, &["the"]) {
        if s.is(j, SG_DETS) {
            det = Some(Num::Sg);
        } else if s.is(j, PL_DETS) {
            det = Some(Num::Pl);
        } else if !s.is(
            j,
            &[
                "the", "my", "your", "his", "her", "its", "our", "their", "no", "any", "some",
            ],
        ) {
            return None;
        }
        j += 1;
    }
    // Modifiers: adjectives, and nouns before another noun.
    while j + 1 < s.len()
        && (matches!(s.tag(j), Tag::Adj | Tag::Adv)
            || (s.tag(j) == Tag::Noun && matches!(s.tag(j + 1), Tag::Noun | Tag::Plural | Tag::Adj)))
        && s.word(j + 1)
    {
        j += 1;
    }
    if !matches!(s.tag(j), Tag::Noun | Tag::Plural) || !s.word(j) {
        return None;
    }
    let head = j;
    let hw = s.w(head);
    let bits = s.bits(head);
    if bits == 0 && !PLURAL_WORDS.contains(&hw) {
        return None; // not a word the lexicon knows (code, a name)
    }
    let the_number = hw == "number" && j > i && s.is(j - 1, &["the"]) && s.is(j + 1, &["of"]);
    let mut num = if the_number {
        Num::Sg
    } else if PLURAL_WORDS.contains(&hw) {
        Num::Pl
    } else if EITHER.contains(&hw) || (bits & L::NOUN != 0 && bits & L::PLURAL != 0 && !hw.ends_with('s')) {
        return None;
    } else if s.tag(head) == Tag::Plural {
        Num::Pl
    } else {
        Num::Sg
    };
    if let Some(d) = det {
        if d != num {
            return None;
        }
    }
    let mut end = head + 1;
    // "teachers and parents" is plural.
    if s.is(end, &["and"]) {
        let np2 = noun_phrase(s, end + 1, false)?;
        num = Num::Pl;
        end = np2.end;
    }
    if with_pp {
        for _ in 0..2 {
            if s.is(end, NP_PREPS) && s.tag(end) == Tag::Prep {
                let mut m = end + 1;
                if matches!(s.tag(m), Tag::Det | Tag::Poss | Tag::Num) {
                    m += 1;
                }
                while matches!(s.tag(m), Tag::Adj | Tag::Noun | Tag::Num)
                    && s.word(m + 1)
                    && matches!(s.tag(m + 1), Tag::Adj | Tag::Noun | Tag::Plural | Tag::Proper)
                {
                    m += 1;
                }
                if matches!(s.tag(m), Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num) {
                    end = m + 1;
                    continue;
                }
                return None;
            }
            break;
        }
    }
    Some(Np { end, num, head })
}

/// The number a finite verb shows, and its other form.
fn verb_number(s: &S<'_>, v: usize) -> Option<(Num, String)> {
    let w = s.w(v);
    let fixed = match w {
        "is" => Some((Num::Sg, "are")),
        "was" => Some((Num::Sg, "were")),
        "has" => Some((Num::Sg, "have")),
        "does" => Some((Num::Sg, "do")),
        "doesn't" => Some((Num::Sg, "don't")),
        "isn't" => Some((Num::Sg, "aren't")),
        "wasn't" => Some((Num::Sg, "weren't")),
        "hasn't" => Some((Num::Sg, "haven't")),
        "are" => Some((Num::Pl, "is")),
        "were" => Some((Num::Pl, "was")),
        "have" => Some((Num::Pl, "has")),
        "do" => Some((Num::Pl, "does")),
        "don't" => Some((Num::Pl, "doesn't")),
        "aren't" => Some((Num::Pl, "isn't")),
        "weren't" => Some((Num::Pl, "wasn't")),
        "haven't" => Some((Num::Pl, "hasn't")),
        _ => None,
    };
    if let Some((n, o)) = fixed {
        return Some((n, o.to_string()));
    }
    let b = s.bits(v);
    match s.tag(v) {
        Tag::VerbS if b & L::VERB_S != 0 => s.lex.verb_base(w).map(|base| (Num::Sg, base)),
        Tag::Verb
            if b & L::VERB != 0
                && b & L::PAST == 0
                && !lexicon::irregular(w).is_some_and(|(_, p, _)| *p == w) =>
        {
            let mut other = vec![s.lex.third_person(w)];
            if w == "lead" {
                other.insert(0, "led".into());
            }
            Some((Num::Pl, other.join("|")))
        }
        _ => None,
    }
}

fn clause_starts(s: &S<'_>) -> Vec<usize> {
    let mut v = vec![first_word(s)];
    for i in 0..s.len() {
        if (s.tag(i) == Tag::Sub
            && s.is(
                i,
                &[
                    "because", "although", "though", "while", "whereas", "since", "if", "when", "that",
                    "once", "unless",
                ],
            ))
            || s.tag(i) == Tag::Punct(';')
        {
            v.push(i + 1);
        }
    }
    v
}

fn agreement(cx: &mut Ctx<'_>, s: &S<'_>) {
    for c in clause_starts(s) {
        // "It were the teachers who…" (a cleft sentence) is "It was".
        if c == first_word(s)
            && s.is(c, &["it"])
            && s.is(c + 1, &["were"])
            && matches!(s.tag(c + 2), Tag::Det | Tag::Poss)
        {
            let (a, b) = s.span(c + 1);
            cx.push(
                "agreement",
                a,
                b,
                "\"It\" takes \"was\", not \"were\".",
                vec![match_case(&s.surface(c + 1), "was")],
            );
            continue;
        }
        let Some(np) = noun_phrase(s, c, true) else {
            continue;
        };
        // "a number of", "the majority of": the verb follows the noun after "of".
        let v = s.skip_adv(np.end);
        if v >= s.len() || !s.word(v) {
            continue;
        }
        // "one of the reasons is" is handled by the word rules; "a lot of" etc. skipped by EITHER.
        // Code ("git log --oneline") is not prose.
        if matches!(s.tag(v + 1), Tag::Punct('-' | '_' | '(' | '=' | '/')) {
            continue;
        }
        let Some((vn, other)) = verb_number(s, v) else {
            continue;
        };
        if vn == np.num {
            continue;
        }
        // A base form that can also be a noun, with another finite verb later, is more likely
        // part of the subject ("the principle reason for the delay was…").
        if s.tag(v) == Tag::Verb
            && s.bits(v) & L::NOMINAL != 0
            && (v + 1..s.len()).any(|j| {
                matches!(
                    s.tag(j),
                    Tag::Be | Tag::Have | Tag::Modal | Tag::VerbS | Tag::Past
                )
            })
        {
            continue;
        }
        // A plural verb after a singular subject in a subjunctive or after "that" is left alone.
        if s.is(c.saturating_sub(1), &["that"]) && vn == Num::Pl && s.tag(v) == Tag::Verb {
            continue;
        }
        let (a, b) = s.span(v);
        let vs = s.surface(v);
        let subject = s.surface(np.head);
        let sugs: Vec<String> = other.split('|').map(|o| match_case(&vs, o)).collect();
        let msg = if np.num == Num::Sg {
            format!(
                "The subject \"{subject}\" is singular, so the verb is \"{}\".",
                sugs[0]
            )
        } else {
            format!(
                "The subject \"{subject}\" is plural, so the verb is \"{}\".",
                sugs[0]
            )
        };
        cx.push("agreement", a, b, msg, sugs);
    }
}

// ---------------------------------------------------------------------------------------------
// Verb forms

/// Irregular past forms that are not also participles ("wrote", "went").
fn past_only(lw: &str) -> Option<&'static str> {
    if matches!(
        lw,
        "lay" | "bound" | "ground" | "found" | "saw" | "bore" | "fell" | "rose" | "left"
    ) {
        // also other words (to lay, to found, a saw, a rose…) — except "saw" after be, below
        if lw != "saw" && lw != "fell" && lw != "rose" {
            return None;
        }
    }
    let (_, p, pp) = lexicon::irregular(lw)?;
    (*p == lw && !pp.split('|').any(|x| x == lw)).then(|| pp.split('|').next().unwrap_or(pp))
}

/// "writed", "choosed": a regular ending on an irregular verb.
pub fn overregular(lw: &str) -> Option<(&'static str, &'static str)> {
    for suf in ["ed", "d"] {
        if let Some(stem) = lw.strip_suffix(suf) {
            for cand in [stem.to_string(), format!("{stem}e")] {
                if let Some((b, p, pp)) = lexicon::IRREGULAR.iter().find(|(b, _, _)| *b == cand) {
                    if *p != lw && !pp.split('|').any(|x| x == lw) && !matches!(*b, "prove" | "show") {
                        return Some((p, pp.split('|').next().unwrap_or(pp)));
                    }
                }
            }
        }
    }
    None
}

fn verb_form(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let tg = s.tag(i);
        // An over-regularised form is reported wherever it is.
        if s.word(i) && s.bits(i) == 0 {
            if let Some((past, pp)) = overregular(s.w(i)) {
                let after_aux = i > 0 && matches!(s.tag(s.skip_back(i)), Tag::Have | Tag::Be);
                let want = if after_aux { pp } else { past };
                let (a, b) = s.span(i);
                cx.push(
                    "verb_form",
                    a,
                    b,
                    format!("\"{}\" is irregular: the form here is \"{want}\".", s.surface(i)),
                    vec![match_case(&s.surface(i), want)],
                );
                continue;
            }
        }
        match tg {
            Tag::Modal => {
                if i > 0 && matches!(s.tag(i - 1), Tag::Det | Tag::Poss) {
                    continue; // "the will", "his will"
                }
                let x = s.skip_adv(i + 1);
                if !s.word(x) {
                    continue;
                }
                let xw = s.w(x).to_string();
                let xs = s.surface(x);
                let b = s.bits(x);
                if xw == "to" && !s.is(i, &["ought"]) {
                    let (a, _) = s.span(x);
                    let e = s.span(x).1 + usize::from(s.t.chars.get(s.span(x).1) == Some(&' '));
                    cx.push(
                        "verb_form",
                        a,
                        e,
                        format!("No \"to\" after \"{}\".", s.surface(i)),
                        vec![String::new()],
                    );
                    continue;
                }
                let wrong = (b & L::VERB_S != 0 && b & L::VERB == 0 && xw.ends_with('s'))
                    || (b & (L::PAST | L::PART) != 0
                        && b & L::VERB == 0
                        && !matches!(xw.as_str(), "been" | "had"))
                    || (b & L::ING != 0 && xw.ends_with("ing") && b & L::VERB == 0 && xw != "being");
                if wrong {
                    if let Some(base) = s.lex.verb_base(&xw) {
                        if base != xw {
                            let (a, e) = s.span(x);
                            cx.push(
                                "verb_form",
                                a,
                                e,
                                format!("After \"{}\", use the base form \"{base}\".", s.surface(i)),
                                vec![match_case(&xs, &base)],
                            );
                        }
                    }
                }
            }
            Tag::Do => {
                // "does not predicts", "did not noticed"
                let neg = s.w(i).ends_with("n't") || s.tag(i + 1) == Tag::Neg;
                if !neg || (i > 0 && matches!(s.tag(i - 1), Tag::Wh)) {
                    continue;
                }
                let x = s.skip_adv(i + 1);
                if !s.word(x) {
                    continue;
                }
                let xw = s.w(x).to_string();
                let b = s.bits(x);
                let wrong =
                    (b & L::VERB_S != 0 && b & L::VERB == 0 && xw.ends_with('s') && b & L::PLURAL == 0)
                        || (b & L::PAST != 0 && b & L::VERB == 0)
                        || past_only(&xw).is_some();
                if wrong {
                    if let Some(base) = s.lex.verb_base(&xw) {
                        if base != xw {
                            let (a, e) = s.span(x);
                            cx.push(
                                "verb_form",
                                a,
                                e,
                                format!("After \"{}\", use the base form \"{base}\".", s.surface(i)),
                                vec![match_case(&s.surface(x), &base)],
                            );
                        }
                    }
                }
            }
            Tag::Have | Tag::Be => {
                if s.is(i, &["having", "being", "'s"]) {
                    continue;
                }
                let x = s.skip_adv(i + 1);
                if !s.word(x) {
                    continue;
                }
                let xw = s.w(x).to_string();
                let mut fix: Option<String> = past_only(&xw).map(str::to_string);
                if tg == Tag::Have && fix.is_none() && !s.is(i, &["had"]) {
                    // "have make several changes"
                    if let Some((b, _, pp)) = lexicon::IRREGULAR.iter().find(|(b, _, _)| *b == xw) {
                        let pp0 = pp.split('|').next().unwrap_or(pp);
                        if pp0 != *b
                            && matches!(
                                s.tag(x + 1),
                                Tag::Det | Tag::Poss | Tag::Num | Tag::Adj | Tag::Plural
                            )
                            && !matches!(*b, "do" | "let" | "have" | "be" | "get")
                        {
                            fix = Some(pp0.to_string());
                        }
                    }
                }
                if let Some(f) = fix {
                    let (a, e) = s.span(x);
                    let msg = if tg == Tag::Have {
                        format!("After \"{}\", use the participle \"{f}\".", s.surface(i))
                    } else {
                        format!(
                            "After \"{}\", use the participle \"{f}\" (\"{}\" is the past tense).",
                            s.surface(i),
                            s.surface(x)
                        )
                    };
                    cx.push("verb_form", a, e, msg, vec![match_case(&s.surface(x), &f)]);
                }
            }
            _ => {}
        }
    }
}

impl S<'_> {
    /// The previous token that is not an adverb or "not".
    fn skip_back(&self, mut i: usize) -> usize {
        while i > 0 {
            i -= 1;
            if !matches!(self.tag(i), Tag::Adv | Tag::Neg) {
                return i;
            }
        }
        0
    }
}

// ---------------------------------------------------------------------------------------------
// there / their / they're, your / you're, its / it's

fn finite_at(s: &S<'_>, i: usize) -> bool {
    matches!(
        s.tag(i),
        Tag::Be | Tag::Have | Tag::Modal | Tag::VerbS | Tag::Past | Tag::Do
    ) || (s.word(i) && s.bits(i) & (L::VERB_S | L::PAST) != 0 && s.bits(i) & L::NOMINAL == 0)
}

/// After a noun (or a noun compound) starting at `i`, the next token is a finite verb.
fn noun_then_verb(s: &S<'_>, i: usize) -> bool {
    let mut j = i;
    while s.nominal_any(j + 1) && s.word(j + 1) && !finite_at(s, j + 1) {
        j += 1;
    }
    finite_at(s, j + 1) || (s.word(j + 1) && s.bits(j + 1) & L::VERB != 0 && s.bits(j + 1) & L::NOMINAL == 0)
}

fn there_their(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        let x = i + 1;
        if !s.word(x) {
            continue;
        }
        let xw = s.w(x);
        let sur = s.surface(i);
        if w == "their"
            && (matches!(s.tag(x), Tag::Be | Tag::Modal)
                || (s.is(x, &["has", "have", "had"]) && s.is(x + 1, &["been"])))
        {
            let (a, b) = s.span(i);
            cx.push(
                "there_their",
                a,
                b,
                format!(
                    "\"{sur}\" shows possession; to say something exists, write \"there\" (there {xw}…)."
                ),
                vec![match_case(&sur, "there")],
            );
        } else if w == "there" {
            let prev = i.checked_sub(1);
            let blocked = prev.is_some_and(|p| {
                matches!(s.tag(p), Tag::Be | Tag::Have | Tag::Modal)
                    || s.is(
                        p,
                        &[
                            "from", "over", "in", "out", "up", "down", "here", "get", "got", "go", "went",
                            "stay", "stayed", "live", "lived", "back", "near", "than", "and", "or",
                        ],
                    )
            });
            let after_verb = prev.is_some_and(|p| matches!(s.tag(p), Tag::Past | Tag::VerbS | Tag::Verb))
                && s.nominal_any(x)
                && s.tag(x) != Tag::Adj
                && s.bits(x) & L::ADJ == 0;
            let possessive_next = after_verb
                || s.is(x, &["own"])
                || (s.nominal_only(x) && !s.is(x, &["exists", "lies", "remains", "appears", "seems"]))
                || (s.word(x)
                    && s.bits(x) & L::PLURAL != 0
                    && s.bits(x) & L::VERB_S != 0
                    && (finite_at(s, x + 1) || s.tag(x + 1) == Tag::Verb));
            if !blocked && possessive_next && s.tag(x) != Tag::Proper {
                let (a, b) = s.span(i);
                cx.push(
                    "there_their",
                    a,
                    b,
                    format!("Before a noun, the possessive is \"their\" (their {xw})."),
                    vec![match_case(&sur, "their")],
                );
            }
        } else if (w == "they're" || w == "they\u{2019}re")
            && (s.is(x, &["own"]) || (s.nominal_any(x) && s.tag(x) != Tag::Adj && noun_then_verb(s, x)))
        {
            {
                let (a, b) = s.span(i);
                cx.push(
                    "there_their",
                    a,
                    b,
                    format!("\"{sur}\" means \"they are\"; before a noun the possessive is \"their\"."),
                    vec![match_case(&sur, "their")],
                );
            }
        }
    }
}

const PERSON_PLURALS: &[&str] = &[
    "students",
    "teachers",
    "researchers",
    "participants",
    "people",
    "children",
    "adults",
    "parents",
    "authors",
    "readers",
    "experts",
    "members",
    "friends",
    "colleagues",
    "scientists",
    "scholars",
    "pupils",
    "patients",
];

fn your_youre(cx: &mut Ctx<'_>, s: &S<'_>) {
    const PREDICATE: &[&str] = &[
        "a",
        "an",
        "the",
        "aware",
        "sure",
        "right",
        "wrong",
        "welcome",
        "able",
        "unable",
        "likely",
        "unlikely",
        "ready",
        "finished",
        "done",
        "going",
        "not",
        "being",
        "allowed",
        "expected",
        "required",
        "supposed",
        "correct",
        "eligible",
        "entitled",
        "free",
        "responsible",
        "also",
        "still",
        "already",
    ];
    for i in 0..s.len() {
        let w = s.w(i);
        let x = i + 1;
        if !s.word(x) {
            continue;
        }
        let sur = s.surface(i);
        if w == "your" {
            let ing_object = s.w(x).ends_with("ing")
                && s.bits(x) & L::ING != 0
                && matches!(s.tag(x + 1), Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj);
            if s.is(x, PREDICATE) || ing_object {
                let (a, b) = s.span(i);
                cx.push(
                    "your_youre",
                    a,
                    b,
                    "\"Your\" shows possession; \"you're\" means \"you are\".",
                    vec![match_case(&sur, "you are"), match_case(&sur, "you're")],
                );
            }
        } else if w == "you're" || w == "you\u{2019}re" {
            let noun_next = s.is(x, &["own"])
                || (s.nominal_only(x) && !s.is(x, PERSON_PLURALS))
                || (s.nominal_any(x) && s.tag(x) != Tag::Adj && noun_then_verb(s, x))
                || (s.nominal_any(x)
                    && s.tag(x) != Tag::Adj
                    && s.nominal_any(x + 1)
                    && (s.punct(x + 2) || s.tag(x + 2) == Tag::Prep));
            if noun_next {
                let (a, b) = s.span(i);
                cx.push(
                    "your_youre",
                    a,
                    b,
                    "\"You're\" means \"you are\"; before a noun the possessive is \"your\".",
                    vec![match_case(&sur, "your")],
                );
            }
        }
    }
}

fn its(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        let x = i + 1;
        if !s.word(x) {
            continue;
        }
        let sur = s.surface(i);
        if w == "its" {
            let adj_then = s.tag(x) == Tag::Adj
                && s.bits(x) & L::NOMINAL == 0
                && (s.is(x + 1, &["to", "that", "for", "whether"]) || s.punct(x + 1));
            if s.is(
                x,
                &[
                    "a", "an", "the", "not", "never", "been", "being", "going", "also", "no",
                ],
            ) || adj_then
            {
                let (a, b) = s.span(i);
                let want = if s.is(x, &["been"]) { "it has" } else { "it is" };
                cx.push(
                    "its_its",
                    a,
                    b,
                    format!("Did you mean \"{want}\"? \"Its\" shows possession."),
                    vec![match_case(&sur, want)],
                );
            }
        } else if w == "it's" || w == "it\u{2019}s" {
            let noun = s.is(x, &["own"])
                || (s.nominal_only(x) && !s.is(x + 1, &["who", "that", "which"]))
                || (s.nominal_any(x)
                    && s.tag(x) != Tag::Adj
                    && s.bits(x) & L::ADJ == 0
                    && !s.is(
                        x,
                        &[
                            "time", "worth", "fun", "part", "home", "here", "there", "enough", "okay",
                            "high", "nice", "news", "true", "up", "over", "done", "possible", "ok", "best",
                            "like", "one", "about", "because",
                        ],
                    )
                    && (s.tag(x + 1) == Tag::Prep || s.punct(x + 1)));
            if noun {
                let (a, b) = s.span(i);
                cx.push(
                    "its_its",
                    a,
                    b,
                    "Possession is \"its\", without an apostrophe.",
                    vec![match_case(&sur, "its")],
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// then / than, affect / effect

fn comparative(s: &S<'_>, i: usize) -> bool {
    s.is(
        i,
        &[
            "more", "less", "fewer", "rather", "other", "better", "worse", "else", "greater", "higher",
            "lower",
        ],
    ) || (s.word(i) && s.bits(i) & L::COMPAR != 0 && s.w(i).ends_with("er"))
}

fn then_than(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        if s.w(i) == "then" && i > 0 && !s.punct(i + 1) {
            // a comparison within three words before: "more quickly then", "higher then"
            let lo = i.saturating_sub(4);
            if (lo..i).any(|j| comparative(s, j) && (j + 1..i).all(|m| s.word(m) && !finite_at(s, m)))
                && !s.is(i - 1, &["and", "but"])
            {
                let (a, b) = s.span(i);
                cx.push(
                    "then_than",
                    a,
                    b,
                    "In a comparison, use \"than\".",
                    vec![match_case(&s.surface(i), "than")],
                );
            }
        }
        if s.w(i) == "than" {
            let after_break = i == first_word(s)
                || matches!(s.tag(i.saturating_sub(1)), Tag::Punct(',' | ';'))
                || s.is(i.saturating_sub(1), &["and"]);
            let compared_before = (0..i).any(|j| {
                comparative(s, j) || s.is(j, &["different", "rather", "other", "prefer", "preferable"])
            });
            if after_break && !compared_before {
                let (a, b) = s.span(i);
                cx.push(
                    "then_than",
                    a,
                    b,
                    "For a sequence (first this, then that), use \"then\".",
                    vec![match_case(&s.surface(i), "then")],
                );
            }
        }
    }
}

fn affect_effect(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        let sur = s.surface(i);
        let prev = if i > 0 {
            s.tag(s.skip_back(i))
        } else {
            Tag::Punct('.')
        };
        match w {
            "effect" => {
                let verb_ctx = matches!(
                    prev,
                    Tag::Modal | Tag::To | Tag::Subj | Tag::Neg | Tag::Plural | Tag::Do
                ) || (i > 0 && s.tag(i - 1) == Tag::Neg);
                let object = matches!(
                    s.tag(i + 1),
                    Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Adj | Tag::Proper
                );
                let change = (i + 1..(i + 4).min(s.len())).any(|j| {
                    s.is(
                        j,
                        &[
                            "change",
                            "changes",
                            "reform",
                            "reforms",
                            "improvement",
                            "improvements",
                            "transformation",
                        ],
                    )
                });
                if verb_ctx && object && !change {
                    let (a, b) = s.span(i);
                    cx.push(
                        "affect_effect",
                        a,
                        b,
                        "As a verb meaning \"to influence\", the word is \"affect\" (\"to effect\" means to bring about).",
                        vec![match_case(&sur, "affect")],
                    );
                }
            }
            "effected" | "effecting" => {
                let change = (i + 1..(i + 4).min(s.len()))
                    .any(|j| s.is(j, &["change", "changes", "reform", "reforms"]));
                if (w == "effected" && s.is(i + 1, &["by"]))
                    || (w == "effecting"
                        && !change
                        && matches!(s.tag(i + 1), Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural))
                {
                    let (a, b) = s.span(i);
                    let want = if w == "effected" { "affected" } else { "affecting" };
                    cx.push(
                        "affect_effect",
                        a,
                        b,
                        "To influence something is to \"affect\" it.",
                        vec![match_case(&sur, want)],
                    );
                }
            }
            "affect" | "affects" => {
                let noun_ctx =
                    matches!(prev, Tag::Det | Tag::Poss | Tag::Adj) || s.is(i.saturating_sub(1), &["side"]);
                let psych = s.is(
                    i.saturating_sub(1),
                    &[
                        "positive", "negative", "flat", "blunted", "high", "low", "trait", "state",
                    ],
                );
                let after = s.is(i + 1, &["of", "on", "upon"])
                    || (!psych && (s.punct(i + 1) || matches!(s.tag(i + 1), Tag::Be)))
                    || s.is(i.saturating_sub(1), &["side"]);
                if noun_ctx && after {
                    let (a, b) = s.span(i);
                    let want = if w == "affect" { "effect" } else { "effects" };
                    cx.push(
                        "affect_effect",
                        a,
                        b,
                        "As a noun meaning a result, the word is \"effect\".",
                        vec![match_case(&sur, want)],
                    );
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Articles, countable and uncountable nouns

/// Nouns English treats as uncountable (no "a", no plural, "less" not "fewer").
pub const MASS: &[&str] = &[
    "advice",
    "information",
    "evidence",
    "equipment",
    "furniture",
    "homework",
    "luggage",
    "baggage",
    "feedback",
    "research",
    "progress",
    "software",
    "machinery",
    "funding",
    "money",
    "knowledge",
    "traffic",
    "health",
    "water",
    "electricity",
    "pollution",
    "access",
    "guidance",
    "training",
    "support",
    "awareness",
    "attention",
    "time",
    "work",
    "information",
    "staff",
    "behaviour",
    "behavior",
    "wealth",
    "income",
    "space",
    "data",
];
const NOT_MISSING_ARTICLE: &[&str] = &[
    "part",
    "home",
    "time",
    "evidence",
    "cause",
    "need",
    "room",
    "reason",
    "president",
    "head",
    "chair",
    "director",
    "dean",
    "captain",
    "chief",
    "editor",
    "proof",
    "fun",
    "nonsense",
    "money",
    "information",
    "research",
    "work",
    "water",
    "practice",
    "enough",
    "key",
    "subject",
    "case",
    "true",
    "law",
    "school",
    "church",
    "college",
    "university",
    "hospital",
    "prison",
    "court",
    "bed",
    "class",
    "lunch",
    "dinner",
    "breakfast",
    "chance",
    "way",
    "use",
    "help",
    "progress",
    "able",
    "worth",
    "due",
    "like",
    "kind",
    "sort",
    "one",
    "none",
    "more",
    "less",
    "most",
    "least",
    "able",
    "sex",
    "gender",
    "age",
    "debate",
    "consensus",
    "agreement",
    "opinion",
    "support",
    "concern",
    "interest",
    "importance",
    "value",
    "risk",
    "power",
    "control",
];

fn mass_like(w: &str) -> bool {
    MASS.contains(&w)
        || [
            "ness", "ity", "tion", "sion", "ment", "ance", "ence", "ism", "ship", "ure", "ing", "cy", "ty",
            "ics", "dom", "hood",
        ]
        .iter()
        .any(|e| w.ends_with(e))
}

fn articles(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        // "an advice", "an information"
        if (w == "a" || w == "an")
            && s.is(
                i + 1,
                &[
                    "advice",
                    "information",
                    "evidence",
                    "equipment",
                    "furniture",
                    "homework",
                    "luggage",
                    "baggage",
                    "feedback",
                    "progress",
                    "software",
                    "machinery",
                    "research",
                ],
            )
        {
            let n = i + 1;
            if s.nominal_any(n + 1) || s.is(n + 1, &["-"]) {
                continue; // "a research project"
            }
            let (a, b) = s.range(i, n);
            let noun = s.surface(n);
            cx.push(
                "article",
                a,
                b,
                format!("\"{noun}\" cannot be counted, so it takes no \"a\" or \"an\"."),
                vec![
                    noun.clone(),
                    format!("{} {noun}", match_case(&s.surface(i), "some")),
                ],
            );
            continue;
        }
        // "the most of the participants" → "most of"
        if w == "the" && s.is(i + 1, &["most"]) && s.is(i + 2, &["of"]) {
            let (a, b) = s.range(i, i + 1);
            cx.push(
                "article",
                a,
                b,
                "\"Most of\" takes no \"the\".",
                vec![match_case(&s.surface(i), "most")],
            );
            continue;
        }
        // "the both groups" → "both groups"
        if w == "the" && s.is(i + 1, &["both"]) {
            let (a, b) = s.range(i, i + 1);
            cx.push(
                "article",
                a,
                b,
                "\"Both\" comes before \"the\" (both the groups) or stands alone.",
                vec![match_case(&s.surface(i), "both")],
            );
            continue;
        }
        // "is student at", "was difficult task for": a singular countable noun needs an article.
        if s.is(i, &["is", "was"])
            && i > 0
            && matches!(s.tag(i - 1), Tag::Subj | Tag::Noun | Tag::Proper | Tag::Det)
        {
            let mut j = i + 1;
            let mut adjs = 0;
            while s.word(j) && s.tag(j) == Tag::Adj && s.bits(j) & L::NOMINAL == 0 {
                j += 1;
                adjs += 1;
            }
            let b = s.bits(j);
            let noun = s.word(j)
                && b & L::NOUN != 0
                && b & L::PLURAL == 0
                && b & L::ADJ == 0
                && b & (L::PAST | L::PART | L::ING) == 0
                && (adjs > 0 || b & L::VERB == 0)
                && s.surface(j).chars().next().is_some_and(char::is_lowercase)
                && !NOT_MISSING_ARTICLE.contains(&s.w(j))
                && !mass_like(s.w(j));
            let after = s.tag(j + 1) == Tag::Prep
                || s.is(j + 1, &["at", "of", "for", "in", "on"])
                || s.tag(j + 1) == Tag::Punct('.');
            if noun && after && s.w(j).chars().count() > 2 {
                let first = i + 1;
                let (a, e) = s.range(first, j);
                let phrase: String = s.t.slice(a, e);
                let art = if crate::sound::vowel_sound(&phrase).unwrap_or(false) {
                    "an"
                } else {
                    "a"
                };
                let (sa, _) = s.span(i);
                cx.push(
                    "article",
                    sa,
                    e,
                    format!(
                        "A singular noun like \"{}\" usually needs \"a\", \"an\" or \"the\" here.",
                        s.surface(j)
                    ),
                    vec![format!("{} {art} {phrase}", s.surface(i))],
                );
            }
        }
    }
}

fn countable(cx: &mut Ctx<'_>, s: &S<'_>) {
    const NOT_COUNT_PLURALS: &[&str] = &[
        "data",
        "funds",
        "resources",
        "goods",
        "earnings",
        "savings",
        "damages",
        "means",
        "assets",
        "emissions",
        "news",
        "series",
        "species",
        "media",
        "costs",
        "wages",
        "taxes",
        "proceeds",
        "remains",
        "thanks",
    ];
    let plural_count = |j: usize| -> bool {
        s.word(j)
            && s.bits(j) & L::PLURAL != 0
            && s.bits(j) & L::NOUN == 0
            && s.w(j).ends_with('s')
            && !NOT_COUNT_PLURALS.contains(&s.w(j))
            || s.is(j, &["people", "children", "men", "women"])
    };
    for i in 0..s.len() {
        let w = s.w(i);
        let sur = s.surface(i);
        let n = i + 1;
        let (a, b) = s.span(i);
        if w == "less" && plural_count(n) && !s.is(n + 1, &["than"]) {
            cx.push(
                "less_fewer",
                a,
                b,
                format!(
                    "\"{}\" can be counted, so formal writing uses \"fewer\".",
                    s.surface(n)
                ),
                vec![match_case(&sur, "fewer")],
            );
        } else if w == "fewer" && s.is(n, MASS) && !s.is(n, &["staff", "data", "time", "work"]) {
            cx.push(
                "less_fewer",
                a,
                b,
                format!(
                    "\"{}\" is an amount, not a count, so it takes \"less\".",
                    s.surface(n)
                ),
                vec![match_case(&sur, "less")],
            );
        } else if w == "amount" && s.is(n, &["of"]) && plural_count(n + 1) {
            cx.push(
                "less_fewer",
                a,
                b,
                format!(
                    "\"{}\" can be counted: a \"number\" of them, not an \"amount\".",
                    s.surface(n + 1)
                ),
                vec![match_case(&sur, "number")],
            );
        } else if w == "much" && plural_count(n) && !s.is(i.saturating_sub(1), &["how", "very", "so", "too"])
        {
            cx.push(
                "less_fewer",
                a,
                b,
                format!("\"{}\" can be counted, so it takes \"many\".", s.surface(n)),
                vec![match_case(&sur, "many")],
            );
        } else if w == "little" && i > 0 && s.is(i - 1, &["very", "so", "too"]) && plural_count(n) {
            cx.push(
                "less_fewer",
                a,
                b,
                format!("\"{}\" can be counted, so it takes \"few\".", s.surface(n)),
                vec![match_case(&sur, "few")],
            );
        } else if w == "many"
            && s.is(
                n,
                &[
                    "information",
                    "evidence",
                    "research",
                    "advice",
                    "equipment",
                    "funding",
                    "money",
                    "knowledge",
                    "furniture",
                    "homework",
                    "feedback",
                    "progress",
                ],
            )
        {
            cx.push(
                "less_fewer",
                a,
                b,
                format!(
                    "\"{}\" is an amount, not a count, so it takes \"much\".",
                    s.surface(n)
                ),
                vec![match_case(&sur, "much")],
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Pronoun number

const INSTITUTIONS: &[&str] = &[
    "school",
    "university",
    "company",
    "country",
    "organisation",
    "organization",
    "institution",
    "firm",
    "hospital",
    "journal",
    "state",
    "city",
    "department",
    "college",
    "agency",
    "business",
    "nation",
];

fn pronoun_number(cx: &mut Ctx<'_>, s: &S<'_>) {
    for c in clause_starts(s) {
        let Some(np) = noun_phrase(s, c, false) else {
            continue;
        };
        let head_w = s.w(np.head).to_string();
        let each = s.is(c, &["each", "every"]) && INSTITUTIONS.contains(&head_w.as_str());
        if np.num != Num::Pl && !each {
            continue;
        }
        let mut j = np.end;
        while j < s.len() {
            let tg = s.tag(j);
            if matches!(tg, Tag::Sub | Tag::Wh | Tag::Punct(';' | ',' | ':')) || s.is(j, &["but", "while"]) {
                break;
            }
            if np.num == Num::Pl {
                // A singular noun or pronoun in between could be what the pronoun refers to.
                if matches!(tg, Tag::Noun | Tag::Proper)
                    || s.is(j, &["it", "he", "she", "him", "this", "that", "one"])
                {
                    break;
                }
                let found = if s.is(j, &["his"]) && s.is(j + 1, &["or"]) && s.is(j + 2, &["her"]) {
                    Some((j, j + 2, "his or her"))
                } else if s.is(j, &["its", "his"]) && s.nominal_any(j + 1) {
                    Some((j, j, ""))
                } else {
                    None
                };
                if let Some((a0, b0, what)) = found {
                    let (a, b) = s.range(a0, b0);
                    let shown = if what.is_empty() {
                        s.surface(a0)
                    } else {
                        what.to_string()
                    };
                    cx.push(
                        "pronoun_number",
                        a,
                        b,
                        format!(
                            "\"{shown}\" refers to one, but \"{}\" is plural.",
                            s.surface(np.head)
                        ),
                        vec![match_case(&shown, "their")],
                    );
                    break;
                }
            } else {
                if matches!(tg, Tag::Plural) {
                    break;
                }
                if s.is(j, &["their"]) && s.nominal_any(j + 1) {
                    let (a, b) = s.span(j);
                    cx.push(
                        "pronoun_number",
                        a,
                        b,
                        format!(
                            "\"{}\" is one {head_w}, so the possessive is \"its\".",
                            s.surface(np.head)
                        ),
                        vec![match_case(&s.surface(j), "its")],
                    );
                    break;
                }
            }
            j += 1;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Double negatives

fn negative(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    matches!(
        w,
        "not" | "never" | "no" | "nothing" | "nobody" | "nowhere" | "cannot"
    ) || (w.ends_with("n't") || w.ends_with("n\u{2019}t"))
}

fn double_negative(cx: &mut Ctx<'_>, s: &S<'_>) {
    let mut i = 0;
    while i < s.len() {
        if negative(s, i)
            && !(s.is(i, &["no"]) && s.is(i + 1, &["longer", "more", "less", "doubt", "sooner", "matter"]))
            && !s.is(i + 1, &["only", "just", "merely", "simply"])
        {
            let mut j = i + 1;
            while j < s.len() {
                if matches!(s.tag(j), Tag::Punct(_) | Tag::Sub | Tag::Wh)
                    || s.is(
                        j,
                        &["but", "or", "nor", "and", "because", "although", "unless", "to"],
                    )
                {
                    break;
                }
                if s.is(
                    j,
                    &[
                        "no", "nothing", "nobody", "nowhere", "none", "hardly", "scarcely", "barely", "never",
                    ],
                ) && !(s.is(j, &["no"]) && s.is(j + 1, &["longer", "more", "less", "doubt"]))
                {
                    let (a, b) = s.range(i, j);
                    cx.push(
                        "double_negative",
                        a,
                        b,
                        format!(
                            "\"{}\" and \"{}\" are both negative; together they cancel out.",
                            s.surface(i),
                            s.surface(j)
                        ),
                        vec![],
                    );
                    i = j;
                    break;
                }
                j += 1;
            }
        }
        i += 1;
    }
}

// ---------------------------------------------------------------------------------------------
// Commonly confused words

fn confusables(cx: &mut Ctx<'_>, s: &S<'_>) {
    let say = |cx: &mut Ctx<'_>, i: usize, want: &str, why: &str| {
        let (a, b) = s.span(i);
        let sur = s.surface(i);
        cx.push(
            "confusable",
            a,
            b,
            format!("\"{sur}\" is easily confused with \"{want}\": {why}"),
            vec![match_case(&sur, want)],
        );
    };
    for i in 0..s.len() {
        if !s.word(i) {
            continue;
        }
        let w = s.w(i).to_string();
        let prev = if i > 0 {
            s.tag(s.skip_back(i))
        } else {
            Tag::Punct('.')
        };
        let pw = if i > 0 {
            s.w(i - 1).to_string()
        } else {
            String::new()
        };
        let verb_slot = matches!(prev, Tag::Modal | Tag::To | Tag::Neg | Tag::Do);
        let object_next = matches!(
            s.tag(i + 1),
            Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Num | Tag::Adj | Tag::Proper
        );
        match w.as_str() {
            "loose" if verb_slot && object_next => say(
                cx,
                i,
                "lose",
                "to \"lose\" something is to no longer have it; \"loose\" means not tight.",
            ),
            "lose"
                if s.is(
                    i.saturating_sub(1),
                    &["too", "so", "very", "quite", "rather", "more"],
                ) && !object_next =>
            {
                say(
                    cx,
                    i,
                    "loose",
                    "\"loose\" means not tight or not precise; to \"lose\" is to no longer have.",
                )
            }
            "except" if verb_slot && object_next => say(
                cx,
                i,
                "accept",
                "to \"accept\" is to agree to or receive; \"except\" means apart from.",
            ),
            "accept"
                if (s.is(i + 1, &["one", "two", "three", "four", "five"]) && finite_at(s, i + 2))
                    || (s.is(i + 1, &["for"])
                        && !s.is(i + 2, &["publication", "review", "consideration", "payment"])) =>
            {
                say(
                    cx,
                    i,
                    "except",
                    "\"except\" means apart from; to \"accept\" is to agree to or receive.",
                )
            }
            "principle" if s.nominal_any(i + 1) && !s.is(i + 1, &["of"]) && s.tag(i + 1) != Tag::Prep => say(
                cx,
                i,
                "principal",
                "\"principal\" means main; a \"principle\" is a rule or belief.",
            ),
            "principal"
                if s.is(i + 1, &["of"])
                    && s.word(i + 2)
                    && s.tag(i + 2) != Tag::Det
                    && mass_like(s.w(i + 2)) =>
            {
                say(
                    cx,
                    i,
                    "principle",
                    "a \"principle\" is a rule or belief; \"principal\" means main (or a head teacher).",
                )
            }
            "compliment" | "compliments"
                if i > 0
                    && s.is(
                        i - 1,
                        &[
                            "data",
                            "interviews",
                            "methods",
                            "results",
                            "findings",
                            "approaches",
                            "approach",
                            "survey",
                            "surveys",
                            "measures",
                            "sources",
                            "models",
                            "techniques",
                            "analyses",
                            "observations",
                            "studies",
                            "method",
                            "analysis",
                            "study",
                        ],
                    )
                    && (object_next || s.is(i + 1, &["each"])) =>
            {
                let want = if w.ends_with('s') {
                    "complements"
                } else {
                    "complement"
                };
                say(
                    cx,
                    i,
                    want,
                    "to \"complement\" is to complete or go well with; a \"compliment\" is praise.",
                )
            }
            "complement"
                if s.is(i.saturating_sub(1), &["a"])
                    && (0..i).any(|j| {
                        s.is(
                            j,
                            &[
                                "paid", "pay", "pays", "paying", "received", "receive", "gave", "give",
                            ],
                        )
                    }) =>
            {
                say(
                    cx,
                    i,
                    "compliment",
                    "a \"compliment\" is praise; to \"complement\" is to complete.",
                )
            }
            "weather"
                if s.is(
                    i.saturating_sub(1),
                    &[
                        "unclear",
                        "clear",
                        "uncertain",
                        "know",
                        "knows",
                        "ask",
                        "asked",
                        "asks",
                        "determine",
                        "decide",
                        "decided",
                        "examine",
                        "examined",
                        "test",
                        "tested",
                        "see",
                        "consider",
                        "considered",
                        "investigate",
                        "investigated",
                        "assess",
                        "assessed",
                        "about",
                        "wonder",
                        "doubt",
                        "establish",
                        "explore",
                        "explored",
                        "question",
                    ],
                ) && (matches!(
                    s.tag(i + 1),
                    Tag::Det | Tag::Subj | Tag::Pron | Tag::Poss | Tag::There
                ) || s.is(i + 1, &["or", "to"])) =>
            {
                say(
                    cx,
                    i,
                    "whether",
                    "\"whether\" introduces alternatives; \"weather\" is rain and sun.",
                )
            }
            "who's" | "who\u{2019}s"
                if s.nominal_any(i + 1)
                    && s.tag(i + 1) != Tag::Adj
                    && (s.nominal_only(i + 1) || noun_then_verb(s, i + 1)) =>
            {
                say(
                    cx,
                    i,
                    "whose",
                    "\"whose\" shows possession; \"who's\" means \"who is\".",
                )
            }
            "whose"
                if matches!(s.tag(i + 1), Tag::Be | Tag::Modal)
                    || s.is(
                        i + 1,
                        &["responsible", "going", "been", "able", "likely", "aware"],
                    ) =>
            {
                say(
                    cx,
                    i,
                    "who's",
                    "\"who's\" means \"who is\"; \"whose\" shows possession.",
                )
            }
            "to" if i > 0
                && matches!(s.tag(s.skip_back(i)), Tag::Be)
                && s.bits(i + 1) & L::ADJ != 0
                && s.bits(i + 1) & L::VERBAL == 0
                && (s.is(i + 2, &["to", "for"]) || s.punct(i + 2)) =>
            {
                say(
                    cx,
                    i,
                    "too",
                    "\"too\" means excessively or also; \"to\" is a preposition.",
                )
            }
            "lead"
                if i > 0
                    && matches!(s.tag(i - 1), Tag::Noun)
                    && s.is(i + 1, &["to"])
                    && (i + 2..s.len()).any(|j| s.tag(j) == Tag::Num) =>
            {
                say(cx, i, "led", "the past tense of \"lead\" is \"led\".")
            }
            "past"
                if i > 0
                    && matches!(s.tag(i - 1), Tag::Subj | Tag::Plural | Tag::Proper | Tag::Noun)
                    && matches!(s.tag(i + 1), Tag::Det | Tag::Poss) =>
            {
                if !(0..i).any(|j| finite_at(s, j)) {
                    say(
                        cx,
                        i,
                        "passed",
                        "\"passed\" is the past tense of \"pass\"; \"past\" means before now or beyond.",
                    )
                }
            }
            "site" | "sited" if verb_slot && object_next => say(
                cx,
                i,
                "cite",
                "to \"cite\" a source is to name it; a \"site\" is a place.",
            ),
            "discreet"
                if s.is(
                    i + 1,
                    &[
                        "variable",
                        "variables",
                        "time",
                        "categories",
                        "category",
                        "values",
                        "value",
                        "data",
                        "units",
                        "unit",
                        "steps",
                        "event",
                        "events",
                        "choice",
                        "choices",
                        "outcome",
                        "outcomes",
                        "distribution",
                        "distributions",
                        "set",
                        "sets",
                        "states",
                        "groups",
                        "stages",
                        "components",
                        "elements",
                    ],
                ) =>
            {
                say(
                    cx,
                    i,
                    "discrete",
                    "\"discrete\" means separate or distinct; \"discreet\" means tactful.",
                )
            }
            "illicit" if verb_slot => say(
                cx,
                i,
                "elicit",
                "to \"elicit\" is to draw out; \"illicit\" means illegal.",
            ),
            "precede" | "precedes" | "preceded" if s.is(i + 1, &["to", "with"]) => {
                let want = match w.as_str() {
                    "precedes" => "proceeds",
                    "preceded" => "proceeded",
                    _ => "proceed",
                };
                say(
                    cx,
                    i,
                    want,
                    "to \"proceed\" is to go on; to \"precede\" is to come before.",
                )
            }
            "proceeded" if s.is(i + 1, &["by"]) => say(
                cx,
                i,
                "preceded",
                "to be \"preceded\" is to have something come before.",
            ),
            "adverse" if s.is(i + 1, &["to"]) && i > 0 && matches!(s.tag(i - 1), Tag::Be | Tag::Adv) => say(
                cx,
                i,
                "averse",
                "\"averse to\" means unwilling; \"adverse\" means harmful.",
            ),
            "advise"
                if matches!(prev, Tag::Det | Tag::Poss | Tag::Adj)
                    && !matches!(
                        s.tag(i + 1),
                        Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj | Tag::Plural
                    ) =>
            {
                say(cx, i, "advice", "\"advice\" is the noun; \"advise\" is the verb.")
            }
            "advice" if verb_slot && object_next => {
                say(cx, i, "advise", "\"advise\" is the verb; \"advice\" is the noun.")
            }
            "breath" if verb_slot => say(
                cx,
                i,
                "breathe",
                "\"breathe\" is the verb; \"breath\" is the noun.",
            ),
            "breathe" if matches!(prev, Tag::Det | Tag::Poss | Tag::Adj) => say(
                cx,
                i,
                "breath",
                "\"breath\" is the noun; \"breathe\" is the verb.",
            ),
            "quite"
                if i > 0
                    && matches!(s.tag(i - 1), Tag::Be)
                    && (s.punct(i + 1) || s.tag(i + 1) == Tag::Prep) =>
            {
                say(
                    cx,
                    i,
                    "quiet",
                    "\"quiet\" means silent; \"quite\" means fairly or completely.",
                )
            }
            "council"
                if [
                    "offered", "offer", "offers", "provide", "provided", "provides", "gave", "give", "gives",
                    "seek", "sought", "seeking", "legal",
                ]
                .contains(&pw.as_str()) =>
            {
                say(
                    cx,
                    i,
                    "counsel",
                    "\"counsel\" is advice; a \"council\" is a group that governs or advises.",
                )
            }
            "everyday" if s.punct(i + 1) => say(
                cx,
                i,
                "every day",
                "\"every day\" means each day; \"everyday\" (one word) means ordinary.",
            ),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Sentence shape: comma splices, fused sentences, fragments

/// A subject and a finite verb starting at `i`; returns the verb's position.
fn clause_at(s: &S<'_>, i: usize) -> Option<usize> {
    let mut j = s.skip_adv_only(i);
    let demonstrative = s.is(j, &["this", "these", "those", "that"])
        && (finite_at(s, s.skip_adv(j + 1))
            || (s.is(j, &["these", "those"]) && s.tag(s.skip_adv(j + 1)) == Tag::Verb));
    let subject_end = if matches!(s.tag(j), Tag::Subj | Tag::There) || demonstrative {
        j + 1
    } else if s.tag(j) == Tag::Proper && !s.is(j, &["I"]) {
        let mut e = j + 1;
        while s.tag(e) == Tag::Proper {
            e += 1;
        }
        e
    } else if matches!(s.tag(j), Tag::Det | Tag::Poss) {
        noun_phrase(s, j, false)?.end
    } else {
        return None;
    };
    j = s.skip_adv(subject_end);
    let v = j;
    if matches!(
        s.tag(v),
        Tag::Be | Tag::Have | Tag::Do | Tag::Modal | Tag::VerbS | Tag::Past
    ) || (s.tag(v) == Tag::Verb && s.bits(v) & L::VERB != 0 && !matches!(s.tag(i), Tag::Det)
        || (s.tag(v) == Tag::Verb && matches!(s.tag(subject_end - 1), Tag::Plural | Tag::Subj)))
    {
        return Some(v);
    }
    None
}

impl S<'_> {
    /// Skip a linking adverb that can open a clause ("therefore", "however").
    fn skip_adv_only(&self, mut i: usize) -> usize {
        while i < self.len()
            && self.is(
                i,
                &[
                    "therefore",
                    "however",
                    "thus",
                    "hence",
                    "consequently",
                    "instead",
                    "moreover",
                    "furthermore",
                ],
            )
        {
            i += 1;
        }
        i
    }
}

fn has_finite(s: &S<'_>, a: usize, b: usize) -> bool {
    (a..b).any(|j| {
        matches!(
            s.tag(j),
            Tag::Be | Tag::Have | Tag::Do | Tag::Modal | Tag::VerbS | Tag::Past
        ) || (s.tag(j) == Tag::Verb && j > a && matches!(s.tag(j - 1), Tag::Subj | Tag::Plural | Tag::Noun))
    })
}

fn comma_splice(cx: &mut Ctx<'_>, s: &S<'_>) {
    let start = first_word(s);
    if matches!(
        s.tag(start),
        Tag::Sub | Tag::Wh | Tag::Have | Tag::Be | Tag::Do | Tag::Modal | Tag::Ing | Tag::Part
    ) || s.is(
        start,
        &[
            "after", "before", "until", "since", "despite", "given", "as", "the",
        ],
    ) && s.is(
        start + 1,
        &[
            "more", "less", "fewer", "after", "before", "until", "since", "despite", "given", "as",
        ],
    ) || s.is(
        start,
        &["after", "before", "until", "since", "despite", "given", "as"],
    ) {
        return;
    }
    let mut clause_from = start;
    for c in 0..s.len() {
        if s.tag(c) == Tag::Punct(';') {
            clause_from = c + 1;
        }
        if s.tag(c) != Tag::Punct(',') {
            continue;
        }
        let before = clause_from..c;
        if before.len() < 3 || !has_finite(s, clause_from, c) {
            continue;
        }
        if (clause_from..c).any(|j| matches!(s.tag(j), Tag::Sub | Tag::Wh))
            || s.is(
                c.saturating_sub(1),
                &[
                    "said",
                    "says",
                    "wrote",
                    "writes",
                    "argued",
                    "argues",
                    "asked",
                    "noted",
                    "explained",
                    "replied",
                    "stated",
                ],
            )
        {
            continue;
        }
        // "X, Y, and Z": a list of clauses.
        if (c + 1..s.len()).any(|j| s.tag(j) == Tag::Punct(',') && s.is(j + 1, &["and", "or", "but"])) {
            continue;
        }
        if matches!(s.tag(c + 1), Tag::Conj | Tag::Sub | Tag::Wh) || s.punct(c + 1) {
            continue;
        }
        if let Some(v) = clause_at(s, c + 1) {
            // a parenthetical: ", however," / ", it seems,"
            if s.tag(v + 1) == Tag::Punct(',') && v == c + 2 {
                continue;
            }
            let (a, _) = s.span(c);
            let e = s.span(c + 1).1;
            let next = s.surface(c + 1);
            cx.push(
                "comma_splice",
                a,
                e,
                "A comma joins two complete sentences here.",
                vec![
                    format!(
                        "; {}",
                        if next == "I" {
                            next.clone()
                        } else {
                            next.to_lowercase()
                        }
                    ),
                    format!(". {}", match_case("A", &next)),
                ],
            );
        }
    }
}

/// Two sentences run together with no punctuation: "…in three waves the first wave took place…".
fn fused(cx: &mut Ctx<'_>, s: &S<'_>) {
    let words = (0..s.len()).filter(|&i| s.word(i)).count();
    let start = first_word(s);
    if words < 10 || s.tag(start) == Tag::Sub || (s.is(start, &["the"]) && comparative(s, start + 1)) {
        return;
    }
    let mut reported = false;
    for p in start + 2..s.len() {
        let prev = s.tag(p - 1);
        let nominal_ing = prev == Tag::Ing && s.bits(p - 1) & L::NOMINAL != 0;
        if !(matches!(prev, Tag::Noun | Tag::Plural | Tag::Proper | Tag::Num | Tag::Adv) || nominal_ing)
            || s.is(p - 1, &["that", "there"])
        {
            continue;
        }
        if !matches!(s.tag(p), Tag::Subj | Tag::Det)
            || s.is(
                p,
                &[
                    "you", "no", "all", "both", "each", "more", "less", "most", "many", "much", "few",
                    "several", "such", "other", "another", "any", "some", "enough",
                ],
            )
        {
            continue;
        }
        let seg_start = (start..p)
            .rev()
            .find(|&j| matches!(s.tag(j), Tag::Punct(_)))
            .map_or(start, |j| j + 1);
        if !has_finite(s, seg_start, p) {
            continue;
        }
        // that-less complements after "told the students it was…", "showed".
        if (start..p).any(|j| {
            s.is(
                j,
                &[
                    "told",
                    "tell",
                    "tells",
                    "showed",
                    "show",
                    "shows",
                    "reminded",
                    "informed",
                    "warned",
                    "assured",
                    "taught",
                    "convinced",
                    "said",
                    "says",
                    "think",
                    "thought",
                    "believe",
                    "believed",
                    "found",
                    "argue",
                    "argued",
                    "argues",
                    "suggest",
                    "suggests",
                    "suggested",
                    "know",
                    "knew",
                    "felt",
                ],
            )
        }) {
            continue;
        }
        let Some(v) = clause_at(s, p) else { continue };
        // A relative clause without "that": "the evidence they found was weak".
        if finite_at(s, v + 1) {
            continue;
        }
        let (a, b) = s.range(start, s.len() - 1);
        let next = s.surface(p);
        let at = s.span(p).0;
        cx.push(
            "run_on",
            a,
            b,
            format!("Two sentences run together before \"{next}\" with no punctuation between them."),
            vec![],
        );
        let _ = at;
        reported = true;
        break;
    }
    if !reported {
        let ands = (0..s.len()).filter(|&i| s.is(i, &["and", "so", "but"])).count();
        let inner = (0..s.len())
            .filter(|&i| {
                matches!(
                    s.tag(i),
                    Tag::Punct(',' | ';' | ':' | '(' | '\u{2014}' | '\u{2013}')
                )
            })
            .count();
        if words >= 28 && ands >= 3 && inner == 0 {
            let (a, b) = s.range(start, s.len() - 1);
            cx.push(
                "run_on",
                a,
                b,
                format!("{words} words joined by \"and\", \"so\" or \"but\" with no other punctuation."),
                vec![],
            );
        }
    }
}

fn fragment(cx: &mut Ctx<'_>, s: &S<'_>) {
    let start = first_word(s);
    let words = (0..s.len()).filter(|&i| s.word(i)).count();
    if words < 3 || start >= s.len() {
        return;
    }
    let last = s.len() - 1;
    if s.tag(last) != Tag::Punct('.') {
        return;
    }
    if (0..s.len()).any(|i| {
        matches!(s.tag(i), Tag::Punct('=' | ':' | '"' | '\u{201C}')) || s.t.toks[s.k[i]].kind == Tk::Link
    }) {
        return;
    }
    let sub_start = s.is(
        start,
        &[
            "if", "when", "whenever", "unless", "once", "whereas", "because", "although", "though", "since",
            "while",
        ],
    );
    let no_comma = !(0..s.len()).any(|i| matches!(s.tag(i), Tag::Punct(',' | ';')));
    let which = s.is(start, &["which"]);
    let verbless = !(start..s.len()).any(|i| {
        matches!(
            s.tag(i),
            Tag::Be | Tag::Have | Tag::Do | Tag::Modal | Tag::VerbS | Tag::Past | Tag::Verb
        ) || (s.word(i) && s.bits(i) & (L::VERB_S | L::PAST) != 0 && s.bits(i) & L::NOMINAL == 0)
    });
    if (sub_start && no_comma && words <= 15) || which || verbless {
        let (a, b) = s.range(start, last);
        let msg = if verbless {
            "This has no main verb, so it reads as part of a sentence."
        } else {
            "This reads as part of a sentence: it has no main clause."
        };
        cx.push("fragment", a, b, msg, vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use csm::{DocumentStyle, WritingBlockKind};

    /// `FOLIO_TAGS="sentence" cargo test -p prose debug_tags -- --nocapture` prints the tags.
    #[test]
    fn debug_tags() {
        let Ok(text) = std::env::var("FOLIO_TAGS") else {
            return;
        };
        for line in text.split('|') {
            let t = Text::new(line);
            let g = tagger::tag(&t);
            let v: Vec<String> = t
                .toks
                .iter()
                .enumerate()
                .filter(|(_, k)| !matches!(k.kind, Tk::Space))
                .map(|(i, _)| format!("{}/{:?}", t.tok_str(i), g[i].tag))
                .collect();
            eprintln!("{}", v.join(" "));
            eprintln!("  -> {:?}", found(line));
        }
    }

    fn found(text: &str) -> Vec<(String, String)> {
        let t = Text::new(text);
        let mut cx = Ctx {
            t: &t,
            kind: WritingBlockKind::Paragraph,
            level: None,
            style: DocumentStyle::Apa7,
            out: Vec::new(),
        };
        run(&mut cx);
        cx.out
            .iter()
            .map(|f| (f.rule.clone(), t.slice(f.start, f.end)))
            .collect()
    }

    #[test]
    fn finds_and_leaves_alone() {
        assert!(found("The results was consistent across all three schools.")
            .contains(&("agreement".into(), "was".into())));
        assert!(found("The effect of these policies are difficult to measure.")
            .contains(&("agreement".into(), "are".into())));
        assert!(found("The results were consistent across all three schools.").is_empty());
        assert!(found("Students can studied at home.").contains(&("verb_form".into(), "studied".into())));
        assert!(
            found("The committee has wrote to every school.").contains(&("verb_form".into(), "wrote".into()))
        );
        assert!(found("Their are three reasons for this decline.")
            .contains(&("there_their".into(), "Their".into())));
        assert!(found("The authors defend there method in the appendix.")
            .contains(&("there_their".into(), "there".into())));
        assert!(found("There are three reasons for this decline.").is_empty());
        assert!(found("The authors didn't find no evidence of bias.")
            .iter()
            .any(|(r, _)| r == "double_negative"));
        assert!(found("The authors found no evidence of bias.").is_empty());
    }
}
