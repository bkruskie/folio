//! The built-in dictionary and thesaurus: Princeton WordNet 3.1, derived by
//! `data/build_wordnet.py` into `data/wordnet.tsv.xz` (xz, read once on first use).
//!
//! Lookups follow WordNet's own "morphy" rules: the word as typed, WordNet's exception lists
//! ("mice" → "mouse"), then the regular endings of each part of speech, keeping only forms that
//! are WordNet lemmas.

use std::collections::HashMap;
use std::sync::OnceLock;

use csm::{LabelKind, RegisterLabel, WordClass};

const DATA: &[u8] = include_bytes!("../data/wordnet.tsv.xz");

/// How two meanings (or two words) are linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rel {
    Antonym,
    Hypernym,
    InstanceHypernym,
    Hyponym,
    InstanceHyponym,
    Similar,
    AlsoSee,
    Derived,
    Pertainym,
    Attribute,
    VerbGroup,
    Entailment,
    Cause,
    Participle,
}

impl Rel {
    fn parse(s: &str) -> Option<Rel> {
        Some(match s {
            "!" => Rel::Antonym,
            "@" => Rel::Hypernym,
            "@i" => Rel::InstanceHypernym,
            "&" => Rel::Similar,
            "^" => Rel::AlsoSee,
            "+" => Rel::Derived,
            "\\" => Rel::Pertainym,
            "=" => Rel::Attribute,
            "$" => Rel::VerbGroup,
            "*" => Rel::Entailment,
            ">" => Rel::Cause,
            "<" => Rel::Participle,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Ptr {
    pub rel: Rel,
    pub target: u32,
    /// Word number in this synset (1-based), 0 = the whole synset.
    pub src: u8,
    /// Word number in the target synset, 0 = the whole synset.
    pub tgt: u8,
}

#[derive(Debug, Clone)]
pub struct Label {
    pub kind: LabelKind,
    /// Word number (1-based), 0 = every word of the synset.
    pub word: u8,
    pub text: Box<str>,
}

/// One meaning (WordNet "synset").
#[derive(Debug, Clone)]
pub struct Synset {
    pub class: WordClass,
    pub satellite: bool,
    pub lexfile: u8,
    pub lemmas: Vec<Box<str>>,
    pub definition: Box<str>,
    pub examples: Vec<Box<str>>,
    pub ptrs: Vec<Ptr>,
    pub labels: Vec<Label>,
}

impl Synset {
    /// Labels that apply to word number `w` (1-based) of this synset.
    pub fn labels_for(&self, w: usize) -> Vec<RegisterLabel> {
        self.labels
            .iter()
            .filter(|l| l.word == 0 || l.word as usize == w)
            .map(|l| RegisterLabel {
                kind: l.kind,
                text: l.text.replace('_', " "),
            })
            .collect()
    }
}

pub struct WordNet {
    lexnames: HashMap<u8, Box<str>>,
    pub synsets: Vec<Synset>,
    index: HashMap<(Box<str>, WordClass), Vec<u32>>,
    exceptions: HashMap<(WordClass, Box<str>), Vec<Box<str>>>,
    /// The exception lists read backwards: dictionary form → irregular forms.
    inflected: HashMap<(WordClass, Box<str>), Vec<Box<str>>>,
}

fn class_of(c: &str) -> Option<(WordClass, bool)> {
    Some(match c {
        "n" => (WordClass::Noun, false),
        "v" => (WordClass::Verb, false),
        "a" => (WordClass::Adjective, false),
        "s" => (WordClass::Adjective, true),
        "r" => (WordClass::Adverb, false),
        _ => return None,
    })
}

static WORDNET: OnceLock<WordNet> = OnceLock::new();

/// The built-in WordNet (read on first use; about half a second).
pub fn get() -> &'static WordNet {
    WORDNET.get_or_init(WordNet::load)
}

/// Read the data in the background so the first look-up is quick.
pub fn warm() {
    let _ = get();
}

impl WordNet {
    fn load() -> WordNet {
        let mut text = Vec::with_capacity(20 * 1024 * 1024);
        let mut input = std::io::BufReader::new(DATA);
        let mut wn = WordNet {
            lexnames: HashMap::new(),
            synsets: Vec::with_capacity(118_000),
            index: HashMap::with_capacity(160_000),
            exceptions: HashMap::with_capacity(6_000),
            inflected: HashMap::with_capacity(6_000),
        };
        // The data is compiled into Folio; it only fails to read if the build is broken (the
        // tests read it), and then the dictionary is empty rather than the app stopping.
        if lzma_rs::xz_decompress(&mut input, &mut text).is_err() {
            return wn;
        }
        let text = String::from_utf8_lossy(&text);
        let mut hypo: Vec<(u32, u32, Rel)> = Vec::new();
        for line in text.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            match p.first().copied() {
                Some("L") if p.len() >= 3 => {
                    if let Ok(n) = p[1].parse::<u8>() {
                        wn.lexnames.insert(n, p[2].into());
                    }
                }
                Some("S") if p.len() >= 8 => {
                    let Some((class, satellite)) = class_of(p[1]) else {
                        continue;
                    };
                    let me = wn.synsets.len() as u32;
                    let mut ptrs = Vec::new();
                    for x in p[6].split(' ').filter(|x| !x.is_empty()) {
                        let f: Vec<&str> = x.split(':').collect();
                        let (Some(rel), Some(target)) = (
                            f.first().and_then(|s| Rel::parse(s)),
                            f.get(1).and_then(|t| t.parse::<u32>().ok()),
                        ) else {
                            continue;
                        };
                        let src = f.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
                        let tgt = f.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
                        if rel == Rel::Hypernym || rel == Rel::InstanceHypernym {
                            hypo.push((target, me, rel));
                        }
                        ptrs.push(Ptr {
                            rel,
                            target,
                            src,
                            tgt,
                        });
                    }
                    let labels = p[7]
                        .split(' ')
                        .filter_map(|x| {
                            let mut f = x.splitn(3, ':');
                            let kind = match f.next()? {
                                "u" => LabelKind::Usage,
                                "r" => LabelKind::Region,
                                "c" => LabelKind::Topic,
                                _ => return None,
                            };
                            let word = f.next()?.parse().ok()?;
                            Some(Label {
                                kind,
                                word,
                                text: f.next()?.into(),
                            })
                        })
                        .collect();
                    wn.synsets.push(Synset {
                        class,
                        satellite,
                        lexfile: p[2].parse().unwrap_or(0),
                        lemmas: p[3].split('|').map(Into::into).collect(),
                        definition: p[4].into(),
                        examples: p[5]
                            .split('|')
                            .filter(|e| !e.is_empty())
                            .map(Into::into)
                            .collect(),
                        ptrs,
                        labels,
                    });
                }
                Some("I") if p.len() >= 4 => {
                    let Some((class, _)) = class_of(p[2]) else {
                        continue;
                    };
                    let ids = p[3].split(' ').filter_map(|x| x.parse().ok()).collect();
                    wn.index.insert((p[1].into(), class), ids);
                }
                Some("X") if p.len() >= 4 => {
                    let Some((class, _)) = class_of(p[1]) else {
                        continue;
                    };
                    for base in p[3].split('|') {
                        wn.inflected
                            .entry((class, base.into()))
                            .or_default()
                            .push(p[2].into());
                    }
                    wn.exceptions
                        .insert((class, p[2].into()), p[3].split('|').map(Into::into).collect());
                }
                _ => {}
            }
        }
        for (target, from, rel) in hypo {
            if let Some(s) = wn.synsets.get_mut(target as usize) {
                s.ptrs.push(Ptr {
                    rel: if rel == Rel::Hypernym {
                        Rel::Hyponym
                    } else {
                        Rel::InstanceHyponym
                    },
                    target: from,
                    src: 0,
                    tgt: 0,
                });
            }
        }
        wn
    }

    /// The subject group of a meaning ("noun.animal" → "animal").
    pub fn category(&self, s: &Synset) -> String {
        self.lexnames
            .get(&s.lexfile)
            .map(|n| n.split('.').nth(1).unwrap_or(n).to_string())
            .unwrap_or_default()
    }

    /// The meanings of a lemma in one part of speech, in WordNet's order.
    pub fn senses(&self, lemma: &str, class: WordClass) -> &[u32] {
        self.index
            .get(&(lemma.to_lowercase().into_boxed_str(), class))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn is_lemma(&self, lemma: &str, class: WordClass) -> bool {
        !self.senses(lemma, class).is_empty()
    }

    /// WordNet's exception list: inflected form → dictionary forms.
    pub fn exception(&self, class: WordClass, form: &str) -> &[Box<str>] {
        self.exceptions
            .get(&(class, form.into()))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Irregular forms of a dictionary form, from the exception lists ("mouse" → "mice").
    pub fn inflected(&self, class: WordClass, base: &str) -> &[Box<str>] {
        self.inflected
            .get(&(class, base.into()))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// The dictionary forms of `word` in `class` ("morphy"): the word itself if it is a lemma,
    /// the exception list, then the regular endings. In order, without repeats.
    pub fn base_forms(&self, word: &str, class: WordClass) -> Vec<String> {
        let w = word.trim().to_lowercase();
        let mut out: Vec<String> = Vec::new();
        let mut push = |c: String| {
            if !out.contains(&c) {
                out.push(c);
            }
        };
        if self.is_lemma(&w, class) {
            push(w.clone());
        }
        for b in self.exception(class, &w) {
            if self.is_lemma(b, class) {
                push(b.to_string());
            }
        }
        // A phrase: change its last word for nouns ("attorneys general" aside), first for verbs.
        let rules: &[(&str, &str)] = match class {
            WordClass::Noun => &[
                ("s", ""),
                ("ses", "s"),
                ("xes", "x"),
                ("zes", "z"),
                ("ches", "ch"),
                ("shes", "sh"),
                ("men", "man"),
                ("ies", "y"),
            ],
            WordClass::Verb => &[
                ("s", ""),
                ("ies", "y"),
                ("es", "e"),
                ("es", ""),
                ("ed", "e"),
                ("ed", ""),
                ("ing", "e"),
                ("ing", ""),
            ],
            WordClass::Adjective => &[("er", ""), ("est", ""), ("er", "e"), ("est", "e")],
            WordClass::Adverb => &[],
        };
        let (head, word_part, tail) = split_phrase(&w, class);
        for (suf, rep) in rules {
            if let Some(stem) = word_part.strip_suffix(suf) {
                if stem.is_empty() {
                    continue;
                }
                let mut cands = vec![format!("{stem}{rep}")];
                // "stopped" → "stop", "bigger" → "big"
                let c: Vec<char> = stem.chars().collect();
                if rep.is_empty() && c.len() >= 3 && c[c.len() - 1] == c[c.len() - 2] {
                    cands.push(c[..c.len() - 1].iter().collect());
                }
                for c in cands {
                    let full = format!("{head}{c}{tail}");
                    if self.is_lemma(&full, class) {
                        push(full);
                    }
                }
            }
        }
        out
    }
}

/// (words before, the word that inflects, words after) of a phrase.
pub(crate) fn split_phrase(w: &str, class: WordClass) -> (String, String, String) {
    let parts: Vec<&str> = w.split(' ').collect();
    if parts.len() < 2 {
        return (String::new(), w.to_string(), String::new());
    }
    if class == WordClass::Verb {
        (
            String::new(),
            parts[0].to_string(),
            format!(" {}", parts[1..].join(" ")),
        )
    } else {
        let n = parts.len() - 1;
        (
            format!("{} ", parts[..n].join(" ")),
            parts[n].to_string(),
            String::new(),
        )
    }
}
