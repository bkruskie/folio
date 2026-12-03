//! # reference — Folio's dictionary, thesaurus and encyclopedia (offline)
//!
//! * **Built in:** a dictionary and thesaurus from Princeton WordNet 3.1 ([`wordnet`], licence
//!   in `data/LICENSE-WordNet.txt`): definitions, examples, parts of speech, register labels,
//!   synonyms and antonyms grouped by meaning, broader and narrower words; with word forms and
//!   US/UK spellings from Folio's SCOWL word list (`prose`). [`define`] and [`thesaurus`].
//! * **Data packs** the student installs (never bundled): Folio dictionary packs ([`pack`]), such
//!   as a Wiktionary extract converted by `data/build_wiktionary_pack.py` (CC BY-SA, kept apart
//!   from Folio's MIT code), each with a manifest, a content hash and its licence and
//!   attribution; and Kiwix ZIM encyclopedias ([`zim`], Folio's own reader: xz and zstd
//!   clusters, title search, articles as text, the file's MD5 checksum).
//! * **Online services** ([`online`]) are never fetched by Folio: it builds the address and the
//!   student's own browser opens it (refused under strict isolation); Folio Capture keeps the
//!   page as a source.
//! * **Citing** ([`entries`]): any entry becomes a source of kind dictionary or encyclopedia
//!   entry with the details the data gives, and a text copy of what Folio showed.
//!
//! No network code, no model: the same word always gives the same answer.

pub mod entries;
pub mod forms;
pub mod lookup;
pub mod online;
pub mod pack;
pub mod wordnet;
pub mod zim;
pub mod zimindex;

pub use lookup::{define, thesaurus};

use csm::{ReferenceKind, ReferenceWork};

/// The built-in dictionary and thesaurus, as shown and cited.
pub fn wordnet_work() -> ReferenceWork {
    ReferenceWork {
        id: "wordnet-3.1".into(),
        kind: ReferenceKind::Dictionary,
        name: "WordNet".into(),
        edition: Some("3.1".into()),
        publisher: Some("Princeton University".into()),
        issued: Some("2011".into()),
        licence: "WordNet 3.1 licence (permissive; notice kept)".into(),
        licence_url: Some("https://wordnet.princeton.edu/license-and-commercial-use".into()),
        attribution:
            "WordNet 3.1 © 2006 Princeton University. Word forms and US/UK spellings from SCOWL (Kevin Atkinson)."
                .into(),
        url: Some("https://wordnet.princeton.edu/".into()),
    }
}

/// The WordNet licence text, shown on the Packs screen.
pub const WORDNET_LICENCE: &str = include_str!("../data/LICENSE-WordNet.txt");
