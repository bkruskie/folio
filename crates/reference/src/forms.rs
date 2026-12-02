//! Word forms: what form a word is in ("ran" is the past tense of "run"), writing a synonym in
//! that same form ("sprint" → "sprinted"), and American/British spellings. Every form Folio
//! writes is one Folio's word list (SCOWL, via `prose`) or WordNet's exception lists know; when
//! no known form exists, nothing is guessed and the caller says so.

use csm::{Inflection, SpellingVariants, WordClass};
use prose::context::{self, tag, Class};

use crate::wordnet::{self, split_phrase};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Base,
    Plural,
    VerbS,
    Past,
    Participle,
    Ing,
    Comparative,
    Superlative,
}

impl Form {
    /// The form in words, for "past tense of “run”"; `None` for the dictionary form.
    pub fn word(self) -> Option<&'static str> {
        Some(match self {
            Form::Base => return None,
            Form::Plural => "plural",
            Form::VerbS => "-s form",
            Form::Past => "past tense",
            Form::Participle => "past participle",
            Form::Ing => "-ing form",
            Form::Comparative => "comparative",
            Form::Superlative => "superlative",
        })
    }
}

/// The form `word` (lower case) is in, as a form of `lemma` in `class`; `hint` is the tagger's
/// reading of the word in its sentence.
pub fn form_of(word: &str, lemma: &str, class: WordClass, hint: Option<Class>) -> Form {
    let (_, w, _) = split_phrase(word, class);
    let (_, l, _) = split_phrase(lemma, class);
    match class {
        WordClass::Noun => {
            if w == l && hint != Some(Class::Plural) {
                Form::Base
            } else {
                Form::Plural
            }
        }
        WordClass::Verb => {
            if let Some((past, part)) = context::irregular(&l) {
                let is = |list: &str| list.split('|').any(|x| x == w);
                match (is(past), is(part)) {
                    (true, true) if w != l => {
                        return if hint == Some(Class::Past) {
                            Form::Past
                        } else {
                            Form::Participle
                        }
                    }
                    (true, false) => return Form::Past,
                    (false, true) if w != l => return Form::Participle,
                    _ => {}
                }
            }
            if w == l {
                match hint {
                    Some(Class::Past) => Form::Past,
                    Some(Class::Participle) => Form::Participle,
                    _ => Form::Base,
                }
            } else if w.ends_with("ing") {
                Form::Ing
            } else if w.ends_with('s') && !w.ends_with("ed") {
                Form::VerbS
            } else if hint == Some(Class::Participle) {
                Form::Participle
            } else {
                Form::Past
            }
        }
        WordClass::Adjective => {
            if w == l {
                Form::Base
            } else if w.ends_with("st") {
                Form::Superlative
            } else {
                Form::Comparative
            }
        }
        WordClass::Adverb => Form::Base,
    }
}

fn known(w: &str, bits: u16) -> bool {
    context::word(w).is_some_and(|f| f.has(bits))
}

fn consonant(c: char) -> bool {
    c.is_ascii_alphabetic() && !"aeiou".contains(c)
}

/// "stop" → "stopp" (for "stopped", "stopping"): a short word ending consonant-vowel-consonant.
fn doubled(w: &str) -> Option<String> {
    let c: Vec<char> = w.chars().collect();
    let n = c.len();
    if n >= 3
        && consonant(c[n - 1])
        && !"wxy".contains(c[n - 1])
        && !consonant(c[n - 2])
        && consonant(c[n - 3])
    {
        Some(format!("{w}{}", c[n - 1]))
    } else {
        None
    }
}

/// One word (no spaces) in a form, or `None` when no known form exists.
fn inflect_word(w: &str, class: WordClass, form: Form) -> Option<String> {
    let wn = wordnet::get();
    let ends = |s: &str| w.ends_with(s);
    let stem = |n: usize| &w[..w.len() - n];
    let cy = w.len() >= 2 && w.ends_with('y') && w.chars().rev().nth(1).is_some_and(consonant);
    let (cands, bits): (Vec<String>, u16) = match form {
        Form::Base => return Some(w.to_string()),
        Form::Plural => {
            let mut v: Vec<String> = wn.inflected(class, w).iter().map(|x| x.to_string()).collect();
            if ends("s") || ends("x") || ends("z") || ends("ch") || ends("sh") || ends("o") {
                v.push(format!("{w}es"));
            }
            if cy {
                v.push(format!("{}ies", stem(1)));
            }
            v.push(format!("{w}s"));
            (v, tag::PLURAL)
        }
        Form::VerbS => {
            match w {
                "be" => return Some("is".into()),
                "have" => return Some("has".into()),
                _ => {}
            }
            let mut v = Vec::new();
            if ends("s") || ends("x") || ends("z") || ends("ch") || ends("sh") || ends("o") {
                v.push(format!("{w}es"));
            }
            if cy {
                v.push(format!("{}ies", stem(1)));
            }
            v.push(format!("{w}s"));
            (v, tag::VERB_S)
        }
        Form::Past | Form::Participle => {
            if let Some((past, part)) = context::irregular(w) {
                let pick = if form == Form::Past { past } else { part };
                return pick.split('|').next().map(str::to_string);
            }
            let mut v: Vec<String> = wn
                .inflected(class, w)
                .iter()
                .filter(|x| !x.ends_with("ing") && !x.ends_with('s'))
                .map(|x| x.to_string())
                .collect();
            if ends("e") {
                v.push(format!("{w}d"));
            }
            if cy {
                v.push(format!("{}ied", stem(1)));
            }
            if let Some(d) = doubled(w) {
                v.push(format!("{d}ed"));
            }
            v.push(format!("{w}ed"));
            (v, if form == Form::Past { tag::PAST } else { tag::PART })
        }
        Form::Ing => {
            let mut v = Vec::new();
            if ends("ie") {
                v.push(format!("{}ying", stem(2)));
            }
            if ends("e") && !ends("ee") && !ends("ye") && !ends("oe") {
                v.push(format!("{}ing", stem(1)));
            }
            if let Some(d) = doubled(w) {
                v.push(format!("{d}ing"));
            }
            v.push(format!("{w}ing"));
            (v, tag::ING)
        }
        Form::Comparative | Form::Superlative => {
            let (suf, bits) = if form == Form::Comparative {
                ("er", tag::COMPAR)
            } else {
                ("est", tag::SUPER)
            };
            let mut v: Vec<String> = wn.inflected(class, w).iter().map(|x| x.to_string()).collect();
            if ends("e") {
                v.push(format!("{w}{}", &suf[1..]));
            }
            if cy {
                v.push(format!("{}i{suf}", stem(1)));
            }
            if let Some(d) = doubled(w) {
                v.push(format!("{d}{suf}"));
            }
            v.push(format!("{w}{suf}"));
            if let Some(found) = v.iter().find(|c| known(c, bits)) {
                return Some(found.clone());
            }
            // Longer adjectives take "more"/"most" ("more important").
            return (w.chars().count() >= 6 && known(w, tag::ADJ))
                .then(|| format!("{} {w}", if form == Form::Comparative { "more" } else { "most" }));
        }
    };
    cands.into_iter().find(|c| known(c, bits))
}

/// `lemma` (a word or phrase) written in `form`, or `None` when Folio knows no such form.
pub fn inflect(lemma: &str, class: WordClass, form: Form) -> Option<String> {
    if form == Form::Base {
        return Some(lemma.to_string());
    }
    let (head, w, tail) = split_phrase(lemma, class);
    inflect_word(&w, class, form).map(|f| format!("{head}{f}{tail}"))
}

/// Write `replacement` with the capitalisation of `original` ("Big" → "Large", "NASA"-style all
/// capitals kept as all capitals).
pub fn match_case(original: &str, replacement: &str) -> String {
    let letters: Vec<char> = original.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return replacement.to_uppercase();
    }
    if original.chars().next().is_some_and(char::is_uppercase) {
        let mut c = replacement.chars();
        return match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        };
    }
    replacement.to_string()
}

/// The forms of a lemma to show in the dictionary (only forms Folio knows).
pub fn inflections(lemma: &str, class: WordClass) -> Vec<Inflection> {
    let forms: &[(Form, &str)] = match class {
        WordClass::Noun => &[(Form::Plural, "plural")],
        WordClass::Verb => &[
            (Form::VerbS, "he/she/it"),
            (Form::Past, "past"),
            (Form::Participle, "past participle"),
            (Form::Ing, "-ing"),
        ],
        WordClass::Adjective => &[
            (Form::Comparative, "comparative"),
            (Form::Superlative, "superlative"),
        ],
        WordClass::Adverb => &[],
    };
    forms
        .iter()
        .filter_map(|(f, label)| {
            let form = inflect(lemma, class, *f)?;
            (form != lemma).then(|| Inflection {
                label: (*label).into(),
                form,
            })
        })
        .collect()
}

/// Pairs of American and British spellings, as substitutions within a word.
const SPELLING_PAIRS: &[(&str, &str)] = &[
    ("or", "our"),
    ("ize", "ise"),
    ("iza", "isa"),
    ("izi", "isi"),
    ("yze", "yse"),
    ("yzi", "ysi"),
    ("ered", "red"),
    ("ering", "ring"),
    ("er", "re"),
    ("og", "ogue"),
    ("l", "ll"),
    ("e", "ae"),
    ("e", "oe"),
    ("ense", "ence"),
    ("gray", "grey"),
    ("program", "programme"),
    ("check", "cheque"),
    ("tire", "tyre"),
    ("curb", "kerb"),
    ("aluminum", "aluminium"),
    ("mold", "mould"),
    ("plow", "plough"),
    ("skeptic", "sceptic"),
    ("jewelry", "jewellery"),
    ("pajama", "pyjama"),
    ("judgment", "judgement"),
    ("aging", "ageing"),
    ("artifact", "artefact"),
    ("fulfill", "fulfil"),
    ("enroll", "enrol"),
    ("mustache", "moustache"),
    ("maneuver", "manoeuvre"),
];

fn swaps(w: &str, from: &str, to: &str) -> Vec<String> {
    w.match_indices(from)
        .map(|(i, _)| format!("{}{to}{}", &w[..i], &w[i + from.len()..]))
        .collect()
}

/// The American and British spellings of `word`, when Folio's word list marks it as one
/// variety's and knows the other's.
pub fn variants(word: &str) -> Option<SpellingVariants> {
    let lw = word.trim().to_lowercase();
    let f = context::word(&lw)?;
    let (us_word, want) = if f.has(tag::US) {
        (true, tag::UK)
    } else if f.has(tag::UK) {
        (false, tag::US)
    } else {
        return None;
    };
    for (us, uk) in SPELLING_PAIRS {
        let cands = if us_word {
            swaps(&lw, us, uk)
        } else {
            swaps(&lw, uk, us)
        };
        if let Some(other) = cands.into_iter().find(|c| known(c, want)) {
            return Some(if us_word {
                SpellingVariants { us: lw, uk: other }
            } else {
                SpellingVariants { us: other, uk: lw }
            });
        }
    }
    None
}

/// Folio's word list marks this form as American-only (`Some(true)`) or British-only.
pub fn variety(word: &str) -> Option<bool> {
    let f = context::word(word)?;
    if f.has(tag::US) {
        Some(true)
    } else if f.has(tag::UK) {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_are_written_only_when_known() {
        assert_eq!(
            inflect("sprint", WordClass::Verb, Form::Past).as_deref(),
            Some("sprinted")
        );
        assert_eq!(
            inflect("run", WordClass::Verb, Form::Past).as_deref(),
            Some("ran")
        );
        assert_eq!(
            inflect("stop", WordClass::Verb, Form::Ing).as_deref(),
            Some("stopping")
        );
        assert_eq!(
            inflect("study", WordClass::Verb, Form::VerbS).as_deref(),
            Some("studies")
        );
        assert_eq!(
            inflect("mouse", WordClass::Noun, Form::Plural).as_deref(),
            Some("mice")
        );
        assert_eq!(
            inflect("box", WordClass::Noun, Form::Plural).as_deref(),
            Some("boxes")
        );
        assert_eq!(
            inflect("big", WordClass::Adjective, Form::Comparative).as_deref(),
            Some("bigger")
        );
        assert_eq!(
            inflect("important", WordClass::Adjective, Form::Comparative).as_deref(),
            Some("more important")
        );
        assert_eq!(
            inflect("look into", WordClass::Verb, Form::Past).as_deref(),
            Some("looked into")
        );
        assert_eq!(inflect("qzxv", WordClass::Verb, Form::Past), None);
    }

    #[test]
    fn the_form_of_a_word_is_read() {
        assert_eq!(form_of("ran", "run", WordClass::Verb, None), Form::Past);
        assert_eq!(form_of("running", "run", WordClass::Verb, None), Form::Ing);
        assert_eq!(form_of("dogs", "dog", WordClass::Noun, None), Form::Plural);
        assert_eq!(
            form_of("written", "write", WordClass::Verb, None),
            Form::Participle
        );
        assert_eq!(
            form_of("put", "put", WordClass::Verb, Some(Class::Past)),
            Form::Past
        );
    }

    #[test]
    fn capitals_follow_the_original() {
        assert_eq!(match_case("Big", "large"), "Large");
        assert_eq!(match_case("BIG", "large"), "LARGE");
        assert_eq!(match_case("big", "large"), "large");
    }

    #[test]
    fn american_and_british_spellings() {
        let v = variants("colour").expect("pair");
        assert_eq!((v.us.as_str(), v.uk.as_str()), ("color", "colour"));
        let v = variants("analyze").expect("pair");
        assert_eq!(v.uk, "analyse");
        let v = variants("centre").expect("pair");
        assert_eq!(v.us, "center");
        let v = variants("traveled").expect("pair");
        assert_eq!(v.uk, "travelled");
        assert!(variants("table").is_none());
    }
}
