//! What a verb takes after it, from Princeton WordNet 3.1's verb frames (`data/verbframes.tsv`,
//! built offline by `data/build_verbframes.py`; WordNet licence): for each verb (and prepositional
//! verb such as "account for"), the share of its senses, weighted by how often each sense occurs,
//! that take a direct object, no object, or a that-clause. The clause parser uses it to tell a
//! relative clause without "that" (which has a gap: "the data we collected") from a new sentence
//! ("we collected the data the results were clear"), ADR-0050 §15.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::lexicon;

const DATA: &str = include_str!("../../data/verbframes.tsv");

/// Shares (0–100) of a verb's senses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frames {
    /// Senses with a direct object ("collect the data").
    pub object: u8,
    /// Senses with no object ("prices rose", "it depends on…").
    pub alone: u8,
    /// Senses with a that-clause ("argue that…").
    pub clause: u8,
}

impl Frames {
    /// Mostly used without an object: a clause ends after it ("prices rose").
    pub fn intransitive(self) -> bool {
        self.alone >= 70 && self.object <= 30
    }
    /// Mostly used with an object: without one after it, the object is a gap ("the data we
    /// collected").
    pub fn transitive(self) -> bool {
        self.object >= 70 && self.alone <= 30
    }
}

fn table() -> &'static HashMap<&'static str, Frames> {
    static T: OnceLock<HashMap<&'static str, Frames>> = OnceLock::new();
    T.get_or_init(|| {
        DATA.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let mut p = l.split('\t');
                let w = p.next()?;
                let mut n = || p.next().and_then(|x| x.parse::<u8>().ok());
                Some((
                    w,
                    Frames {
                        object: n()?,
                        alone: n()?,
                        clause: n()?,
                    },
                ))
            })
            .collect()
    })
}

/// The frames of a verb form ("collected", "rose", "depends"), or of a prepositional verb when
/// `prep` is given ("accounted" + "for").
pub(super) fn of(form: &str, prep: Option<&str>) -> Option<Frames> {
    let base = lexicon::get().verb_base(form)?;
    match prep {
        Some(p) => table().get(format!("{base} {p}").as_str()).copied(),
        None => table().get(base.as_str()).copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbs_have_frames() {
        assert!(of("collected", None).is_some_and(Frames::transitive));
        assert!(of("rose", None).is_some_and(Frames::intransitive));
        assert!(of("depends", None).is_some_and(Frames::intransitive));
        assert!(of("argued", None).is_some_and(|f| f.clause >= 50));
        assert!(of("accounted", Some("for")).is_some());
        assert!(of("zzzz", None).is_none());
    }
}
