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

mod clause;
mod confusion;
mod frames;
pub(crate) mod learner;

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
    let all = sentences(t, &tags);
    if cx.body_text() {
        tense_shift(cx, &all);
    }
    for s in all {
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
        prepositions(cx, &s);
        learner::run(cx, &s);
        confusion::run(cx, &s);
        confusion::missing_article(cx, &s);
        if cx.body_text() {
            comma_splice(cx, &s);
            fused(cx, &s);
            fragment(cx, &s);
            dangling(cx, &s);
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
    /// "X and Y": plural by grammar, though writers often mean one thing ("design and
    /// implementation … makes"), so a finding on it is only worth a look.
    and: bool,
}

/// A simple noun phrase starting at `i`: determiner, modifiers, head noun, up to two
/// prepositional phrases.
fn possessive(s: &S<'_>, i: usize) -> bool {
    let w = s.w(i);
    s.word(i)
        && (w.ends_with("'s") || w.ends_with("\u{2019}s") || w.ends_with("s'") || w.ends_with("s\u{2019}"))
        && !matches!(
            w,
            "it's" | "it\u{2019}s" | "that's" | "there's" | "what's" | "who's" | "here's" | "let's"
        )
}

/// The lexicon bits of a word, or of the last part of a hyphenated word ("y-intercept").
fn bits_of(s: &S<'_>, i: usize) -> u16 {
    let b = s.bits(i);
    if b != 0 || !s.w(i).contains('-') {
        return b;
    }
    s.w(i).rsplit('-').next().map_or(0, |last| s.lex.bits_lower(last))
}

fn noun_phrase(s: &S<'_>, i: usize, with_pp: bool) -> Option<Np> {
    // "one of the reasons", "each of the schools": one, whatever follows "of".
    if s.is(i, &["one", "each", "either", "neither"]) && s.is(i + 1, &["of"]) {
        let inner = noun_phrase(s, i + 2, with_pp)?;
        if inner.num != Num::Pl {
            return None;
        }
        return Some(Np {
            end: inner.end,
            num: Num::Sg,
            head: i,
            and: false,
        });
    }
    let mut j = i;
    let mut det: Option<Num> = None;
    // "all the points", "both these groups", "half the members": a predeterminer.
    if s.is(j, &["all", "both", "half"])
        && s.is(
            j + 1,
            &[
                "the", "these", "those", "my", "our", "their", "his", "her", "its", "your",
            ],
        )
    {
        j += 1;
    }
    // "a few diseases": plural.
    if s.is(j, &["a"]) && s.is(j + 1, &["few"]) {
        j += 1;
        det = Some(Num::Pl);
        j += 1;
    } else if matches!(s.tag(j), Tag::Det | Tag::Poss | Tag::Num) || s.is(j, &["the"]) {
        if s.is(j, SG_DETS) {
            det = Some(Num::Sg);
        } else if s.is(j, PL_DETS) {
            det = Some(Num::Pl);
        } else if !s.is(
            j,
            &[
                "the", "my", "your", "his", "her", "its", "our", "their", "no", "any", "some", "all", "most",
                "such", "certain", "other",
            ],
        ) && s.tag(j) != Tag::Num
        {
            return None;
        }
        j += 1;
    }
    // "the country's industrial centers", "users' password choices": a possessive noun is part
    // of the determiner.
    if possessive(s, j) && s.word(j + 1) {
        det = None;
        j += 1;
    }
    // Modifiers: adjectives, and nouns before another noun.
    // (A participle or an -ing word counts as a modifier only after a determiner: "Deriving
    // credentials is…" has a gerund subject.)
    while j + 1 < s.len()
        && (matches!(s.tag(j), Tag::Adj | Tag::Adv)
            || ((s.tag(j) == Tag::Noun
                || (j > i && matches!(s.tag(j), Tag::Proper | Tag::Past | Tag::Part | Tag::Ing)))
                && matches!(s.tag(j + 1), Tag::Noun | Tag::Plural | Tag::Adj)))
        && s.word(j + 1)
    {
        j += 1;
    }
    let demonym =
        s.tag(j) == Tag::Proper && s.w(j).ends_with('s') && s.lex.bits_lower(s.w(j)) & L::PLURAL != 0;
    if !(matches!(s.tag(j), Tag::Noun | Tag::Plural) || demonym) || !s.word(j) {
        return None;
    }
    let head = j;
    let hw = s.w(head);
    let bits = bits_of(s, head);
    if bits == 0 && !PLURAL_WORDS.contains(&hw) {
        return None; // not a word the lexicon knows (code, a name)
    }
    // A capitalised head is a name or a title ("the United States", "Google Analytics",
    // "Chapel Hill"): its number is not what its last word shows. Plural names of peoples and
    // groups ("Americans", "Patriots") standing alone are plural.
    let capital = |m: usize| m > first_word(s) && s.surface(m).chars().next().is_some_and(char::is_uppercase);
    if capital(head) && !(demonym && !(i..head).any(capital)) {
        return None;
    }
    // "statistics", "biometrics", "ethics": either number.
    if hw.ends_with("ics") {
        return None;
    }
    let the_number = hw == "number" && j > i && s.is(j - 1, &["the"]) && s.is(j + 1, &["of"]);
    let mut num = if the_number {
        Num::Sg
    } else if PLURAL_WORDS.contains(&hw) || demonym {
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
    let mut and = false;
    // "teachers and parents" is plural.
    if s.is(end, &["and"]) {
        let np2 = noun_phrase(s, end + 1, false)?;
        num = Num::Pl;
        end = np2.end;
        and = true;
    }
    if with_pp {
        for _ in 0..2 {
            if s.is(end, NP_PREPS) && s.tag(end) == Tag::Prep && !s.is(end + 1, &["which", "whom"]) {
                let mut m = end + 1;
                // "of developing a specific disease"
                if s.tag(m) == Tag::Ing
                    && matches!(
                        s.tag(m + 1),
                        Tag::Det | Tag::Poss | Tag::Adj | Tag::Noun | Tag::Plural
                    )
                {
                    m += 1;
                }
                if matches!(s.tag(m), Tag::Det | Tag::Poss | Tag::Num) {
                    m += 1;
                }
                if possessive(s, m) {
                    m += 1;
                }
                while matches!(
                    s.tag(m),
                    Tag::Adj | Tag::Noun | Tag::Num | Tag::Past | Tag::Part | Tag::Ing | Tag::Proper
                ) && s.word(m + 1)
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
    Some(Np { end, num, head, and })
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
        if s.is(i, &["that"]) {
            // "shows that feedback help…": "that" before an uncountable noun opens a clause even
            // where the tagger read it as a determiner.
            if that_opens_clause(s, i) {
                v.push(i + 1);
            }
            continue;
        }
        if (s.tag(i) == Tag::Sub
            && s.is(
                i,
                &[
                    "because", "although", "though", "while", "whereas", "since", "if", "when", "that",
                    "once", "unless", "after", "before", "until", "where", "whether", "how", "why",
                ],
            ))
            || s.tag(i) == Tag::Punct(';')
        {
            v.push(i + 1);
        }
    }
    v
}

/// "that" opens a clause with its own subject ("showed that the results were…") only after a
/// verb, an adjective or a comma, and only before a determiner, a pronoun, a plural or an
/// uncountable noun. After a preposition it is a determiner ("on that list"); after a noun a
/// relative pronoun ("the measures that generated…"); before a bare singular noun most often a
/// determiner ("generated that value").
fn that_opens_clause(s: &S<'_>, i: usize) -> bool {
    if i == 0 {
        return false;
    }
    let prev = s.tag(i - 1);
    if matches!(
        prev,
        Tag::Prep | Tag::Det | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Pron | Tag::To
    ) {
        return false;
    }
    let n = i + 1;
    !(s.tag(n) == Tag::Noun && !mass_like(s.w(n)))
}

/// Where a subject can start: clause starts, and a noun phrase after a comma, a conjunction, a
/// linking adverb or a verb ("…believed the legislature were…", "However, the decade were…"),
/// but never after a preposition (its object is not a subject: "the effect of these policies").
fn subject_starts(s: &S<'_>) -> Vec<usize> {
    // Verbs whose object can be the subject of a clause without "that" ("believed the
    // legislature were…").
    const COMPLEMENT: &[&str] = &[
        "believe",
        "believed",
        "believes",
        "think",
        "thought",
        "thinks",
        "feel",
        "felt",
        "ensure",
        "ensuring",
        "ensured",
        "ensures",
        "assume",
        "assumed",
        "suppose",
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
        "noted",
        "note",
        "notes",
        "insisted",
        "worried",
        "feared",
        "concluded",
    ];
    let mut v = clause_starts(s);
    for i in 1..s.len() {
        let prev = s.tag(i - 1);
        // Not after "and"/"or": they join noun phrases far more often than clauses ("the
        // section and the guidance supplement…").
        let after_break = matches!(prev, Tag::Punct(',' | ';'))
            || s.is(i - 1, &["but", "yet", "so"])
            || (i >= 2 && s.is(i - 1, &["and", "or"]) && s.tag(i - 2) == Tag::Punct(','))
            || (s.is(i - 1, &["which", "whom"]) && i >= 2 && s.tag(i - 2) == Tag::Prep)
            || (s.is(i - 1, COMPLEMENT)
                && s.tag(i) == Tag::Plural
                && s.surface(i).chars().next().is_some_and(char::is_lowercase)
                && finite_at(s, i + 1))
            || (prev == Tag::Adv && i - 1 == first_word(s))
            || (s.is(i - 1, COMPLEMENT)
                && s.is(
                    i,
                    &[
                        "the", "this", "these", "those", "their", "its", "his", "her", "our", "my", "your",
                    ],
                ))
            || (prev == Tag::Adj && s.is(i - 1, &["sure", "certain", "clear"]));
        let np_start = matches!(s.tag(i), Tag::Det | Tag::Poss | Tag::Num)
            || possessive(s, i)
            || (matches!(prev, Tag::Punct(',' | ';'))
                && !(i >= 2 && s.tag(i - 2) == Tag::Adj)
                && matches!(s.tag(i), Tag::Noun | Tag::Plural | Tag::Adj)
                && s.surface(i).chars().next().is_some_and(char::is_lowercase));
        if after_break && np_start && !v.contains(&i) {
            v.push(i);
        }
    }
    v
}

/// Words after which "that" can open a subjunctive ("recommend that each student submit…").
const MANDATIVE: &[&str] = &[
    "recommend",
    "recommends",
    "recommended",
    "suggest",
    "suggests",
    "suggested",
    "require",
    "requires",
    "required",
    "insist",
    "insists",
    "insisted",
    "demand",
    "demands",
    "demanded",
    "ask",
    "asks",
    "asked",
    "propose",
    "proposes",
    "proposed",
    "request",
    "requests",
    "requested",
    "urge",
    "urged",
    "essential",
    "important",
    "necessary",
    "vital",
    "crucial",
    "imperative",
    "mandatory",
    "advisable",
    "advise",
    "advised",
    "order",
    "ordered",
    "stipulate",
    "stipulates",
    "requirement",
    "recommendation",
    "proposal",
    "mandate",
    "mandates",
    "critical",
];

fn agreement(cx: &mut Ctx<'_>, s: &S<'_>) {
    for c in subject_starts(s) {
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
        // An instruction ("Test at a 1 percent level", "Take advantage of…") starts with a verb.
        if c == first_word(s) && s.bits(c) & L::VERB != 0 && !matches!(s.tag(c), Tag::Det | Tag::Poss) {
            continue;
        }
        let Some(np) = noun_phrase(s, c, true) else {
            continue;
        };
        // A subject relative clause agrees with its noun: "the studies that was reviewed".
        if np.end == np.head + 1
            && s.is(np.end, &["that", "which", "who"])
            && !np.and
            && !s.is(np.head, &["one", "each", "either", "neither"])
        {
            let rv = s.skip_adv(np.end + 1);
            if matches!(s.tag(rv), Tag::Be | Tag::Have | Tag::Do)
                || (s.tag(rv) == Tag::VerbS && s.bits(rv) & L::PLURAL == 0)
            {
                if let Some((rn, other)) = verb_number(s, rv) {
                    if rn != np.num {
                        let (a, b) = s.span(rv);
                        let vs = s.surface(rv);
                        let sugs: Vec<String> = other.split('|').map(|o| match_case(&vs, o)).collect();
                        let msg = format!(
                            "\"{}\" refers to \"{}\", which is {}, so the verb is \"{}\".",
                            s.surface(np.end),
                            s.surface(np.head),
                            if np.num == Num::Sg { "singular" } else { "plural" },
                            sugs[0]
                        );
                        cx.push_maybe("agreement", a, b, msg, sugs);
                    }
                }
            }
        }
        // "a number of", "the majority of": the verb follows the noun after "of".
        let mut v = s.skip_adv(np.end);
        // Across a relative clause: "The studies that the committee reviewed was…", "The
        // students who attended the lecture was…", "One matter in which the United States took
        // a role were…" (the clause parser finds the sentence's own verb).
        let mut across = false;
        if verb_number(s, v).is_none() {
            if let Some(m) = clause::verb_after_relative(s, np.end) {
                v = m;
                across = true;
            }
        }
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
        // A word that is also a noun is a verb here only if an object starts after it ("this
        // finding support the hypothesis"); otherwise it is most likely the end of a compound
        // noun ("the high mortality rate to…", "the emergency action plan.").
        if matches!(s.tag(v), Tag::Verb | Tag::VerbS)
            && s.bits(v) & L::NOMINAL != 0
            && !matches!(
                s.tag(v + 1),
                Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Subj
            )
        {
            continue;
        }
        // "need only", "need not": a modal use.
        if s.is(v, &["need", "dare"]) && s.is(v + 1, &["only", "not"]) {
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
        // A plural verb after a singular subject in a subjunctive after "that" is left alone
        // ("recommend that each student submit…"); after other verbs ("shows that feedback
        // help…") it is an agreement slip.
        if s.is(c.saturating_sub(1), &["that"])
            && vn == Num::Pl
            && s.tag(v) == Tag::Verb
            && (c < 2 || s.is(c - 2, MANDATIVE) || !s.word(c - 2))
        {
            continue;
        }
        // "were" after "if" can be a subjunctive ("If the null hypothesis were true").
        if s.is(v, &["were"]) && np.num == Num::Sg && s.is(c.saturating_sub(1), &["if", "as", "though"]) {
            continue;
        }
        // A plural noun read as a verb ("the large and small states, and…"): a finite verb is
        // rarely followed straight away by a comma, a conjunction or "of".
        if s.tag(v) == Tag::VerbS
            && s.bits(v) & L::PLURAL != 0
            && (s.punct(v + 1) || s.is(v + 1, &["and", "or", "of"]))
        {
            continue;
        }
        // A base form that is also a noun right after the head could be a compound noun
        // ("a good topic sentence draws…", "authenticator type usually does…") when another
        // word later can be the verb.
        if s.tag(v) == Tag::Verb
            && v == np.end
            && s.bits(v) & L::NOMINAL != 0
            && (v + 1..s.len())
                .any(|j| s.word(j) && s.bits(j) & (L::VERB_S | L::PAST) != 0 || finite_at(s, j))
        {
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
        if np.and || across {
            cx.push_maybe("agreement", a, b, msg, sugs);
        } else {
            cx.push("agreement", a, b, msg, sugs);
        }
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
                if i > 0
                    && (matches!(s.tag(i - 1), Tag::Det | Tag::Poss | Tag::Adj | Tag::Num)
                        || s.w(i - 1).contains('-'))
                {
                    continue; // "the will", "his will", "a 16-ounce can"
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
                if !s.word(x) || matches!(s.tag(x), Tag::Be | Tag::Have | Tag::Modal | Tag::Do) {
                    continue; // "the only option they had was to…"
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

/// Prepositions after which a pronoun with "is"/"are" cannot follow ("in it's scale", "of
/// you're readers", "for they're support"): only a possessive fits. Not "than", "as", "like",
/// "before", "after", "until", "since", which can also open a clause.
const CORE_PREPS: &[&str] = &[
    "of",
    "in",
    "on",
    "to",
    "for",
    "with",
    "from",
    "by",
    "into",
    "about",
    "at",
    "under",
    "over",
    "through",
    "between",
    "among",
    "during",
    "without",
    "within",
    "despite",
    "toward",
    "towards",
    "against",
    "upon",
    "via",
    "across",
    "throughout",
    "behind",
    "beyond",
];

/// Verbs that are followed by a clause ("think it's", "realize you're"), so a contraction after
/// them is right.
const CLAUSE_VERBS: &[&str] = &[
    "think",
    "thinks",
    "thought",
    "hope",
    "hoped",
    "guess",
    "feel",
    "felt",
    "mean",
    "means",
    "realize",
    "realise",
    "realized",
    "realised",
    "know",
    "knew",
    "knows",
    "suppose",
    "seems",
    "seemed",
    "sure",
    "ensure",
    "say",
    "said",
    "says",
    "believe",
    "believed",
    "believes",
    "find",
    "found",
    "show",
    "shows",
    "showed",
    "agree",
    "agreed",
    "argue",
    "argued",
    "argues",
    "claim",
    "claimed",
    "notice",
    "noticed",
    "assume",
    "assumed",
    "understand",
    "understood",
    "remember",
    "forget",
    "admit",
    "admitted",
];

/// "it's", "you're", "they're" where only the possessive fits: after a preposition, or after
/// a verb that takes an object, before a noun ("changed it's mind", "assigning you're
/// students", "shared they're frustration"). Returns whether it is sure.
fn possessive_slot(s: &S<'_>, i: usize) -> Option<bool> {
    if i == 0 || !s.word(i + 1) {
        return None;
    }
    let x = i + 1;
    let noun_next = (s.nominal_any(x) && !matches!(s.tag(x), Tag::Adj | Tag::Det | Tag::Adv))
        || (matches!(s.tag(x), Tag::Adj | Tag::Ing | Tag::Past | Tag::Part)
            && s.nominal_any(x + 1)
            && s.word(x + 1));
    if !noun_next
        || s.is(
            x,
            &[
                "not", "never", "also", "all", "both", "only", "just", "still", "going", "being", "been",
            ],
        )
    {
        return None;
    }
    let p = i - 1;
    if s.is(p, CORE_PREPS) {
        return Some(true);
    }
    if matches!(s.tag(p), Tag::Verb | Tag::VerbS | Tag::Past | Tag::Ing)
        && !s.is(p, CLAUSE_VERBS)
        && !s.is(p, REPORTING)
        && !s.is(p, REPORTING_ING)
    {
        return Some(s.nominal_only(x));
    }
    if s.is(p, &["and", "or"]) && s.nominal_only(x) && (s.punct(x + 1) || s.tag(x + 1) == Tag::Prep) {
        return Some(false);
    }
    None
}

fn there_their(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len() {
        let w = s.w(i);
        let x = i + 1;
        // "a piece of property their, with…", "did not end their—": a place, so "there".
        if w == "their"
            && i > 0
            && matches!(s.tag(x), Tag::Punct(',' | '.' | ';' | '\u{2014}'))
            && !s.is(i - 1, &["of"])
        {
            let (a, b) = s.span(i);
            cx.push(
                "there_their",
                a,
                b,
                "\"Their\" shows possession; for a place, write \"there\".",
                vec![match_case(&s.surface(i), "there")],
            );
            continue;
        }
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
        } else if (w == "they're" || w == "they\u{2019}re") && possessive_slot(s, i).is_some() {
            let (a, b) = s.span(i);
            let msg = format!("\"{sur}\" means \"they are\"; before a noun the possessive is \"their\".");
            if possessive_slot(s, i) == Some(true) {
                cx.push("there_their", a, b, msg, vec![match_case(&sur, "their")]);
            } else {
                cx.push_maybe("there_their", a, b, msg, vec![match_case(&sur, "their")]);
            }
        } else if w == "there"
            && i > 0
            && s.is(i - 1, CORE_PREPS)
            && !s.is(
                i - 1,
                &[
                    "in", "from", "over", "through", "to", "at", "on", "up", "down", "out",
                ],
            )
            && s.nominal_only(x)
        {
            let (a, b) = s.span(i);
            cx.push(
                "there_their",
                a,
                b,
                format!("Before a noun, the possessive is \"their\" (their {xw})."),
                vec![match_case(&sur, "their")],
            );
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
            // "When your writing a review" is "you're"; "your writing more accessible" and "I
            // appreciate your reading the draft" (a gerund after a verb) are possessive.
            let clause_opening = i == first_word(s)
                || matches!(s.tag(i - 1), Tag::Sub | Tag::Conj | Tag::Wh | Tag::Punct(_))
                || s.is(i - 1, CLAUSE_VERBS);
            let ing_object = s.w(x).ends_with("ing")
                && s.bits(x) & L::ING != 0
                && clause_opening
                && matches!(s.tag(x + 1), Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj)
                && !s.is(x + 1, &["more", "less", "most", "much", "many", "enough", "all"]);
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
        } else if (w == "you're" || w == "you\u{2019}re") && possessive_slot(s, i).is_some() {
            let (a, b) = s.span(i);
            let msg = "\"You're\" means \"you are\"; before a noun the possessive is \"your\".";
            if possessive_slot(s, i) == Some(true) {
                cx.push("your_youre", a, b, msg, vec![match_case(&sur, "your")]);
            } else {
                cx.push_maybe("your_youre", a, b, msg, vec![match_case(&sur, "your")]);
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
                && (s.is(x + 1, &["to", "that", "for", "whether"])
                    || s.punct(x + 1)
                    || matches!(s.tag(x + 1), Tag::Subj | Tag::There));
            // "if its in the notice", "its almost misleading", "its rarely tested", "its time
            // for…": a possessive is followed by what it owns, not by these.
            let clause_like = s.is(
                x,
                &[
                    "in", "for", "about", "at", "like", "because", "as", "up", "over", "worth",
                ],
            ) || (s.tag(x) == Tag::Adv
                && s.bits(x) & L::ADJ == 0
                && matches!(
                    s.tag(x + 1),
                    Tag::Adj | Tag::Part | Tag::Past | Tag::Ing | Tag::Det
                ))
                || (s.is(x, &["time"]) && s.is(x + 1, &["for", "to"]));
            if clause_like {
                let (a, b) = s.span(i);
                cx.push(
                    "its_its",
                    a,
                    b,
                    "Did you mean \"it is\"? \"Its\" shows possession.",
                    vec![match_case(&sur, "it is"), match_case(&sur, "it's")],
                );
                continue;
            }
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
        } else if (w == "it's" || w == "it\u{2019}s") && possessive_slot(s, i).is_some() {
            let (a, b) = s.span(i);
            let msg = "Possession is \"its\", without an apostrophe.";
            if possessive_slot(s, i) == Some(true) {
                cx.push("its_its", a, b, msg, vec![match_case(&sur, "its")]);
            } else {
                cx.push_maybe("its_its", a, b, msg, vec![match_case(&sur, "its")]);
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
    const PSYCH: &[&str] = &[
        "positive",
        "negative",
        "flat",
        "blunted",
        "high",
        "low",
        "trait",
        "state",
        "depressed",
    ];
    const CHANGE: &[&str] = &[
        "change",
        "changes",
        "reform",
        "reforms",
        "improvement",
        "improvements",
        "transformation",
        "transition",
        "cure",
        "cures",
        "repairs",
        "rescue",
        "settlement",
        "compromise",
        "merger",
    ];
    for i in 0..s.len() {
        let w = s.w(i);
        let sur = s.surface(i);
        // Set phrases with the noun: "went into effect", "in effect", "took effect", "to great
        // effect", "cause and effect", "the same effect as".
        if matches!(w, "affect" | "affects") && i > 0 {
            let set_phrase = s.is(i - 1, &["into", "in"])
                || s.is(
                    i - 1,
                    &[
                        "took",
                        "take",
                        "takes",
                        "taking",
                        "same",
                        "desired",
                        "intended",
                        "opposite",
                        "wholesome",
                        "devastating",
                        "great",
                        "little",
                        "full",
                        "chilling",
                        "ripple",
                        "domino",
                    ],
                )
                || (s.t.chars.get(s.span(i).0.wrapping_sub(1)) == Some(&'-') && s.is(i - 1, &["and"]));
            if set_phrase && !s.is(i - 1, PSYCH) {
                let (a, b) = s.span(i);
                cx.push(
                    "affect_effect",
                    a,
                    b,
                    "As a noun meaning a result, the word is \"effect\".",
                    vec![match_case(&sur, if w == "affect" { "effect" } else { "effects" })],
                );
                continue;
            }
        }
        // "effected the expansion", "may have effected colonists": to influence is to affect.
        if matches!(w, "effected" | "effects" | "effect")
            && matches!(
                s.tag(i + 1),
                Tag::Det | Tag::Poss | Tag::Plural | Tag::Pron | Tag::Proper
            )
            && !(i + 1..(i + 4).min(s.len())).any(|j| s.is(j, CHANGE))
            && i > 0
            && (w == "effected"
                && matches!(
                    s.tag(i - 1),
                    Tag::Have | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Subj | Tag::Adv | Tag::Wh
                )
                || w != "effected"
                    && matches!(
                        s.tag(i - 1),
                        Tag::Noun | Tag::Plural | Tag::Proper | Tag::Subj | Tag::Wh
                    )
                    && !matches!(s.tag(i - 1), Tag::Det))
            && !s.is(i - 1, &["side", "the", "an", "its", "their"])
        {
            let (a, b) = s.span(i);
            let want = match w {
                "effected" => "affected",
                "effects" => "affects",
                _ => "affect",
            };
            let msg = "To influence something is to \"affect\" it (\"to effect\" means to bring about).";
            if w == "effected" {
                cx.push("affect_effect", a, b, msg, vec![match_case(&sur, want)]);
            } else {
                cx.push_maybe("affect_effect", a, b, msg, vec![match_case(&sur, want)]);
            }
            continue;
        }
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
    "today",
    "tomorrow",
    "yesterday",
    "tonight",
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
                    // "its"/"his" may point to a noun later in the sentence or in an earlier
                    // one ("Six days after announcing its opinion, the Court…"): worth a look.
                    let sure = !what.is_empty();
                    let n = cx.out.len();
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
                    if !sure {
                        if let Some(f) = cx.out.get_mut(n) {
                            f.maybe = true;
                        }
                    }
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
        // "weather or not", "about weather the…", "determining weather teenagers…"
        if w == "weather"
            && !matches!(prev, Tag::Det | Tag::Adj | Tag::Poss | Tag::Noun)
            && (s.is(i + 1, &["or"])
                || matches!(
                    s.tag(i + 1),
                    Tag::Subj | Tag::There | Tag::Det | Tag::Poss | Tag::Plural
                ))
            && !matches!(s.tag(i + 1), Tag::Be | Tag::Modal)
        {
            say(
                cx,
                i,
                "whether",
                "\"whether\" introduces alternatives; \"weather\" is rain and sun.",
            );
            continue;
        }
        // "constitutional principals", "the principal that…": a rule or belief is a principle.
        if matches!(w.as_str(), "principal" | "principals")
            && (s.is(
                i.saturating_sub(1),
                &[
                    "constitutional",
                    "democratic",
                    "moral",
                    "ethical",
                    "basic",
                    "guiding",
                    "scientific",
                    "fundamental",
                    "core",
                    "general",
                    "legal",
                    "religious",
                    "political",
                    "economic",
                    "founding",
                    "underlying",
                    "first",
                ],
            ) || (w == "principal" && s.is(i + 1, &["that"]) && i > 0 && s.is(i - 1, &["the", "a"])))
        {
            say(
                cx,
                i,
                if w == "principal" {
                    "principle"
                } else {
                    "principles"
                },
                "a \"principle\" is a rule or belief; \"principal\" means main (or a head teacher).",
            );
            continue;
        }
        // "the largest increase ever past by Congress", "Congress past the act"
        if w == "past"
            && i > 0
            && (s.is(
                i - 1,
                &["ever", "was", "were", "been", "be", "is", "are", "being"],
            ) && s.is(i + 1, &["by"])
                || (s.tag(i - 1) == Tag::Proper
                    && matches!(s.tag(i + 1), Tag::Det)
                    && !(0..i - 1).any(|j| finite_at(s, j))))
        {
            say(
                cx,
                i,
                "passed",
                "\"passed\" is the past tense of \"pass\"; \"past\" means before now or beyond.",
            );
            continue;
        }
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
                if !matches!(prev, Tag::To | Tag::Modal | Tag::Neg | Tag::Do)
                    && ((s.is(i + 1, &["one", "two", "three", "four", "five"]) && finite_at(s, i + 2))
                        || (s.is(i + 1, &["for"])
                            && !s.is(i + 2, &["publication", "review", "consideration", "payment"]))) =>
            {
                say(
                    cx,
                    i,
                    "except",
                    "\"except\" means apart from; to \"accept\" is to agree to or receive.",
                )
            }
            "principle"
                if s.nominal_any(i + 1)
                    && !s.is(i + 1, &["of"])
                    && s.tag(i + 1) != Tag::Prep
                    && s.bits(i + 1) & L::PAST == 0 =>
            {
                say(
                    cx,
                    i,
                    "principal",
                    "\"principal\" means main; a \"principle\" is a rule or belief.",
                )
            }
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
// Tense within a paragraph (information), dangling modifiers (conservative)

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tense {
    Past,
    Present,
}

/// The tense of a sentence's main verb, when it shows one: the first finite verb of its first
/// clause. Modal and "will" sentences, questions and quotations show none.
fn main_tense(s: &S<'_>) -> Option<(Tense, usize)> {
    let start = first_word(s);
    if (0..s.len()).any(|i| matches!(s.tag(i), Tag::Punct('"' | '\u{201C}' | '?'))) {
        return None;
    }
    let v = clause_wide(s, start)?;
    let t = match s.tag(v) {
        Tag::Past => Tense::Past,
        Tag::VerbS | Tag::Verb => Tense::Present,
        Tag::Be if s.is(v, &["was", "were", "wasn't", "weren't"]) => Tense::Past,
        Tag::Be if s.is(v, &["is", "are", "am", "isn't", "aren't"]) => Tense::Present,
        Tag::Have if s.is(v, &["had", "hadn't"]) => Tense::Past,
        Tag::Have => Tense::Present,
        Tag::Do if s.is(v, &["did", "didn't"]) => Tense::Past,
        Tag::Do => Tense::Present,
        _ => return None,
    };
    // Findings and what a source says are in the present by convention ("the results show").
    if t == Tense::Present
        && s.is(
            v,
            &[
                "show",
                "shows",
                "suggest",
                "suggests",
                "indicate",
                "indicates",
                "mean",
                "means",
                "argue",
                "argues",
                "note",
                "notes",
                "find",
                "finds",
                "remain",
                "remains",
                "seem",
                "seems",
                "appear",
                "appears",
                "is",
                "are",
            ],
        )
    {
        return None;
    }
    Some((t, v))
}

/// A paragraph told in one tense with a single sentence in the other between two that agree
/// ("…was sent in 2019. Most of them reply within a week. The response rate was high."):
/// information, for the student to check.
fn tense_shift(cx: &mut Ctx<'_>, all: &[S<'_>]) {
    let tenses: Vec<Option<(Tense, usize)>> = all.iter().map(main_tense).collect();
    for k in 1..tenses.len().saturating_sub(1) {
        let (Some((before, _)), Some((here, v)), Some((after, _))) =
            (tenses[k - 1], tenses[k], tenses[k + 1])
        else {
            continue;
        };
        if before == after && here != before {
            let (a, b) = all[k].span(v);
            let (now, then) = if here == Tense::Present {
                ("present", "past")
            } else {
                ("past", "present")
            };
            cx.push(
                "tense_shift",
                a,
                b,
                format!("This sentence is in the {now} tense between sentences in the {then}. Is the change meant?"),
                vec![],
            );
            return;
        }
    }
}

/// "Having analysed the data, it was clear…": an opening -ing or participle phrase whose
/// subject can only be a person, followed by "it", "there" or "this". Conservative: only
/// these empty subjects, never a noun, and set phrases ("Considering…", "Based on…") are fine.
fn dangling(cx: &mut Ctx<'_>, s: &S<'_>) {
    let start = first_word(s);
    let opener = s.tag(start) == Tag::Ing
        || (s.is(start, &["having"]) && matches!(s.tag(start + 1), Tag::Part | Tag::Past))
        || (matches!(s.tag(start), Tag::Past | Tag::Part)
            && s.bits(start) & L::PART != 0
            && s.is(start + 1, &["by"]));
    if !opener
        || s.is(
            start,
            &[
                "considering",
                "assuming",
                "given",
                "regarding",
                "concerning",
                "including",
                "following",
                "according",
                "depending",
                "speaking",
                "judging",
                "based",
                "compared",
                "provided",
                "excluding",
                "barring",
                "notwithstanding",
                "allowing",
                "taking",
                "granted",
            ],
        )
    {
        return;
    }
    let Some(c) = (start + 1..s.len().min(start + 14)).find(|&j| s.tag(j) == Tag::Punct(',')) else {
        return;
    };
    let from = if s.is(start, &["having"]) {
        start + 2
    } else {
        start + 1
    };
    if (from..c).any(|j| finite_at(s, j) || matches!(s.tag(j), Tag::Sub | Tag::Wh)) {
        return;
    }
    let subj = c + 1;
    let empty = s.is(subj, &["it", "there"])
        && matches!(
            s.tag(subj + 1),
            Tag::Be | Tag::Modal | Tag::Have | Tag::VerbS | Tag::Past
        );
    if empty {
        let (a, b) = s.range(start, c - 1);
        cx.push_maybe(
            "dangling_modifier",
            a,
            b,
            format!(
                "Who is doing this? \"{}\" describes the subject that follows, but \"{}\" cannot do it.",
                s.t.slice(a, b),
                s.surface(subj)
            ),
            vec![],
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Prepositions after common academic verbs, adjectives and nouns

/// (words, the preposition they take, prepositions that are slips after them, sure). Only
/// pairings that are wrong in any variety of English are listed as slips ("different than" and
/// "based in", "consist in", "access for" are fine and not listed).
const COLLOCATIONS: &[(&[&str], &str, &[&str], bool)] = &[
    (
        &[
            "depend",
            "depends",
            "depended",
            "depending",
            "dependent",
            "dependence",
            "dependency",
        ],
        "on",
        &["of", "from"],
        true,
    ),
    (
        &["rely", "relies", "relied", "relying", "reliance"],
        "on",
        &["in", "of"],
        true,
    ),
    (
        &["focus", "focuses", "focused", "focusing", "focussed", "focussing"],
        "on",
        &["in", "at"],
        true,
    ),
    (
        &["consistent", "inconsistent", "consistently"],
        "with",
        &["to", "of"],
        true,
    ),
    (&["compared", "comparing"], "to", &["than"], true),
    (&["similar", "similarly"], "to", &["with", "as"], true),
    (
        &["different", "differs", "differ", "differed", "differing"],
        "from",
        &["of"],
        true,
    ),
    (&["differ", "differs", "differed"], "from", &["than"], true),
    (&["responsible"], "for", &["of"], true),
    (&["capable", "incapable"], "of", &["to"], true),
    (&["interested", "interest"], "in", &["on", "for", "about"], true),
    (&["aware", "unaware", "awareness"], "of", &["about", "on"], true),
    (
        &[
            "comply",
            "complies",
            "complied",
            "complying",
            "compliance",
            "compliant",
        ],
        "with",
        &["to"],
        true,
    ),
    (
        &[
            "participate",
            "participates",
            "participated",
            "participating",
            "participation",
        ],
        "in",
        &["on"],
        true,
    ),
    (
        &["consist", "consists", "consisted", "consisting"],
        "of",
        &["on", "from"],
        true,
    ),
    (&["prior"], "to", &["than", "of"], true),
    (&["afraid"], "of", &["from"], true),
    (&["proud"], "of", &["for"], true),
    (&["resulted", "resulting"], "in", &["on"], true),
    (&["associated", "association"], "with", &["to"], false),
    (
        &[
            "contribute",
            "contributes",
            "contributed",
            "contributing",
            "contribution",
            "contributions",
        ],
        "to",
        &["for", "on"],
        false,
    ),
    (&["according"], "to", &["with"], false),
    (
        &["succeed", "succeeds", "succeeded", "succeeding"],
        "in",
        &["on"],
        false,
    ),
    (
        &["insist", "insists", "insisted", "insisting"],
        "on",
        &["in", "to"],
        false,
    ),
    (&["impact", "impacts"], "on", &["to", "over"], false),
    (&["married"], "to", &["with"], false),
    (
        &["arrive", "arrives", "arrived", "arriving"],
        "at",
        &["to"],
        false,
    ),
];

fn prepositions(cx: &mut Ctx<'_>, s: &S<'_>) {
    for i in 0..s.len().saturating_sub(1) {
        if !s.word(i) || s.tag(i + 1) != Tag::Prep && !s.is(i + 1, &["to", "than", "as", "about", "from"]) {
            continue;
        }
        let w = s.w(i);
        // "discuss about", "emphasise on": these verbs take an object directly.
        if matches!(w, "discuss" | "discusses" | "discussed" | "discussing") && s.is(i + 1, &["about"])
            || matches!(
                w,
                "emphasize"
                    | "emphasizes"
                    | "emphasized"
                    | "emphasizing"
                    | "emphasise"
                    | "emphasises"
                    | "emphasised"
                    | "emphasising"
            ) && s.is(i + 1, &["on", "about"])
        {
            let (a, _) = s.span(i + 1);
            let e = s.span(i + 1).1 + usize::from(s.t.chars.get(s.span(i + 1).1) == Some(&' '));
            cx.push(
                "preposition",
                a,
                e,
                format!(
                    "\"{}\" takes its object directly, without \"{}\".",
                    s.surface(i),
                    s.surface(i + 1)
                ),
                vec![String::new()],
            );
            continue;
        }
        for (words, right, wrong, sure) in COLLOCATIONS {
            if !words.contains(&w) || !s.is(i + 1, wrong) {
                continue;
            }
            // "focus in on", "interest in" as money ("interest on a loan"), "compared to than"…
            if (s.is(i + 1, &["in"]) && s.is(i + 2, &["on"]))
                || (matches!(w, "interest" | "interests") && s.is(i + 1, &["on"]))
            {
                continue;
            }
            let (a, b) = s.span(i + 1);
            let msg = format!(
                "After \"{}\", the usual preposition is \"{right}\".",
                s.surface(i)
            );
            let sug = vec![match_case(&s.surface(i + 1), right)];
            if *sure {
                cx.push("preposition", a, b, msg, sug);
            } else {
                cx.push_maybe("preposition", a, b, msg, sug);
            }
            break;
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

/// Verbs that report speech or thought: "X said, Y…" is a quotation, not a splice; "told the
/// students it was…" has a complement without "that".
const REPORTING: &[&str] = &[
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
    "think",
    "thought",
    "believe",
    "believed",
    "found",
    "argue",
    "suggest",
    "suggests",
    "suggested",
    "know",
    "knew",
    "felt",
    "hope",
    "hoped",
    "expect",
    "expected",
    "claim",
    "claimed",
    "claims",
    "admit",
    "admitted",
    "realise",
    "realised",
    "realize",
    "realized",
];

const REPORTING_ING: &[&str] = &[
    "saying",
    "arguing",
    "claiming",
    "noting",
    "explaining",
    "suggesting",
    "showing",
    "stating",
    "thinking",
    "believing",
    "knowing",
    "finding",
    "writing",
    "telling",
    "reporting",
    "insisting",
    "assuming",
];

/// Like `clause_at`, also with a subject without a determiner ("union members lost…"), with a
/// prepositional phrase ("signals to that effect were…") or a quantity ("one of the groups
/// must…"); the verb must then be plainly finite.
fn clause_wide(s: &S<'_>, i: usize) -> Option<usize> {
    if let Some(v) = clause_at(s, i) {
        return Some(v);
    }
    let j = s.skip_adv_only(i);
    // "the English seized…", "the United States has…": a name after "the".
    if s.is(j, &["the"]) && s.tag(j + 1) == Tag::Proper {
        let mut e = j + 1;
        while s.tag(e) == Tag::Proper {
            e += 1;
        }
        let v = s.skip_adv(e);
        return (matches!(s.tag(v), Tag::Be | Tag::Have | Tag::Modal | Tag::Do)
            || (s.tag(v) == Tag::VerbS && s.bits(v) & L::PLURAL == 0)
            || (s.tag(v) == Tag::Past
                && matches!(
                    s.tag(v + 1),
                    Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Proper
                )))
        .then_some(v);
    }
    let np = if s.is(
        j,
        &["all", "some", "many", "most", "none", "both", "several", "few"],
    ) && s.is(j + 1, &["of"])
    {
        noun_phrase(s, j + 2, true)
    } else if matches!(
        s.tag(j),
        Tag::Det | Tag::Poss | Tag::Noun | Tag::Plural | Tag::Adj | Tag::Num
    ) || s.is(j, &["one", "each", "either", "neither"])
    {
        noun_phrase(s, j, true)
    } else {
        None
    }?;
    let v = s.skip_adv(np.end);
    let object_next = matches!(
        s.tag(v + 1),
        Tag::Det | Tag::Poss | Tag::Num | Tag::Pron | Tag::Subj
    ) || s.is(v + 1, &["that"]);
    let plain = matches!(s.tag(v), Tag::Be | Tag::Have | Tag::Modal | Tag::Do)
        || (s.tag(v) == Tag::VerbS && s.bits(v) & L::PLURAL == 0)
        // "the study means that…": a verb that is also a plural noun, after a singular subject
        // and before an object
        || (s.tag(v) == Tag::VerbS && np.num == Num::Sg && object_next)
        // "readers call less often": a plural subject and a plain verb (not also a noun) with
        // more after it
        || (s.tag(v) == Tag::Verb
            && np.num == Num::Pl
            && s.bits(v) & L::VERB != 0
            && s.bits(v) & (L::NOMINAL | L::ADJ) == 0
            && !s.punct(v + 1))
        || (s.tag(v) == Tag::Past && matches!(s.tag(v + 1), Tag::Det | Tag::Poss | Tag::Num | Tag::Pron));
    plain.then_some(v)
}

/// A word that opened a sentence, as it reads inside one: lower case, unless it is "I", a name
/// the parser saw, or a word the word list knows only with a capital ("Americans", "Roosevelt").
fn lower_word(w: &str, name: bool) -> String {
    let lower = w.to_lowercase();
    let lex = lexicon::get();
    let capital_only = w.chars().next().is_some_and(char::is_uppercase)
        && lex.exact(&lower).is_none()
        && lex.lookup(w).is_some();
    if w == "I" || name || capital_only || w.chars().skip(1).any(char::is_uppercase) {
        w.to_string()
    } else {
        lower
    }
}

/// Comma splices and fused sentences, from the clause parser (`clause::joins`): two
/// independent clauses joined by a comma alone, or by nothing.
fn comma_splice(cx: &mut Ctx<'_>, s: &S<'_>) {
    let v = clause::view(s);
    for j in clause::joins(&v) {
        let sj = j.right.subj;
        let personal = sj.kind == clause::SubjKind::Personal && !v.is(sj.head, &["this", "these", "you"]);
        match j.at {
            clause::At::Comma(c) => {
                // Sure when a whole sentence stands on each side: the first starts its segment
                // and the second opens with a pronoun or a linking adverb ("…, it is",
                // "…, however, the…").
                let sure = j.left_whole
                    && !j.imperative
                    && ((!j.phrase && personal && sj.a == c + 1) || j.right.linked);
                let msg = "A comma joins two complete sentences here.";
                let ra = j.right.a;
                // An opening phrase between them ("…, in 1858, Lincoln…", "…, raising too few
                // crops, they…") can belong to either sentence: the finding covers it, and the
                // fixes put the full stop before or after it.
                let pc = ra.saturating_sub(1);
                let (a, b, sugs) = if j.phrase
                    && ra > c + 2
                    && v.tag(pc) == Tag::Punct(',')
                    && clause::adjacent(&v, c, c + 1)
                    && (c + 1..ra).all(|x| clause::adjacent(&v, x, x + 1))
                {
                    let chars = &v.t.chars;
                    let phrase: String = chars[v.span(c + 1).0..v.span(pc).0].iter().collect();
                    let subj = v.surface(ra);
                    let lower = lower_word(&subj, sj.kind == clause::SubjKind::Name);
                    let first = v.surface(c + 1);
                    let phrase_lower = if v.tag(c + 1) == Tag::Proper {
                        phrase.clone()
                    } else {
                        format!("{}{}", first.to_lowercase(), &phrase[first.len()..])
                    };
                    let phrase_upper = format!("{}{}", match_case("A", &first), &phrase[first.len()..]);
                    (
                        v.span(c).0,
                        v.span(ra).1,
                        vec![
                            format!(". {phrase_upper}, {lower}"),
                            format!("; {phrase_lower}, {lower}"),
                            format!(", {phrase}. {}", match_case("A", &subj)),
                        ],
                    )
                } else if clause::adjacent(&v, c, c + 1) && v.word(c + 1) {
                    let next = v.surface(c + 1);
                    let lower = lower_word(&next, sj.kind == clause::SubjKind::Name && sj.a == c + 1);
                    let mut sugs = vec![format!("; {lower}"), format!(". {}", match_case("A", &next))];
                    if !j.right.linked {
                        sugs.push(format!(", and {lower}"));
                    }
                    (v.span(c).0, v.span(c + 1).1, sugs)
                } else {
                    (v.span(c).0, v.span(c).1, vec![";".to_string()])
                };
                if sure {
                    cx.push("comma_splice", a, b, msg, sugs);
                } else {
                    cx.push_maybe("comma_splice", a, b, msg, sugs);
                }
            }
            clause::At::Fused(p) if j.phrase => {
                // "…atrophied in the meantime, the AFL had…", "Smith revised the model in
                // 2015, he added…": the phrase can end the first sentence or start the second,
                // so the finding covers it and offers both.
                let ra = j.right.a;
                let pc = ra.saturating_sub(1);
                if ra <= p + 1
                    || v.tag(pc) != Tag::Punct(',')
                    || !(p - 1..ra).all(|x| clause::adjacent(&v, x, x + 1))
                {
                    continue;
                }
                let chars = &v.t.chars;
                let phrase: String = chars[v.span(p).0..v.span(pc).0]
                    .iter()
                    .collect::<String>()
                    .trim_end()
                    .to_string();
                let first = v.surface(p);
                let prev = v.surface(p - 1);
                let subj = v.surface(ra);
                let lower_subj = lower_word(&subj, sj.kind == clause::SubjKind::Name);
                let phrase_upper = format!("{}{}", match_case("A", &first), &phrase[first.len()..]);
                let msg = format!(
                    "Two complete sentences are joined here; \"{phrase}\" can end the first one or start the second."
                );
                let before = format!("{prev}. {phrase_upper}, {lower_subj}");
                let after = format!("{prev} {phrase}. {}", match_case("A", &subj));
                // A date usually ends the first sentence ("…closed in March 2020. It was…");
                // "in the meantime", "in addition" usually start the second.
                let sugs = if v.tag(pc - 1) == Tag::Num {
                    vec![after, before]
                } else {
                    vec![before, after]
                };
                cx.push_maybe("comma_splice", v.span(p - 1).0, v.span(ra).1, msg, sugs);
            }
            clause::At::Fused(p) => {
                let next = v.surface(p);
                let msg = format!(
                    "Two sentences may run together before \"{next}\" with no punctuation between them."
                );
                let (a, b, sugs) = if clause::adjacent(&v, p - 1, p) {
                    let prev = v.surface(p - 1);
                    let lower = lower_word(&next, sj.kind == clause::SubjKind::Name);
                    (
                        v.span(p - 1).0,
                        v.span(p).1,
                        vec![
                            format!("{prev}. {}", match_case("A", &next)),
                            format!("{prev}; {lower}"),
                        ],
                    )
                } else {
                    (v.span(p).0, v.span(p).1, vec![])
                };
                // Sure only when the second sentence opens with a personal pronoun with more
                // after its verb, after a whole first sentence.
                let sure = j.left_whole
                    && !j.imperative
                    && !j.phrase
                    && v.is(sj.head, &["he", "she", "they", "we", "i"])
                    && sj.a == p
                    && clause::complement(&v, &j.right.vg)
                    // (not when only the verb's frames say the clause is complete)
                    && clause::object_after(&v, &j.right.vg);
                if sure {
                    cx.push("run_on", a, b, msg, sugs);
                } else {
                    cx.push_maybe("run_on", a, b, msg, sugs);
                }
            }
        }
    }
}

/// A long sentence strung together with "and", "so" and "but" and no other punctuation.
fn fused(cx: &mut Ctx<'_>, s: &S<'_>) {
    let words = (0..s.len()).filter(|&i| s.word(i)).count();
    let start = first_word(s);
    if words < 40
        || cx
            .out
            .iter()
            .any(|f| f.rule == "run_on" && f.start >= s.span(start).0)
    {
        return;
    }
    let ands = (0..s.len()).filter(|&i| s.is(i, &["and", "so", "but"])).count();
    let inner = (0..s.len())
        .filter(|&i| {
            matches!(
                s.tag(i),
                Tag::Punct(',' | ';' | ':' | '(' | '\u{2014}' | '\u{2013}')
            )
        })
        .count();
    if ands >= 4 && inner == 0 {
        let (a, b) = s.range(start, s.len() - 1);
        cx.push_maybe(
            "run_on",
            a,
            b,
            format!("{words} words joined by \"and\", \"so\" or \"but\" with no other punctuation."),
            vec![],
        );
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
    let which = s.is(start, &["which"]) && s.tag(start + 1) != Tag::Punct(',');
    if !which
        && (0..s.len()).any(|i| {
            matches!(s.tag(i), Tag::Punct('=' | ':' | '"' | '\u{201C}')) || s.t.toks[s.k[i]].kind == Tk::Link
        })
    {
        return;
    }
    const SUBS: &[&str] = &[
        "if", "when", "whenever", "unless", "once", "whereas", "because", "although", "though", "since",
        "while",
    ];
    // "Especially because…", "Even though…": the subordinator comes second.
    let lead = usize::from(
        s.is(
            start,
            &[
                "especially",
                "particularly",
                "mainly",
                "largely",
                "partly",
                "even",
                "only",
            ],
        ) && s.is(start + 1, SUBS),
    );
    let sub_start = s.is(start + lead, SUBS);
    let no_comma = !(0..s.len()).any(|i| matches!(s.tag(i), Tag::Punct(',' | ';')));
    // The clause parser: a subordinate clause with no main clause anywhere after it, however
    // long, with or without commas ("Because …, and …."). Not "If so", "Because of" (below).
    let v = clause::view(s);
    let vstart = first_word(&v);
    let no_main = sub_start
        && !s.is(start + lead + 1, &["of", "so", "not"])
        && v.is(vstart + lead, SUBS)
        && !clause::main_after_sub(&v, vstart + lead);
    // (A short one with no comma: unless a main clause follows without its comma, "When
    // students read more they write better.")
    let short = sub_start && no_comma && words <= 15 && (no_main || !v.is(vstart + lead, SUBS));
    if short || which || no_main {
        let (a, b) = s.range(start, last);
        let msg = "This reads as part of a sentence: it has no main clause.";
        if short || which || (no_main && lead == 0 && no_comma && words <= 25) {
            cx.push("fragment", a, b, msg, vec![]);
        } else {
            cx.push_maybe("fragment", a, b, msg, vec![]);
        }
        return;
    }
    // No word that could be a verb at all: not an instruction ("Plot a histogram…"), not a
    // contraction ("Here's…"), not a reference or a title.
    let could_be_verb = |i: usize| {
        let opening = i == start || s.tag(i - 1) == Tag::Punct(',');
        matches!(
            s.tag(i),
            Tag::Be
                | Tag::Have
                | Tag::Do
                | Tag::Modal
                | Tag::VerbS
                | Tag::Past
                | Tag::Verb
                | Tag::Part
                | Tag::Ing
        ) || (s.word(i)
            && s.bits(i) & (L::VERB | L::VERB_S | L::PAST | L::PART | L::ING) != 0
            && (s.bits(i) & L::NOMINAL == 0
                // an instruction: "Plot a histogram…", "Next, put the candies…"
                || opening && s.bits(i) & L::VERB != 0 && matches!(s.tag(i + 1), Tag::Det | Tag::Poss | Tag::Pron | Tag::Subj | Tag::Num | Tag::Adj | Tag::Noun | Tag::Plural))
            && !(i > 0 && matches!(s.tag(i - 1), Tag::Det | Tag::Poss | Tag::Adj | Tag::Prep)))
            || s.w(i).contains('\'')
            || s.w(i).contains('\u{2019}')
    };
    // A word the lexicon allows as a finite verb right after a subject, whatever the tagger
    // chose ("This led to…", "American women saw…", "They each record…", "…the South fell to…").
    let finite_by_lexicon = |i: usize| {
        let w = s.w(i);
        let finite = s.bits(i) & (L::VERB_S | L::PAST) != 0
            || crate::lexicon::irregular(w).is_some_and(|(_, past, _)| *past == w);
        let mut b = i;
        while b > start && (matches!(s.tag(b - 1), Tag::Adv) || s.is(b - 1, &["each", "all", "both"])) {
            b -= 1;
        }
        let after_subject = b > start && matches!(s.tag(b - 1), Tag::Subj | Tag::Plural | Tag::Proper);
        s.word(i)
            && i > start
            && ((finite
                && (matches!(s.tag(i - 1), Tag::Noun | Tag::Plural | Tag::Proper | Tag::Subj | Tag::Pron | Tag::Num | Tag::Ing)
                    || s.is(i - 1, &["this", "that", "these", "those", "each", "all", "both"])
                    || (s.tag(i - 1) == Tag::Adj && s.bits(i - 1) & L::NOMINAL != 0 && s.bits(i) & L::VERB_S != 0)
                    // after an aside: "This, in turn, led…", "The coefficient, r, tells…"
                    || (matches!(s.tag(i - 1), Tag::Punct(',' | '\u{2014}' | '\u{2013}'))
                        && matches!(
                            s.tag(start),
                            Tag::Det | Tag::Num | Tag::Subj | Tag::Noun | Tag::Plural | Tag::Proper | Tag::Adj
                        ))))
                || (s.bits(i) & L::VERB != 0 && after_subject))
    };
    // "Round to the nearest whole number.", "Go to Appendix E…": an instruction.
    let instruction = s.word(start)
        && s.bits(start) & L::VERB != 0
        && matches!(s.tag(start + 1), Tag::To | Tag::Prep)
        && s.surface(start).chars().next().is_some_and(char::is_uppercase);
    let verbless = !instruction && !(start..s.len()).any(|i| could_be_verb(i) || finite_by_lexicon(i));
    let capitals = (start + 1..s.len())
        .filter(|&i| s.word(i) && s.surface(i).chars().next().is_some_and(char::is_uppercase))
        .count();
    // A reference or a title, not a sentence: mostly capitalised words, or "(2011)".
    let reference = capitals * 2 >= words.saturating_sub(1)
        || (1..s.len())
            .any(|i| s.tag(i) == Tag::Num && s.surface(i).len() == 4 && s.tag(i - 1) == Tag::Punct('('));
    // "Because of the war.", "Especially after the attack.", "Leading to a new law.": an
    // opening phrase with no finite verb anywhere after it.
    let opener = s.is(start, &["especially", "particularly", "including"])
        || (s.is(start, &["because"]) && s.is(start + 1, &["of"]))
        || (s.is(start, &["such"]) && s.is(start + 1, &["as"]))
        || (s.tag(start) == Tag::Ing && s.surface(start).chars().next().is_some_and(char::is_uppercase));
    let modal_need = (0..s.len()).any(|i| {
        s.is(i, &["need", "dare", "ought"])
            && matches!(s.tag(i + 1), Tag::Neg | Tag::To | Tag::Be | Tag::Verb)
    });
    // "Including…" and "Such as…" open a sentence only before a plainly finite verb ("Including
    // the students in the design improves usability").
    let strict = s.is(start, &["including", "such"]);
    // "Especially the Middle East.", "Including Martin Luther King Jr.": these openers make a
    // phrase, never a title, with or without a verb.
    let phrase_opener = strict || s.is(start, &["especially", "particularly"]);
    if opener
        && (!verbless || phrase_opener)
        && (strict
            || !(start + 1..s.len()).any(|i| {
                let w = s.w(i);
                finite_by_lexicon(i)
                    // after an opening -ing phrase, any word that can be a finite verb and is not
                    // inside a noun phrase or after "to": "Ignoring …, Bacon, with …, pursued…"
                    || (s.tag(start) == Tag::Ing
                        && s.word(i)
                        && (s.bits(i) & (L::VERB_S | L::PAST) != 0
                            || crate::lexicon::irregular(w).is_some_and(|(_, past, _)| *past == w))
                        && !matches!(s.tag(i - 1), Tag::Det | Tag::Prep | Tag::To)
                        && !s.is(i - 1, &["which", "who", "that", "whom"]))
            }))
        && words >= 4
        && (!reference || phrase_opener)
        && !modal_need
        && !clause::main_finite(
            &v,
            first_word(&v)
                + if s.tag(start) == Tag::Ing || strict && s.is(start, &["including"]) {
                    1
                } else {
                    2
                },
            strict,
        )
    {
        let (a, b) = s.range(start, last);
        cx.push_maybe(
            "fragment",
            a,
            b,
            "This has no main verb, so it reads as part of a sentence.",
            vec![],
        );
        return;
    }
    if verbless && words >= 4 && !reference {
        let (a, b) = s.range(start, last);
        cx.push_maybe(
            "fragment",
            a,
            b,
            "This has no main verb, so it reads as part of a sentence.",
            vec![],
        );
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

    fn with_sugs(text: &str, rule: &str) -> Vec<(String, Vec<String>)> {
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
            .filter(|f| f.rule == rule)
            .map(|f| (t.slice(f.start, f.end), f.suggestions.clone()))
            .collect()
    }

    /// The clause parser (ADR-0050 §13): comma splices and run-ons with fixes, fragments, and
    /// agreement across relative clauses.
    #[test]
    fn sentence_shape_from_the_clause_parser() {
        let f = with_sugs(
            "The results were clear, the hypothesis was supported.",
            "comma_splice",
        );
        assert_eq!(f[0].0, ", the");
        assert_eq!(f[0].1, vec!["; the", ". The", ", and the"]);
        let f = with_sugs("The results were clear the hypothesis was supported.", "run_on");
        assert_eq!(f[0].0, "clear the");
        assert_eq!(f[0].1, vec!["clear. The", "clear; the"]);
        // A phrase between the two sentences can go with either.
        let f = with_sugs(
            "Smith revised the model in 2015, he added two variables.",
            "comma_splice",
        );
        assert_eq!(f[0].0, "model in 2015, he");
        let f = with_sugs(
            "The unions atrophied in the meantime, the federation had learned from them.",
            "comma_splice",
        );
        assert_eq!(f[0].0, "atrophied in the meantime, the");
        assert!(f[0].1.contains(&"atrophied. In the meantime, the".to_string()));
        for ok in [
            "The results were clear, and the hypothesis was supported.",
            "Because the results were clear, the hypothesis was supported.",
            "The evidence they found was weak.",
            "The researchers argued, however, that the effect was small.",
            "Most students said the test was fair, and many said it was easy.",
            "The study was large, the sample was random, and the analysis was careful.",
        ] {
            assert!(
                found(ok)
                    .iter()
                    .all(|(r, _)| r != "comma_splice" && r != "run_on"),
                "{ok}: {:?}",
                found(ok)
            );
        }
        // Fragments: a subordinate clause with no main clause, however long; an -ing phrase.
        assert!(found("Because democracy and republic are often used interchangeably and many students may say the United States is a democracy.")
            .iter()
            .any(|(r, _)| r == "fragment"));
        assert!(
            found("Especially after the attack on the harbor and the entry into the war.")
                .iter()
                .any(|(r, _)| r == "fragment")
        );
        assert!(found("When students read more they write better.")
            .iter()
            .all(|(r, _)| r != "fragment"));
        assert!(found("If you are not sure, ask.")
            .iter()
            .all(|(r, _)| r != "fragment"));
        // ADR-0050 §15: sentences with a main clause the tagger misreads are not fragments.
        for ok in [
            "If the sample size increases, the standard deviation of the mean decreases.",
            "Although many farmers lost their land, some found work in the growing cities.",
            "Whenever possible, use active voice.",
            "When in doubt, leave it out.",
            "Only when the data are normal can we use this test.",
            "Including the subscribers in the design improves usability.",
            "Especially important is the choice of the sample size.",
            "This led to a debate among citizens over immigration.",
            "They each record their times for twenty commutes.",
            "Round to the nearest whole number.",
            "Confounding makes it difficult to draw valid conclusions.",
            "Nationally, 80 percent of adults own an automobile.",
            "Since the war was fought over slavery, questions of freedom, equality, and justice were central.",
        ] {
            assert!(
                found(ok).iter().all(|(r, _)| r != "fragment"),
                "{ok}: {:?}",
                found(ok)
            );
        }
        for bad in [
            "Including revocation in the event of loss or theft.",
            "Such as the cost of housing and the price of food.",
            "Especially the Middle East.",
            "Although the sample was large and the response rate was high.",
            "While many historians, including several in the South, disagree with this view.",
        ] {
            assert!(
                found(bad).iter().any(|(r, _)| r == "fragment"),
                "{bad}: {:?}",
                found(bad)
            );
        }
        // Verb frames: a clause after a noun with nothing missing is a new sentence; one with a
        // gap is a relative clause without "that".
        assert!(
            found("The model was trained on older data it did not account for the change in prices.")
                .iter()
                .any(|(r, _)| r == "run_on")
        );
        assert!(found("We collected the data the results were clear.")
            .iter()
            .any(|(r, _)| r == "run_on"));
        for ok in [
            "The data we collected showed a clear trend.",
            "The survey the results came from was small.",
            "The method it relies on in this study is new.",
            "They told me about a prospectus they had worked on a few months earlier.",
            "Amid disputes over the direction the company should take, Jobs clashed with the board.",
        ] {
            assert!(
                found(ok)
                    .iter()
                    .all(|(r, _)| r != "run_on" && r != "comma_splice"),
                "{ok}: {:?}",
                found(ok)
            );
        }
        // Instructions: two joined by a comma are a splice; a series closed by "and" is not.
        let f = with_sugs("Plot the data, label the axes.", "comma_splice");
        assert_eq!(f[0].1, vec!["; label", ". Label", ", and label"]);
        assert!(found("Open the file, select the text, and press the key.")
            .iter()
            .all(|(r, _)| r != "comma_splice"));
        // A name keeps its capital in a fix.
        let f = with_sugs(
            "Planters moved to Georgia to start new plantations, Americans were driving west.",
            "comma_splice",
        );
        assert!(
            f.iter().any(|(_, s)| s.contains(&"; Americans".to_string())),
            "{f:?}"
        );
        // Agreement across a relative clause.
        assert!(found("The studies that the committee reviewed was flawed.")
            .contains(&("agreement".into(), "was".into())));
        assert!(found("The students who attended the lecture was late.")
            .contains(&("agreement".into(), "was".into())));
        assert!(
            found("One matter in which the United States took a leading role were naval disarmament.")
                .contains(&("agreement".into(), "were".into()))
        );
        assert!(found("The studies that was reviewed by the panel were flawed.")
            .contains(&("agreement".into(), "was".into())));
        assert!(found("The studies that the committee reviewed were flawed.").is_empty());
    }
}
