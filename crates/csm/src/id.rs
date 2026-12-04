//! Typed, opaque record identifiers: a short type prefix plus a UUIDv7.
//!
//! `fnd_0193f6a2…` is a Evidence; passing it where a Project ID is expected fails at parse
//! time (`IdError::WrongPrefix`) and at compile time (`Id<Evidence>` vs `Id<Project>`).
//! UUIDv7 sorts by creation time. IDs are never reused and never derived from names or paths.

use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// A record class with a stable, unique three-letter prefix.
pub trait RecordKind: 'static {
    const PREFIX: &'static str;
    const NAME: &'static str;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("identifier has no '_' separator")]
    Malformed,
    #[error("expected a {expected} identifier (prefix '{expected_prefix}'), got prefix '{got}'")]
    WrongPrefix {
        expected: &'static str,
        expected_prefix: &'static str,
        got: String,
    },
    #[error("identifier body is not a valid UUID")]
    BadUuid,
    #[error("identifier is not a version 7 UUID")]
    NotV7,
}

/// Identifier of a record of kind `K`.
pub struct Id<K: RecordKind> {
    uuid: Uuid,
    _kind: PhantomData<fn() -> K>,
}

impl<K: RecordKind> Id<K> {
    /// A new, time-ordered identifier.
    pub fn new() -> Self {
        Self {
            uuid: Uuid::now_v7(),
            _kind: PhantomData,
        }
    }

    pub fn uuid(&self) -> Uuid {
        self.uuid
    }

    /// Parse and check the prefix matches `K`.
    pub fn parse(s: &str) -> Result<Self, IdError> {
        let (prefix, body) = s.split_once('_').ok_or(IdError::Malformed)?;
        if prefix != K::PREFIX {
            return Err(IdError::WrongPrefix {
                expected: K::NAME,
                expected_prefix: K::PREFIX,
                got: prefix.to_string(),
            });
        }
        let uuid = Uuid::try_parse(body).map_err(|_| IdError::BadUuid)?;
        if uuid.get_version_num() != 7 {
            return Err(IdError::NotV7);
        }
        Ok(Self {
            uuid,
            _kind: PhantomData,
        })
    }
}

impl<K: RecordKind> Default for Id<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: RecordKind> Clone for Id<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: RecordKind> Copy for Id<K> {}
impl<K: RecordKind> PartialEq for Id<K> {
    fn eq(&self, o: &Self) -> bool {
        self.uuid == o.uuid
    }
}
impl<K: RecordKind> Eq for Id<K> {}
impl<K: RecordKind> std::hash::Hash for Id<K> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.uuid.hash(h)
    }
}
impl<K: RecordKind> PartialOrd for Id<K> {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl<K: RecordKind> Ord for Id<K> {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.uuid.cmp(&o.uuid)
    }
}

impl<K: RecordKind> fmt::Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", K::PREFIX, self.uuid.simple())
    }
}
impl<K: RecordKind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl<K: RecordKind> FromStr for Id<K> {
    type Err = IdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}
impl<K: RecordKind> Serialize for Id<K> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de, K: RecordKind> Deserialize<'de> for Id<K> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

// IDs cross the boundary as plain strings; boundary types annotate them with `#[ts(type = "string")]`.

macro_rules! kinds {
    ($($ty:ident = $prefix:literal),* $(,)?) => {
        /// Record kinds for the first release (Stage 1 W4 record set) plus boundary identifiers.
        pub mod kinds {
            $(
                #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
                pub enum $ty {}
                impl super::RecordKind for $ty {
                    const PREFIX: &'static str = $prefix;
                    const NAME: &'static str = stringify!($ty);
                }
            )*
            /// Every prefix in use; a unit test asserts they are unique.
            pub const ALL_PREFIXES: &[&str] = &[$($prefix),*];
        }
    };
}

kinds! {
    Project = "prj", Document = "doc", DocumentRevision = "drv",
    SourceAsset = "ast", AssetVersion = "asv", DerivedArtifact = "dra", ImportJob = "imp", Capture = "cap",
    Source = "src", Evidence = "evd", Claim = "clm", Citation = "cit", Note = "nte", Concept = "cpt",
    Question = "qst", Relationship = "rel",
    AiSession = "ais", AiSuggestion = "sug", Reference = "ref", Message = "msg",
    Task = "tsk", TaskAttempt = "tka", Event = "evt", Image = "img",
    ModelProfile = "mdl", HardwareProfile = "hwp", AuditEvent = "aud", Command = "cmd",
    Session = "wss", Reflection = "rfl", Milestone = "mst",
    Segment = "seg", Comment = "cmt",
    Highlight = "hlt",
    CodeRun = "crn",
    Person = "psn", Handoff = "hof", Merge = "mrg", KeyChange = "kch",
    FeedbackSubmission = "fbs", FeedbackItem = "fbi", FeedbackTemplate = "fbt", FeedbackImport = "fbm",
}

#[cfg(test)]
mod tests {
    use super::kinds::*;
    use super::*;

    /// Cross-language check: this ID was produced by the UI's `newId("cmd")` (ui/src/data/ids.ts).
    #[test]
    fn accepts_ids_generated_by_the_ui() {
        let id: Id<Command> = Id::parse("cmd_01a1cdcbf7cb7a478afc86e0dc7f7ca1").expect("UI-generated id");
        assert_eq!(id.to_string(), "cmd_01a1cdcbf7cb7a478afc86e0dc7f7ca1");
        // and a v4 UUID (what crypto.randomUUID gives) is refused
        assert!(Id::<Command>::parse("cmd_9b2f8e4a1c3d4e5f8a6b7c8d9e0f1a2b").is_err());
    }

    #[test]
    fn round_trips_through_string_and_json() {
        let id: Id<Evidence> = Id::new();
        let s = id.to_string();
        assert!(s.starts_with("evd_"));
        assert_eq!(Id::<Evidence>::parse(&s), Ok(id));
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, format!("\"{s}\""));
        let back: Id<Evidence> = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, id);
    }

    #[test]
    fn rejects_wrong_prefix() {
        let finding: Id<Evidence> = Id::new();
        let err = Id::<Project>::parse(&finding.to_string()).expect_err("must fail");
        assert!(matches!(
            err,
            IdError::WrongPrefix {
                expected: "Project",
                ..
            }
        ));
        assert!(serde_json::from_str::<Id<Project>>(&format!("\"{finding}\"")).is_err());
    }

    #[test]
    fn rejects_malformed_and_non_v7() {
        assert_eq!(Id::<Project>::parse("nonsense"), Err(IdError::Malformed));
        assert_eq!(Id::<Project>::parse("prj_not-a-uuid"), Err(IdError::BadUuid));
        let v4 = "prj_4b1e7a7c3d2f4e6b9a8c0d1e2f3a4b5c"; // version nibble 4
        assert_eq!(Id::<Project>::parse(v4), Err(IdError::NotV7));
    }

    #[test]
    fn ids_sort_by_creation_time() {
        let a: Id<Task> = Id::new();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b: Id<Task> = Id::new();
        assert!(a < b);
    }

    #[test]
    fn prefixes_are_unique_and_three_lowercase_letters() {
        let mut seen = std::collections::HashSet::new();
        for p in ALL_PREFIXES {
            assert!(seen.insert(*p), "duplicate prefix {p}");
            assert!(
                p.len() == 3 && p.chars().all(|c| c.is_ascii_lowercase()),
                "bad prefix {p}"
            );
        }
    }
}
