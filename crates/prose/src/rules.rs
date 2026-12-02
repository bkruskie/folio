//! Folio's rules for one passage: grammar, punctuation, academic style and evidence. Each rule
//! reads the tokens and sentences of [`Text`] and reports what it found with char offsets.

use csm::{DocumentStyle, WritingBlockKind as K};

use crate::lists::*;
use crate::text::{Text, Tk, CITE, NOTE};
use crate::Found;

pub struct Ctx<'a> {
    pub t: &'a Text,
    pub kind: K,
    pub level: Option<u8>,
    pub style: DocumentStyle,
    pub out: Vec<Found>,
}

impl Ctx<'_> {
    pub fn push(
        &mut self,
        rule: &str,
        a: usize,
        b: usize,
        message: impl Into<String>,
        suggestions: Vec<String>,
    ) {
        if b <= a {
            return;
        }
        self.out.push(Found {
            start: a,
            end: b,
            rule: rule.to_string(),
            message: message.into(),
            suggestions,
            ..Default::default()
        });
    }
    /// Like `push`, with low confidence: shown as "worth a look", not as a problem.
    pub fn push_maybe(
        &mut self,
        rule: &str,
        a: usize,
        b: usize,
        message: impl Into<String>,
        suggestions: Vec<String>,
    ) {
        let n = self.out.len();
        self.push(rule, a, b, message, suggestions);
        if let Some(f) = self.out.get_mut(n) {
            f.maybe = true;
        }
    }
    fn body(&self) -> bool {
        matches!(self.kind, K::Paragraph | K::ListItem)
    }
    /// Body text (paragraphs and list items), where sentence-shape rules apply.
    pub fn body_text(&self) -> bool {
        self.body()
    }
    fn prose(&self) -> bool {
        matches!(self.kind, K::Paragraph | K::ListItem | K::Caption | K::TableCell)
    }
    fn w(&self, i: usize) -> String {
        self.t.tok_lower(i)
    }
    fn is_word(&self, i: usize) -> bool {
        self.t.toks.get(i).is_some_and(|k| k.kind == Tk::Word)
    }
    /// The next word token after `i`, if only spaces lie between.
    fn next_word(&self, i: usize) -> Option<usize> {
        let j = self.t.next_solid(i)?;
        (self.is_word(j) && self.t.toks[i + 1..j].iter().all(|k| k.kind == Tk::Space)).then_some(j)
    }
    fn prev_word(&self, i: usize) -> Option<usize> {
        let j = self.t.prev_solid(i)?;
        (self.is_word(j) && self.t.toks[j + 1..i].iter().all(|k| k.kind == Tk::Space)).then_some(j)
    }
}

/// Keep the first letter's case of `like` on `s`.
pub fn match_case(like: &str, s: &str) -> String {
    let upper = like.chars().next().is_some_and(char::is_uppercase);
    let all_upper =
        like.chars().filter(|c| c.is_alphabetic()).count() > 1 && like.chars().all(|c| !c.is_lowercase());
    if all_upper {
        return s.to_uppercase();
    }
    if upper {
        let mut c = s.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    } else {
        s.to_string()
    }
}

pub fn run(cx: &mut Ctx<'_>) {
    if cx.kind == K::Blockquote {
        // Quoted words are never corrected; only the evidence checks apply (document pass).
        punctuation_quotes(cx);
        return;
    }
    repeated_word(cx);
    punctuation(cx);
    punctuation_quotes(cx);
    if cx.kind == K::Heading {
        heading_period(cx);
        return;
    }
    a_an(cx);
    its(cx);
    agreement(cx);
    phrase_fixes(cx);
    contractions(cx);
    persons(cx);
    phrases(cx);
    overclaim(cx);
    hedges(cx);
    exclamation(cx);
    numeral_start(cx);
    eg_ie(cx);
    et_al(cx);
    ampersand(cx);
    if cx.prose() {
        evidence(cx);
    }
    if cx.body() {
        sentence_shape(cx);
        vague_this(cx);
    }
    crate::grammar::run(cx);
}

fn repeated_word(cx: &mut Ctx<'_>) {
    const ALLOWED: &[&str] = &["had", "that", "do", "very", "bye", "so", "really", "no"];
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        if let Some(j) = cx.next_word(i) {
            let (a, b) = (cx.w(i), cx.w(j));
            // "that that effect" is fine; "that that the model" is a slip.
            let that_slip = a == "that"
                && b == "that"
                && cx.next_word(j).is_some_and(|m| {
                    matches!(
                        cx.w(m).as_str(),
                        "the"
                            | "a"
                            | "an"
                            | "this"
                            | "these"
                            | "it"
                            | "they"
                            | "he"
                            | "she"
                            | "we"
                            | "there"
                            | "its"
                            | "their"
                    )
                });
            // "the The KKK…": a title that starts with the same word.
            let title = cx.t.tok_str(j).chars().next().is_some_and(char::is_uppercase)
                && cx.t.tok_str(i).chars().next().is_some_and(char::is_lowercase);
            if a == b && !title && (!ALLOWED.contains(&a.as_str()) || that_slip) {
                let (s, e) = (cx.t.toks[i].end, cx.t.toks[j].end);
                let word = cx.t.tok_str(j);
                cx.push(
                    "repeated_word",
                    s,
                    e,
                    format!("\"{word}\" appears twice in a row."),
                    vec![String::new()],
                );
            }
        }
    }
}

fn punctuation(cx: &mut Ctx<'_>) {
    let t = cx.t;
    let n = t.toks.len();
    let mut parens: Vec<usize> = Vec::new();
    for i in 0..n {
        let k = t.toks[i];
        match k.kind {
            Tk::Space => {
                let len = k.end - k.start;
                let inside = i > 0 && i + 1 < n;
                if len > 1 && inside && t.chars[k.start..k.end].iter().all(|c| *c == ' ') {
                    cx.push(
                        "double_space",
                        k.start,
                        k.end,
                        "More than one space.",
                        vec![" ".into()],
                    );
                }
                if inside {
                    if let Tk::Punct(p @ (',' | '.' | ';' | ':' | '?' | '!')) = t.toks[i + 1].kind {
                        // ". . ." ellipses and a mark after a citation stay.
                        let ellipsis = p == '.'
                            && t.toks.get(i + 2).is_some_and(|x| x.kind == Tk::Space)
                            && t.toks.get(i + 3).is_some_and(|x| x.kind == Tk::Punct('.'));
                        // ".05" is a number, not a full stop.
                        let decimal = t
                            .toks
                            .get(i + 2)
                            .is_some_and(|x| x.kind == Tk::Number && x.start == k.end + 1);
                        let prev_ok = !decimal
                            && matches!(
                                t.toks[i - 1].kind,
                                Tk::Word | Tk::Number | Tk::Punct(')' | '"' | '\u{201D}')
                            );
                        if !ellipsis && prev_ok {
                            cx.push(
                                "space_before_punct",
                                k.start,
                                k.end + 1,
                                format!("Space before \"{p}\"."),
                                vec![p.to_string()],
                            );
                        }
                    }
                }
            }
            Tk::Punct(p @ (',' | ';' | ':')) => {
                if let Some(nx) = t.toks.get(i + 1) {
                    let c = t.chars[nx.start];
                    // ("1:Edit" on a calculator key, "3:2" are not prose)
                    let after_word = i > 0 && t.toks[i - 1].kind == Tk::Word;
                    if nx.kind == Tk::Word && after_word && c.is_alphabetic() {
                        cx.push(
                            "missing_space",
                            k.start,
                            nx.start + 1,
                            format!("No space after \"{p}\"."),
                            vec![format!("{p} {c}")],
                        );
                    }
                }
                if let Some(nx) = t.toks.get(i + 1) {
                    if nx.kind == Tk::Punct(p) {
                        cx.push(
                            "repeated_punct",
                            k.start,
                            nx.end,
                            format!("\"{p}{p}\""),
                            vec![p.to_string()],
                        );
                    }
                }
            }
            Tk::Punct('.') => {
                // "word.Next" with no space (not abbreviations like U.S. or e.g.).
                if let (Some(pv), Some(nx)) = (i.checked_sub(1).map(|j| t.toks[j]), t.toks.get(i + 1)) {
                    let pw: String = t.slice(pv.start, pv.end);
                    if pv.kind == Tk::Word
                        && nx.kind == Tk::Word
                        && pw.chars().count() >= 3
                        && pw.chars().all(char::is_lowercase)
                        && t.chars[nx.start].is_uppercase()
                        && t.toks.get(i + 2).is_none_or(|x| x.kind != Tk::Punct('.'))
                    {
                        cx.push(
                            "missing_space",
                            k.start,
                            nx.start + 1,
                            "No space after the full stop.",
                            vec![format!(". {}", t.chars[nx.start])],
                        );
                    }
                }
                // ".." but not "..."
                if t.toks.get(i + 1).is_some_and(|x| x.kind == Tk::Punct('.'))
                    && t.toks.get(i + 2).is_none_or(|x| x.kind != Tk::Punct('.'))
                    && (i == 0 || t.toks[i - 1].kind != Tk::Punct('.'))
                {
                    cx.push(
                        "repeated_punct",
                        k.start,
                        k.start + 2,
                        "Two full stops.",
                        vec![".".into()],
                    );
                }
            }
            Tk::Punct(p @ ('!' | '?')) => {
                if let Some(nx) = t.toks.get(i + 1) {
                    if matches!(nx.kind, Tk::Punct('!' | '?'))
                        && (i == 0 || !matches!(t.toks[i - 1].kind, Tk::Punct('!' | '?')))
                    {
                        let mut e = i + 1;
                        while e + 1 < n && matches!(t.toks[e + 1].kind, Tk::Punct('!' | '?')) {
                            e += 1;
                        }
                        cx.push(
                            "repeated_punct",
                            k.start,
                            t.toks[e].end,
                            "Repeated punctuation.",
                            vec![p.to_string()],
                        );
                    }
                }
            }
            Tk::Punct('(') => parens.push(k.start),
            Tk::Punct(')') => {
                // A list marker "a)" or "1)" at a sentence start has no opening bracket.
                let marker = i > 0
                    && matches!(t.toks[i - 1].kind, Tk::Word | Tk::Number)
                    && t.toks[i - 1].end - t.toks[i - 1].start <= 2
                    && (i == 1 || matches!(t.toks[i - 2].kind, Tk::Space | Tk::Break));
                if parens.pop().is_none() && !marker {
                    cx.push(
                        "unmatched_paren",
                        k.start,
                        k.end,
                        "This closing bracket has no opening bracket.",
                        vec![],
                    );
                }
            }
            _ => {}
        }
    }
    for p in parens {
        cx.push(
            "unmatched_paren",
            p,
            p + 1,
            "This bracket is never closed.",
            vec![],
        );
    }
}

fn punctuation_quotes(cx: &mut Ctx<'_>) {
    for &(p, ch) in &cx.t.unmatched_quotes {
        let msg = if matches!(ch, '\u{201D}') {
            "This closing quotation mark has no opening one."
        } else {
            "This quotation mark is never closed."
        };
        cx.push("unmatched_quote", p, p + 1, msg, vec![]);
    }
}

fn heading_period(cx: &mut Ctx<'_>) {
    let t = cx.t;
    if cx.level.unwrap_or(1) > 3 {
        return;
    }
    let Some(last) = t
        .toks
        .iter()
        .rposition(|k| !matches!(k.kind, Tk::Space | Tk::Break))
    else {
        return;
    };
    if t.toks[last].kind == Tk::Punct('.') && last > 0 && t.toks[last - 1].kind == Tk::Word {
        let k = t.toks[last];
        cx.push(
            "heading_period",
            k.start,
            k.end,
            "This heading ends with a full stop.",
            vec![String::new()],
        );
    }
}

fn a_an(cx: &mut Ctx<'_>) {
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        let w = cx.w(i);
        if w != "a" && w != "an" {
            continue;
        }
        // "A" as a letter or grade ("Appendix A", "an A grade") is skipped when capitalised mid-sentence.
        let surface = cx.t.tok_str(i);
        if surface == "A" && !cx.t.starts_sentence(i) {
            continue;
        }
        // "a and b", "A or B": letters, not articles.
        if cx
            .next_word(i)
            .is_some_and(|j| matches!(cx.w(j).as_str(), "and" | "or" | "is" | "are" | "was" | "were" | "and/or"))
        {
            continue;
        }
        let Some(j) = cx.next_word(i).or_else(|| {
            let j = cx.t.next_solid(i)?;
            (cx.t.toks[j].kind == Tk::Number).then_some(j)
        }) else {
            continue;
        };
        let next: Vec<char> = cx.t.chars[cx.t.toks[j].start..cx.t.toks[j].end].to_vec();
        let sound = if cx.t.toks[j].kind == Tk::Number {
            // 8, 11, 18, 80… start with a vowel sound.
            let d: String = next.iter().take_while(|c| c.is_ascii_digit()).collect();
            Some(d.starts_with('8') || d == "11" || d == "18" || (d.starts_with("11") && d.len() == 5))
        } else {
            crate::sound::vowel_sound(&next.iter().collect::<String>())
        };
        let want = match sound {
            Some(true) => "an",
            Some(false) => "a",
            None => continue,
        };
        if w != want {
            let k = cx.t.toks[i];
            let nw: String = next.iter().collect();
            // An abbreviation may be said letter by letter or as a word ("a FAQ", "an FAQ"):
            // worth a look only.
            let letters: Vec<char> = nw.chars().take_while(|c| c.is_alphabetic()).collect();
            let abbreviation = letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase());
            if abbreviation {
                cx.push_maybe(
                    "a_an",
                    k.start,
                    k.end,
                    format!("If \"{nw}\" is read letter by letter, use \"{want}\"."),
                    vec![match_case(&surface, want)],
                );
                continue;
            }
            cx.push(
                "a_an",
                k.start,
                k.end,
                format!("Use \"{want}\" before \"{nw}\"."),
                vec![match_case(&surface, want)],
            );
        }
    }
}

fn its(cx: &mut Ctx<'_>) {
    const AFTER_ITS_WRONG: &[&str] = &[
        "a",
        "an",
        "been",
        "not",
        "going",
        "being",
        "also",
        "clear",
        "possible",
        "likely",
        "important",
        "true",
        "difficult",
        "unclear",
        "necessary",
    ];
    const AFTER_ITS_RIGHT: &[&str] = &[
        "own", "purpose", "role", "impact", "effect", "effects", "use", "value", "size", "ability",
        "members", "history", "own,", "way", "people", "citizens", "users", "goals", "aim", "aims",
        "findings", "results",
    ];
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        let w = cx.w(i);
        let Some(j) = cx.next_word(i) else { continue };
        let nx = cx.w(j);
        let k = cx.t.toks[i];
        let surface = cx.t.tok_str(i);
        if w == "its" && AFTER_ITS_WRONG.contains(&nx.as_str()) {
            // "its likely cause", "its important role": an adjective before a noun is possessive.
            if matches!(
                nx.as_str(),
                "clear"
                    | "possible"
                    | "likely"
                    | "important"
                    | "true"
                    | "difficult"
                    | "unclear"
                    | "necessary"
            ) && cx
                .next_word(j)
                .is_some_and(|m| !matches!(cx.w(m).as_str(), "that" | "to"))
            {
                continue;
            }
            cx.push(
                "its_its",
                k.start,
                k.end,
                "Did you mean \"it is\" (or \"it has\")? \"Its\" shows possession.",
                vec![match_case(
                    &surface,
                    if nx == "been" { "it has" } else { "it is" },
                )],
            );
        } else if (w == "it's") && AFTER_ITS_RIGHT.contains(&nx.as_str()) {
            cx.push(
                "its_its",
                k.start,
                k.end,
                "Possession is \"its\", without an apostrophe.",
                vec![match_case(&surface, "its")],
            );
        }
    }
}

fn clause_start(cx: &Ctx<'_>, i: usize) -> bool {
    if cx.t.starts_sentence(i) {
        return true;
    }
    match cx.t.prev_solid(i) {
        Some(p) => match cx.t.toks[p].kind {
            Tk::Punct(',' | ';' | ':') => true,
            Tk::Word => matches!(
                cx.w(p).as_str(),
                "and"
                    | "but"
                    | "because"
                    | "so"
                    | "if"
                    | "when"
                    | "although"
                    | "while"
                    | "since"
                    | "or"
                    | "whereas"
                    | "though"
            ),
            _ => false,
        },
        None => true,
    }
}

fn agreement(cx: &mut Ctx<'_>) {
    let fixes_3sg: &[(&str, &str)] = &[
        ("don't", "doesn't"),
        ("do", "does"),
        ("have", "has"),
        ("are", "is"),
        ("were", "was"),
    ];
    let fixes_pl: &[(&str, &str)] = &[
        ("doesn't", "don't"),
        ("does", "do"),
        ("has", "have"),
        ("is", "are"),
        ("was", "were"),
    ];
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        let w = cx.w(i);
        let Some(j) = cx.next_word(i) else { continue };
        let v = cx.w(j);
        let k = cx.t.toks[j];
        let vs = cx.t.tok_str(j);
        let mut fix: Option<&str> = None;
        // "he", "she", "they", "we" and "I" are always subjects; "it" and "you" can be objects
        // ("to it", "for you"), so they need a clause start or a word other than a preposition
        // before them.
        let prev_w = cx.t.prev_solid(i).map(|p| cx.w(p)).unwrap_or_default();
        let object_slot = crate::tagger::PREPS.contains(&prev_w.as_str())
            || matches!(prev_w.as_str(), "to" | "make" | "makes" | "made" | "find" | "found" | "consider" | "considered" | "keep" | "kept" | "let" | "help");
        let subject_slot = |pronoun: &str| {
            clause_start(cx, i) || matches!(pronoun, "he" | "she" | "they" | "we" | "i") || !object_slot
        };
        // "were" after he/she/it is a subjunctive after "if", "as if", "as though", "wish".
        let subjunctive = {
            let before: String = cx.t.chars[..cx.t.toks[i].start].iter().collect::<String>().to_lowercase();
            before
                .split_whitespace()
                .rev()
                .take(4)
                .any(|x| matches!(x.trim_matches(|c: char| !c.is_alphabetic()), "if" | "as" | "though" | "wish" | "wished" | "suppose" | "imagine" | "even"))
        };
        if matches!(w.as_str(), "he" | "she" | "it") && subject_slot(&w) {
            // "do" may be emphatic in questions.
            fix = fixes_3sg
                .iter()
                .find(|(a, _)| *a == v && (*a != "were" || !subjunctive) && *a != "do")
                .map(|(_, b)| *b);
            if v == "have" && cx.t.prev_solid(i).is_some_and(|p| cx.w(p) == "that") {
                fix = None;
            }
        } else if matches!(w.as_str(), "this") && clause_start(cx, i) && matches!(v.as_str(), "are" | "were") {
            fix = Some(if v == "are" { "is" } else { "was" });
        } else if matches!(w.as_str(), "these" | "those") && clause_start(cx, i) && matches!(v.as_str(), "is" | "was") {
            fix = Some(if v == "is" { "are" } else { "were" });
        } else if matches!(w.as_str(), "they" | "we" | "you") && subject_slot(&w) {
            fix = fixes_pl
                .iter()
                .find(|(a, _)| *a == v && *a != "does")
                .map(|(_, b)| *b);
        } else if w == "i" {
            fix = match v.as_str() {
                "doesn't" => Some("don't"),
                "has" => Some("have"),
                "is" => Some("am"),
                _ => None,
            };
        }
        if let Some(f) = fix {
            let subject = cx.t.tok_str(i);
            cx.push(
                "agreement",
                k.start,
                k.end,
                format!("\"{subject}\" takes \"{f}\", not \"{vs}\"."),
                vec![match_case(&vs, f)],
            );
            continue;
        }
        // "there is many", "there was several"
        if w == "there" && matches!(v.as_str(), "is" | "was" | "isn't" | "wasn't" | "there's") {
            if let Some(m) = cx.next_word(j) {
                let q = cx.w(m);
                let q2 = cx.next_word(m).map(|x| cx.w(x)).unwrap_or_default();
                const PLURAL_Q: &[&str] = &[
                    "many", "several", "numerous", "various", "multiple", "two", "three", "four", "five",
                    "six", "seven", "eight", "nine", "ten", "both", "few",
                ];
                if PLURAL_Q.contains(&q.as_str()) || (q == "a" && q2 == "few") || (q == "a" && q2 == "number")
                {
                    let f = match v.as_str() {
                        "is" => "are",
                        "was" => "were",
                        "isn't" => "aren't",
                        _ => "weren't",
                    };
                    cx.push(
                        "agreement",
                        k.start,
                        k.end,
                        format!("With a plural, write \"there {f}\"."),
                        vec![match_case(&vs, f)],
                    );
                }
            }
        }
        // "each of the results are", "one of the reasons are" (not "for each of the levels are":
        // there the subject comes before the preposition)
        let after_prep = cx
            .t
            .prev_solid(i)
            .is_some_and(|p| crate::tagger::PREPS.contains(&cx.w(p).as_str()));
        if matches!(w.as_str(), "each" | "one" | "neither" | "either") && v == "of" && !after_prep {
            if let Some(d) = cx.next_word(j) {
                if matches!(
                    cx.w(d).as_str(),
                    "the" | "these" | "those" | "their" | "our" | "its" | "his" | "her" | "my"
                ) {
                    if let Some(nn) = cx.next_word(d) {
                        if cx.w(nn).ends_with('s') {
                            if let Some(vb) = cx.next_word(nn) {
                                let vw = cx.w(vb);
                                let f = match vw.as_str() {
                                    "are" => Some("is"),
                                    "were" => Some("was"),
                                    "have" => Some("has"),
                                    _ => None,
                                };
                                if let Some(f) = f {
                                    let kk = cx.t.toks[vb];
                                    let surface = cx.t.tok_str(vb);
                                    cx.push(
                                        "agreement",
                                        kk.start,
                                        kk.end,
                                        format!(
                                            "The subject is \"{}\" (one), so the verb is \"{f}\".",
                                            cx.t.tok_str(i)
                                        ),
                                        vec![match_case(&surface, f)],
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn phrase_fixes(cx: &mut Ctx<'_>) {
    for modal in ["could", "should", "would", "must", "might", "may"] {
        for (a, b) in cx.t.find_phrase(&format!("{modal} of")) {
            // "the might of the army", "in May of 2020": a noun, not a verb.
            let before: String = cx.t.chars[..a].iter().collect::<String>().to_lowercase();
            let prev = before.split_whitespace().last().unwrap_or("");
            if matches!(prev, "the" | "a" | "its" | "their" | "his" | "her" | "our" | "full" | "in" | "of")
                || cx.t.chars.get(a).is_some_and(|c| c.is_uppercase()) && !cx.t.starts_sentence_at(a)
            {
                continue;
            }
            let s = cx.t.slice(a, a + modal.len());
            cx.push(
                "could_of",
                a,
                b,
                format!("\"{s} of\" should be \"{s} have\"."),
                vec![format!("{s} have")],
            );
        }
    }
    for cmp in [
        "more", "less", "fewer", "better", "worse", "greater", "higher", "lower", "larger", "smaller",
        "rather", "other", "older", "younger", "faster", "slower", "stronger", "weaker",
    ] {
        for (a, b) in cx.t.find_phrase(&format!("{cmp} then")) {
            let s = cx.t.slice(a, a + cmp.len());
            cx.push(
                "then_than",
                a + cmp.len() + 1,
                b,
                "In a comparison, use \"than\".",
                vec!["than".to_string()],
            );
            let _ = s;
        }
    }
    for det in [
        "an",
        "the",
        "a",
        "no",
        "any",
        "positive",
        "negative",
        "significant",
        "little",
        "major",
        "direct",
        "this",
        "strong",
        "small",
        "large",
        "an important",
    ] {
        for prep in ["on", "of"] {
            for (a, b) in cx.t.find_phrase(&format!("{det} affect {prep}")) {
                let s = a + det.len() + 1;
                let e = s + "affect".len();
                let sug = if det == "an" {
                    None
                } else {
                    Some("effect".to_string())
                };
                let _ = b;
                if let Some(sug) = sug {
                    cx.push(
                        "affect_effect",
                        s,
                        e,
                        "As a noun meaning a result, this is \"effect\".",
                        vec![sug],
                    );
                } else {
                    cx.push(
                        "affect_effect",
                        a,
                        e,
                        "As a noun meaning a result, this is \"an effect\".",
                        vec![match_case(&cx.t.slice(a, a + 2), "an effect")],
                    );
                }
            }
        }
    }
    const COUNTABLE: &[&str] = &[
        "people",
        "students",
        "participants",
        "studies",
        "cases",
        "years",
        "items",
        "times",
        "words",
        "errors",
        "respondents",
        "children",
        "patients",
        "employees",
        "countries",
        "sources",
        "papers",
        "articles",
        "examples",
        "questions",
        "members",
        "users",
        "individuals",
        "deaths",
        "jobs",
        "schools",
    ];
    for n in COUNTABLE {
        for (a, _b) in cx.t.find_phrase(&format!("less {n}")) {
            let s = cx.t.slice(a, a + 4);
            cx.push(
                "less_fewer",
                a,
                a + 4,
                format!("\"{n}\" can be counted, so formal writing uses \"fewer\"."),
                vec![match_case(&s, "fewer")],
            );
        }
    }
}

fn contractions(cx: &mut Ctx<'_>) {
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        let w = cx.w(i);
        if !w.contains('\'') {
            continue;
        }
        let Some((_, full)) = CONTRACTIONS.iter().find(|(c, _)| *c == w) else {
            continue;
        };
        let surface = cx.t.tok_str(i);
        let next = cx.next_word(i).map(|j| cx.w(j)).unwrap_or_default();
        // "it's been" / "that's had" → has.
        let full = if w.ends_with("'s") && matches!(next.as_str(), "been" | "had" | "got" | "gotten") {
            full.replace(" is", " has")
        } else {
            full.to_string()
        };
        let k = cx.t.toks[i];
        let sug = if full.starts_with('I') {
            full.clone()
        } else {
            match_case(&surface, &full)
        };
        cx.push(
            "contraction",
            k.start,
            k.end,
            format!("\"{surface}\" is a contraction of \"{full}\"."),
            vec![sug],
        );
    }
}

fn persons(cx: &mut Ctx<'_>) {
    const FIRST: &[&str] = &[
        "i",
        "me",
        "my",
        "mine",
        "myself",
        "we",
        "us",
        "our",
        "ours",
        "ourselves",
    ];
    const SECOND: &[&str] = &["you", "your", "yours", "yourself", "yourselves"];
    for i in 0..cx.t.toks.len() {
        if !cx.is_word(i) {
            continue;
        }
        let w = cx.w(i);
        let k = cx.t.toks[i];
        let surface = cx.t.tok_str(i);
        if FIRST.contains(&w.as_str()) {
            // "US" (the country) is not "us".
            if surface == "US" {
                continue;
            }
            cx.push(
                "first_person",
                k.start,
                k.end,
                format!("\"{surface}\" is first person."),
                vec![],
            );
        } else if SECOND.contains(&w.as_str()) {
            cx.push(
                "second_person",
                k.start,
                k.end,
                format!("\"{surface}\" addresses the reader directly."),
                vec![],
            );
        }
    }
}

fn phrases(cx: &mut Ctx<'_>) {
    for (p, subs) in INFORMAL {
        for (a, b) in cx.t.find_phrase(p) {
            // "a lot of" is reported once, not again as "a lot".
            if *p == "a lot" && cx.t.find_phrase("a lot of").iter().any(|&(x, _)| x == a) {
                continue;
            }
            if *p == "kind of" || *p == "sort of" {
                // "a kind of", "this sort of" are fine (a type of).
                let before: String = cx.t.lower[a.saturating_sub(5)..a].iter().collect();
                if before.ends_with("a ")
                    || before.ends_with("this ")
                    || before.ends_with("that ")
                    || before.ends_with("one ")
                    || before.ends_with("the ")
                    || before.ends_with("any ")
                    || before.ends_with("what ")
                {
                    continue;
                }
            }
            let s = cx.t.slice(a, b);
            let sug = subs.iter().map(|x| match_case(&s, x)).collect();
            cx.push("informal", a, b, format!("\"{s}\" is informal."), sug);
        }
    }
    for (p, subs) in WORDY {
        for (a, b) in cx.t.find_phrase(p) {
            if *p == "a number of"
                && cx
                    .t
                    .find_phrase("a large number of")
                    .iter()
                    .any(|&(x, y)| x <= a && b <= y)
            {
                continue;
            }
            if *p == "the majority of" || *p == "a majority of" {
                // fine before a count noun; still wordy, kept.
            }
            let s = cx.t.slice(a, b);
            // An empty replacement removes the phrase and the space after it.
            let (b2, sug): (usize, Vec<String>) = if subs.len() == 1 && subs[0].is_empty() {
                let b2 = if cx.t.chars.get(b) == Some(&' ') { b + 1 } else { b };
                (b2, vec![String::new()])
            } else {
                (b, subs.iter().map(|x| match_case(&s, x)).collect())
            };
            let msg = if sug.first().is_some_and(String::is_empty) {
                format!("\"{s}\" can usually be cut; start with what you want to note.")
            } else if sug.is_empty() {
                format!("\"{s}\" is often vague; say exactly how the things relate.")
            } else {
                format!("\"{s}\" can be shorter.")
            };
            cx.push("wordy", a, b2, msg, sug);
        }
    }
    for (p, subs) in NOMINALISATIONS {
        for (a, b) in cx.t.find_phrase(p) {
            let s = cx.t.slice(a, b);
            cx.push(
                "nominalisation",
                a,
                b,
                format!("\"{s}\" hides the verb."),
                subs.iter().map(|x| match_case(&s, x)).collect(),
            );
        }
    }
}

fn overclaim(cx: &mut Ctx<'_>) {
    for (p, subs) in OVERCLAIM {
        for (a, b) in cx.t.find_phrase(p) {
            let s = cx.t.slice(a, b);
            // "prove" as part of "improve" can't match (word boundaries); "never" after "had"/"have"
            // in a factual sense is still reported: the student decides.
            cx.push(
                "overclaim",
                a,
                b,
                format!("\"{s}\" claims certainty."),
                subs.iter().map(|x| match_case(&s, x)).collect(),
            );
        }
    }
}

fn hedges(cx: &mut Ctx<'_>) {
    let mut reported: Vec<(usize, usize)> = Vec::new();
    for (p, sub) in DOUBLE_HEDGES {
        for (a, b) in cx.t.find_phrase(p) {
            let s = cx.t.slice(a, b);
            cx.push(
                "hedge_stack",
                a,
                b,
                format!("\"{s}\" hedges twice."),
                vec![match_case(&s, sub)],
            );
            reported.push((a, b));
        }
    }
    for s in &cx.t.sentences {
        let words = cx.t.words_of(s);
        let hedges: Vec<usize> = words
            .iter()
            .copied()
            .filter(|&i| HEDGES.contains(&cx.w(i).as_str()))
            .collect();
        if hedges.len() >= 3 && !reported.iter().any(|&(a, b)| a >= s.start && b <= s.end) {
            let (a, b) = (
                cx.t.toks[hedges[0]].start,
                cx.t.toks[*hedges.last().unwrap_or(&hedges[0])].end,
            );
            cx.push(
                "hedge_stack",
                a,
                b,
                format!("{} hedging words in one sentence.", hedges.len()),
                vec![],
            );
        }
    }
}

fn exclamation(cx: &mut Ctx<'_>) {
    for k in &cx.t.toks {
        if k.kind == Tk::Punct('!') {
            cx.out.push(Found {
                start: k.start,
                end: k.end,
                rule: "exclamation".into(),
                message: "An exclamation mark in academic prose.".into(),
                suggestions: vec![".".into()],
                ..Default::default()
            });
        }
    }
}

fn numeral_start(cx: &mut Ctx<'_>) {
    if !cx.prose() {
        return;
    }
    for s in &cx.t.sentences {
        let Some(first) = (s.t0..s.t1).find(|&i| !matches!(cx.t.toks[i].kind, Tk::Space | Tk::Break)) else {
            continue;
        };
        // A value on its own ("19" in a table cell) is not a sentence: only a sentence with
        // words after its numeral is flagged.
        if cx.t.toks[first].kind == Tk::Number && (first + 1..s.t1).any(|i| cx.t.toks[i].kind == Tk::Word) {
            let k = cx.t.toks[first];
            let num = cx.t.slice(k.start, k.end);
            // A year or a list number ("1.") is allowed by some styles; years are skipped.
            if num.len() == 4 && num.starts_with(['1', '2'])
                || cx
                    .t
                    .toks
                    .get(first + 1)
                    .is_some_and(|x| matches!(x.kind, Tk::Punct('.' | ')')))
            {
                continue;
            }
            cx.out.push(Found {
                start: k.start,
                end: k.end,
                rule: "numeral_start".into(),
                message: format!("The sentence starts with the numeral \"{num}\"."),
                suggestions: vec![],
                ..Default::default()
            });
        }
    }
}

fn eg_ie(cx: &mut Ctx<'_>) {
    if !matches!(cx.style, DocumentStyle::Apa7 | DocumentStyle::Chicago17) {
        return;
    }
    for ab in ["e.g.", "i.e."] {
        for (a, b) in cx.t.find_phrase(ab) {
            if cx.t.chars.get(b) != Some(&',') {
                cx.push(
                    "eg_ie_comma",
                    a,
                    b,
                    format!("Add a comma after \"{ab}\"."),
                    vec![format!("{},", cx.t.slice(a, b))],
                );
            }
        }
        // find_phrase needs a boundary after the final "."; "e.g.," has one.
    }
}

fn et_al(cx: &mut Ctx<'_>) {
    for wrong in ["et. al.", "et. al", "et al ", "et al,", "etal.", "et.al."] {
        for (a, b) in find_raw(&cx.t.lower, wrong) {
            let end = if wrong.ends_with(' ') || wrong.ends_with(',') {
                b - 1
            } else {
                b
            };
            // "et al" followed by "." is right.
            if (wrong == "et al " || wrong == "et al,") && cx.t.chars.get(a + 5) == Some(&'.') {
                continue;
            }
            if a > 0 && cx.t.chars[a - 1].is_alphabetic() {
                continue;
            }
            cx.push(
                "et_al",
                a,
                end,
                "Write \"et al.\" (one full stop, after \"al\").",
                vec!["et al.".into()],
            );
        }
    }
    for (a, b) in find_raw(&cx.t.chars.to_vec(), "Et al.") {
        if !cx.t.starts_sentence_at(a) {
            cx.push(
                "et_al",
                a,
                b,
                "\"et al.\" is lower case after an author's name.",
                vec!["et al.".into()],
            );
        }
    }
}

impl Text {
    pub fn starts_sentence_at(&self, p: usize) -> bool {
        self.toks
            .iter()
            .position(|k| k.start == p)
            .is_some_and(|i| self.starts_sentence(i))
    }
}

pub fn find_raw(hay: &[char], needle: &str) -> Vec<(usize, usize)> {
    let n: Vec<char> = needle.chars().collect();
    let mut out = Vec::new();
    if n.is_empty() || n.len() > hay.len() {
        return out;
    }
    for i in 0..=hay.len() - n.len() {
        if hay[i..i + n.len()] == n[..] {
            out.push((i, i + n.len()));
        }
    }
    out
}

fn ampersand(cx: &mut Ctx<'_>) {
    if cx.style != DocumentStyle::Apa7 {
        return;
    }
    // "Smith & Lee (2020)" in running text: "&" outside brackets followed by a name and "(year".
    let t = cx.t;
    let mut depth = 0i32;
    for i in 0..t.toks.len() {
        match t.toks[i].kind {
            Tk::Punct('(') => depth += 1,
            Tk::Punct(')') => depth -= 1,
            Tk::Punct('&') if depth == 0 => {
                let prev = cx.prev_word(i);
                let next = cx.next_word(i);
                if let (Some(p), Some(nx)) = (prev, next) {
                    let cap = |j: usize| t.chars[t.toks[j].start].is_uppercase();
                    let then_year = t.next_solid(nx).is_some_and(|m| t.toks[m].kind == Tk::Punct('('))
                        && t.next_solid(nx)
                            .and_then(|m| t.next_solid(m))
                            .is_some_and(|y| t.toks[y].kind == Tk::Number);
                    if cap(p) && cap(nx) && then_year {
                        let k = t.toks[i];
                        cx.push(
                            "ampersand",
                            k.start,
                            k.end,
                            "In running text, APA writes \"and\" between authors.",
                            vec!["and".into()],
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// Statistic, quotation and "studies show" checks, plus typed citations.
fn evidence(cx: &mut Ctx<'_>) {
    let typed = typed_citations(cx.t, cx.style);
    for &(a, b) in &typed {
        let s = cx.t.slice(a, b);
        cx.push(
            "typed_citation",
            a,
            b,
            format!("\"{s}\" is typed text, not a Folio citation."),
            vec![],
        );
    }
    let cited = |s: &crate::text::Sentence| s.cited || typed.iter().any(|&(a, b)| a >= s.start && b <= s.end);
    let sentences = cx.t.sentences.clone();
    for (si, s) in sentences.iter().enumerate() {
        let this_cited = cited(s);
        let next_cited = sentences.get(si + 1).is_some_and(cited);
        // A statistic: a percentage, a decimal result, p/n values, "x in y".
        if !this_cited {
            if let Some((a, b)) = statistic_in(cx.t, s) {
                let w = cx.t.slice(a, b);
                cx.push(
                    "statistic_uncited",
                    a,
                    b,
                    format!("\"{w}\" is a figure with no citation in this sentence."),
                    vec![],
                );
            }
            for p in VAGUE_AUTHORITY {
                for (a, b) in cx.t.find_phrase(p) {
                    if a >= s.start && b <= s.end {
                        let w = cx.t.slice(a, b);
                        cx.push(
                            "vague_authority",
                            a,
                            b,
                            format!("\"{w}\" with no citation in this sentence."),
                            vec![],
                        );
                    }
                }
            }
        }
        // A quotation of four or more words with no citation here or in the next sentence.
        if !this_cited && !next_cited {
            for q in &cx.t.quotes {
                if q.start >= s.start && q.start < s.end {
                    let (ia, ib) = q.inner();
                    let words =
                        cx.t.toks
                            .iter()
                            .filter(|k| k.kind == Tk::Word && k.start >= ia && k.end <= ib)
                            .count();
                    if words >= 4 {
                        cx.push(
                            "quote_uncited",
                            q.start,
                            q.end,
                            format!("A quotation of {words} words with no citation."),
                            vec![],
                        );
                    }
                }
            }
        }
    }
}

fn statistic_in(t: &Text, s: &crate::text::Sentence) -> Option<(usize, usize)> {
    for i in s.t0..s.t1 {
        let k = t.toks[i];
        if k.kind == Tk::Number {
            let n = t.slice(k.start, k.end);
            if n.ends_with('%') {
                return Some((k.start, k.end));
            }
            let next = t
                .next_solid(i)
                .filter(|&j| j < s.t1)
                .map(|j| t.tok_lower(j))
                .unwrap_or_default();
            if matches!(
                next.as_str(),
                "percent" | "per" | "times" | "million" | "billion" | "thousand" | "percentage"
            ) {
                let j = t.next_solid(i).unwrap_or(i);
                return Some((k.start, t.toks[j].end));
            }
            let prev = t.prev_solid(i).filter(|&j| j >= s.t0);
            if let Some(p) = prev {
                if matches!(
                    t.toks[p].kind,
                    Tk::Punct('=' | '<' | '>' | '\u{2264}' | '\u{2265}')
                ) {
                    return Some((t.toks[p].start, k.end));
                }
            }
            // "1 in 5"
            if next == "in" {
                if let Some(m) = t.next_solid(i).and_then(|j| t.next_solid(j)) {
                    if t.toks[m].kind == Tk::Number {
                        return Some((k.start, t.toks[m].end));
                    }
                }
            }
            // A decimal result ("rose by 3.4") — not years, not section numbers at the start.
            if n.contains('.') && !n.ends_with('.') && i != s.t0 {
                return Some((k.start, k.end));
            }
        } else if k.kind == Tk::Word {
            let w = t.tok_lower(i);
            if matches!(w.as_str(), "doubled" | "tripled" | "halved" | "quadrupled") {
                return Some((k.start, k.end));
            }
            if matches!(w.as_str(), "one" | "two" | "three" | "four" | "five") {
                if let (Some(a), Some(b)) = (t.next_solid(i), t.next_solid(i).and_then(|j| t.next_solid(j))) {
                    if t.tok_lower(a) == "in"
                        && matches!(
                            t.tok_lower(b).as_str(),
                            "two"
                                | "three"
                                | "four"
                                | "five"
                                | "six"
                                | "seven"
                                | "eight"
                                | "nine"
                                | "ten"
                                | "hundred"
                                | "thousand"
                        )
                    {
                        return Some((k.start, t.toks[b].end));
                    }
                }
            }
        }
    }
    None
}

/// Hand-typed citations: "(Smith, 2020)", "(Smith & Lee, 2020, p. 4)", "(Smith et al. 2020)",
/// "(Smith 45)" for MLA, "[3]" for IEEE.
pub fn typed_citations(t: &Text, style: DocumentStyle) -> Vec<(usize, usize)> {
    let c = &t.chars;
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let open = c[i];
        if open == '(' || (open == '[' && style == DocumentStyle::Ieee) {
            let close = if open == '(' { ')' } else { ']' };
            if let Some(len) = c[i + 1..c.len().min(i + 160)]
                .iter()
                .position(|&x| x == close || x == '(' || x == CITE || x == NOTE)
            {
                let j = i + 1 + len;
                if c[j] == close {
                    let inner: String = c[i + 1..j].iter().collect();
                    if looks_like_citation(&inner, style, open) {
                        out.push((i, j + 1));
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

fn looks_like_citation(inner: &str, style: DocumentStyle, open: char) -> bool {
    let s = inner.trim();
    if open == '[' {
        return !s.is_empty()
            && s.split([',', '\u{2013}', '-']).all(|p| {
                let p = p.trim();
                !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit())
            });
    }
    let first = s.chars().next();
    if !first.is_some_and(char::is_uppercase) {
        return false;
    }
    let has_year = s.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| {
        let d: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
        d.len() == 4 && (d.starts_with("19") || d.starts_with("20")) && w.len() <= 5
    }) || s.contains("n.d.");
    let words: Vec<&str> = s.split_whitespace().collect();
    if has_year {
        // A name then a year, optionally pages: (Smith, 2020), (Smith et al., 2019, p. 4).
        return words.len() <= 12
            && words.first().is_some_and(|w| {
                w.chars().next().is_some_and(char::is_uppercase)
                    && w.trim_end_matches(',')
                        .chars()
                        .all(|c| c.is_alphabetic() || c == '-' || c == '\'')
            });
    }
    if style == DocumentStyle::Mla9 {
        // (Smith 45) or (Smith and Lee 45–47)
        if let Some(last) = words.last() {
            let pages = last
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == '\u{2013}');
            return words.len() >= 2
                && words.len() <= 6
                && pages
                && last.chars().any(|c| c.is_ascii_digit())
                && words[0].chars().all(char::is_alphabetic);
        }
    }
    false
}

/// Comma splices, run-ons and fragments.
fn sentence_shape(cx: &mut Ctx<'_>) {
    const SUBJECTS: &[&str] = &[
        "it", "this", "that", "they", "he", "she", "we", "i", "there", "these", "those",
    ];
    const VERBS: &[&str] = &[
        "is",
        "was",
        "are",
        "were",
        "has",
        "have",
        "had",
        "will",
        "can",
        "shows",
        "showed",
        "suggests",
        "suggested",
        "means",
        "meant",
        "makes",
        "made",
        "remains",
        "seems",
        "became",
        "found",
        "argue",
        "argued",
        "argues",
        "did",
        "does",
        "do",
        "led",
        "leads",
    ];
    const OPENERS: &[&str] = &[
        "although", "though", "because", "since", "while", "whereas", "if", "when", "unless", "as", "after",
        "before", "once", "even", "despite", "given", "whether", "whenever", "where", "until",
    ];
    let sentences = cx.t.sentences.clone();
    for s in &sentences {
        let words = cx.t.words_of(s);
        if words.is_empty() {
            continue;
        }
        let first = cx.w(words[0]);
        let subordinate_start = OPENERS.contains(&first.as_str());
        // Run-on: very long with little punctuation.
        let n_words = s.words;
        let inner_punct = (s.t0..s.t1)
            .filter(|&i| {
                matches!(
                    cx.t.toks[i].kind,
                    Tk::Punct(',' | ';' | ':' | '(' | '\u{2014}' | '\u{2013}')
                )
            })
            .count();
        let ands = words
            .iter()
            .filter(|&&i| matches!(cx.w(i).as_str(), "and" | "but" | "so"))
            .count();
        if (n_words >= 35 && inner_punct == 0) || (n_words >= 50 && ands >= 4) {
            cx.push_maybe(
                "run_on",
                s.start,
                s.end,
                format!("{n_words} words with {} joining punctuation marks.", inner_punct),
                vec![],
            );
        }
        // Fragment: a dependent clause standing alone.
        let ends_q = cx.t.chars.get(s.end.saturating_sub(1)) == Some(&'?');
        let two: String = words
            .iter()
            .take(2)
            .map(|&i| cx.w(i))
            .collect::<Vec<_>>()
            .join(" ");
        let dependent = SUBORDINATORS.iter().any(|x| first == *x || two == *x);
        let has_comma = (s.t0..s.t1).any(|i| matches!(cx.t.toks[i].kind, Tk::Punct(',' | ';' | ':')));
        if dependent && !has_comma && !ends_q && n_words <= 15 {
            cx.push(
                "fragment",
                s.start,
                s.end,
                "This reads as part of a sentence.",
                vec![],
            );
        }
    }
}

fn vague_this(cx: &mut Ctx<'_>) {
    let sentences = cx.t.sentences.clone();
    for (si, s) in sentences.iter().enumerate() {
        let words = cx.t.words_of(s);
        if words.len() < 2 {
            continue;
        }
        let (a, b) = (words[0], words[1]);
        let first = cx.w(a);
        let second = cx.w(b);
        let demonstrative = matches!(first.as_str(), "this" | "that" | "these" | "those");
        // "It" opening a paragraph has nothing earlier in it to refer to ("It is clear that…" excepted).
        let paragraph_it = si == 0
            && first == "it"
            && !matches!(
                second.as_str(),
                "is" | "was"
                    | "seems"
                    | "appears"
                    | "has"
                    | "would"
                    | "may"
                    | "might"
                    | "could"
                    | "can"
                    | "should"
                    | "will"
            );
        if (demonstrative
            && REFERENCE_VERBS.contains(&second.as_str())
            && cx.t.toks[b].start > cx.t.toks[a].end)
            || paragraph_it
        {
            let k = cx.t.toks[a];
            let surface = cx.t.tok_str(a);
            let msg = if paragraph_it {
                "\"It\" opens the paragraph without saying what it refers to.".to_string()
            } else {
                format!("\"{surface}\" on its own: {surface} what?")
            };
            cx.push("vague_this", k.start, k.end, msg, vec![]);
        }
    }
}

/// Passive constructions in a sentence (for the paragraph's passive share).
pub fn is_passive(t: &Text, s: &crate::text::Sentence) -> bool {
    let words = t.words_of(s);
    for (n, &i) in words.iter().enumerate() {
        if !BE_FORMS.contains(&t.tok_lower(i).as_str()) {
            continue;
        }
        let mut m = n + 1;
        // one adverb may sit between ("was carefully measured")
        if words.get(m).is_some_and(|&j| {
            let a = t.tok_lower(j);
            a.ends_with("ly")
                || matches!(
                    a.as_str(),
                    "then"
                        | "also"
                        | "not"
                        | "often"
                        | "later"
                        | "first"
                        | "still"
                        | "already"
                        | "never"
                        | "always"
                        | "further"
                )
        }) {
            m += 1;
        }
        if let Some(&j) = words.get(m) {
            let w = t.tok_lower(j);
            let participle =
                (w.ends_with("ed") && w.len() > 4) || IRREGULAR_PARTICIPLES.contains(&w.as_str());
            if participle {
                return true;
            }
        }
    }
    false
}
