//! Search contracts (T3.6). The search index is a projection: rebuilt from canonical records,
//! never written to them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::TextLocator;

/// Marks the start and end of a matched term inside [`SearchHit::snippet`]. Private-use
/// characters, so they cannot occur in real text; the UI turns them into highlights after
/// escaping everything else.
pub const MATCH_START: char = '\u{E000}';
pub const MATCH_END: char = '\u{E001}';

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchHit {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub asset_name: String,
    pub seq: u32,
    /// A short excerpt with matches wrapped in MATCH_START / MATCH_END.
    pub snippet: String,
    pub locator: TextLocator,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchResults {
    pub query: String,
    pub hits: Vec<SearchHit>,
    /// More matches exist than were returned.
    pub truncated: bool,
}

// ---- Searching everything in a project (ADR-0062) -------------------------------------------

/// What a project-wide search hit is. Grouped in this order in the results: the student's own
/// material first, then sources, then what the assistant wrote and what code printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FindKind {
    /// The paper's current text, by block.
    Paper,
    /// Notes written on a source.
    Note,
    /// Highlighted passages.
    Highlight,
    /// Evidence and quotations taken from sources.
    Evidence,
    Claim,
    /// Comments on the paper and their replies.
    Comment,
    Concept,
    /// Questions and uncertainties.
    Question,
    /// Positions, reflections, corrected misconceptions and self-checks.
    Learning,
    /// The text of a source, by passage (with its page).
    SourceText,
    /// A source's own details (title, authors, journal…).
    Source,
    /// Web pages captured from the browser.
    Capture,
    /// Conversations with the local assistant (always labelled as AI).
    Ai,
    /// Code runs and proof checks: the code and what it printed.
    Code,
    /// Text the paper had in earlier versions (only when asked for).
    PaperVersion,
}

impl FindKind {
    pub const ALL: [FindKind; 15] = [
        FindKind::Paper,
        FindKind::Note,
        FindKind::Highlight,
        FindKind::Evidence,
        FindKind::Claim,
        FindKind::Comment,
        FindKind::Concept,
        FindKind::Question,
        FindKind::Learning,
        FindKind::SourceText,
        FindKind::Source,
        FindKind::Capture,
        FindKind::Ai,
        FindKind::Code,
        FindKind::PaperVersion,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FindKind::Paper => "paper",
            FindKind::Note => "note",
            FindKind::Highlight => "highlight",
            FindKind::Evidence => "evidence",
            FindKind::Claim => "claim",
            FindKind::Comment => "comment",
            FindKind::Concept => "concept",
            FindKind::Question => "question",
            FindKind::Learning => "learning",
            FindKind::SourceText => "source_text",
            FindKind::Source => "source",
            FindKind::Capture => "capture",
            FindKind::Ai => "ai",
            FindKind::Code => "code",
            FindKind::PaperVersion => "paper_version",
        }
    }

    pub fn parse(s: &str) -> Option<FindKind> {
        FindKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// The group's heading.
    pub fn label(self) -> &'static str {
        match self {
            FindKind::Paper => "Your paper",
            FindKind::Note => "Your notes",
            FindKind::Highlight => "Your highlights",
            FindKind::Evidence => "Evidence and quotations",
            FindKind::Claim => "Claims",
            FindKind::Comment => "Comments",
            FindKind::Concept => "Concepts",
            FindKind::Question => "Questions and uncertainties",
            FindKind::Learning => "Learning entries",
            FindKind::SourceText => "Source text",
            FindKind::Source => "Source details",
            FindKind::Capture => "Captured web pages",
            FindKind::Ai => "AI conversations (written by or for the assistant)",
            FindKind::Code => "Code runs",
            FindKind::PaperVersion => "Earlier versions of your paper",
        }
    }
}

/// Where a hit opens. Only the fields that apply are set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindPlace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub asset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub char_start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub char_end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub segment_id: Option<String>,
    /// The paper's version (earlier-version hits).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub revision: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session_id: Option<String>,
    /// The record the hit is (note, evidence, claim, comment, concept, run…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub record_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindHit {
    pub kind: FindKind,
    /// What the hit belongs to: the paper's name, the source's name, the concept's term…
    pub title: String,
    /// A short excerpt with matches wrapped in MATCH_START / MATCH_END.
    pub snippet: String,
    pub place: FindPlace,
    /// When it was written or last changed (ms), when known.
    #[ts(type = "number | null")]
    pub at: Option<i64>,
    /// Who wrote it: a person's id, `student`, `assistant` or `system`; null when the text is
    /// shared (the paper) or not attributed.
    pub person: Option<String>,
    /// Written by the assistant (shown with the AI label).
    pub ai: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindGroup {
    pub kind: FindKind,
    pub label: String,
    /// Every match of this kind (the hits shown are the best of them).
    #[ts(type = "number")]
    pub total: u64,
    pub hits: Vec<FindHit>,
}

/// A project-wide search. Words match anywhere (the last one may be the start of a word);
/// `"quoted words"` match as a phrase; `word*` matches words starting with `word`. Accents and
/// case are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindQuery {
    pub text: String,
    /// Only these kinds (empty: all but earlier versions).
    #[serde(default)]
    pub kinds: Vec<FindKind>,
    /// Only material from or about this source (`src_…` or `ast_…`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<String>,
    /// Only what this person wrote (`psn_…`, `student`, `assistant`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub person: Option<String>,
    /// From this time (ms), inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub from: Option<i64>,
    /// Before this time (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub to: Option<i64>,
    /// Include text from earlier versions of the paper.
    #[serde(default)]
    pub versions: bool,
    /// Hits shown per group (default 8, at most 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub per_group: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindResults {
    pub query: String,
    pub groups: Vec<FindGroup>,
    /// Every match, all groups together.
    #[ts(type = "number")]
    pub total: u64,
    /// How long the search took (ms), measured here.
    #[ts(type = "number")]
    pub elapsed_ms: u64,
}

/// One project in a search across projects (read-only; nothing is copied between projects).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibraryProjectHits {
    pub project_id: String,
    pub project_name: String,
    /// The project's name matched.
    pub name_matched: bool,
    #[ts(type = "number")]
    pub total: u64,
    /// The best matches in the project's papers, source details and source text.
    pub hits: Vec<FindHit>,
    /// Why this project could not be searched (e.g. opened by an older Folio), when it could not.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibrarySearch {
    pub query: String,
    pub projects: Vec<LibraryProjectHits>,
    /// Projects not included because they were not opted in.
    #[ts(type = "number")]
    pub not_shared: u64,
    #[ts(type = "number")]
    pub elapsed_ms: u64,
}

/// Include a project in searches from the library, or leave it out (`project.search.share`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ShareInSearch {
    pub shared: bool,
}
