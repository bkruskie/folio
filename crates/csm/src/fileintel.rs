//! File Intelligence (ADR-0026): what a file is, said with its grounds. Identification reads
//! bytes; it never runs, opens or unpacks a file. Every fact carries one of four grades so a
//! guess can never be read as a finding.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How a fact about a file is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EvidenceGrade {
    /// Read directly from the file's own bytes at a stated place.
    Confirmed,
    /// Computed from the bytes by a stated method (a size, a hash, a count).
    Derived,
    /// Suggested by something that can be wrong (the file's name, a weak pattern).
    Inferred,
    /// Not known. Said, never filled in.
    Unknown,
}

/// What Folio can do with a format. A level is claimed only when a test proves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CapabilityLevel {
    Identify,
    Read,
    Interpret,
    Analyze,
    Transform,
    Create,
    Modify,
}

impl CapabilityLevel {
    pub const ALL: [CapabilityLevel; 7] = [
        Self::Identify,
        Self::Read,
        Self::Interpret,
        Self::Analyze,
        Self::Transform,
        Self::Create,
        Self::Modify,
    ];
}

/// One thing known about a file, with how it is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileFact {
    pub label: String,
    pub value: String,
    pub grade: EvidenceGrade,
    /// Where it comes from, in words: "bytes 0–3", "computed over the whole file", "the name".
    pub basis: String,
}

/// One capability level for this file's format: reached today or not, and what that means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LevelClaim {
    pub level: CapabilityLevel,
    pub reached: bool,
    pub note: String,
}

/// `file.identify`: the capability report for one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileIdentity {
    pub name: String,
    #[ts(type = "number")]
    pub size: u64,
    /// SHA-256 of the whole file; None when only the first bytes were available.
    pub sha256: Option<String>,
    /// A stable id for the format ("pdf", "elf"); None when the bytes were not recognized.
    pub format_id: Option<String>,
    pub format_name: String,
    /// document, text, image, audio, video, archive, executable, data, model or unknown.
    pub family: String,
    /// How the format itself is known.
    pub grade: EvidenceGrade,
    pub facts: Vec<FileFact>,
    pub levels: Vec<LevelClaim>,
    /// Things worth a second look: the name and the bytes disagree, the file is empty, and so on.
    pub warnings: Vec<String>,
    /// How many bytes from the start were examined to identify it.
    #[ts(type = "number")]
    pub examined: u64,
}
