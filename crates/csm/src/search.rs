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
