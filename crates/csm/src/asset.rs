//! Source assets and their extracted text (M3). The `assets` module is the only writer.
//!
//! Two independent states per asset, so a failed extraction never looks like a lost file:
//! * **retention**: are the original bytes still held, unchanged? (`kept` / `missing`)
//! * **extraction**: has the text been extracted? (`pending` → `running` → `extracted` | `failed`;
//!   `unsupported` when no extractor exists for the format yet)
//!
//! The import itself is a task (`asset.import`): an asset record exists only once its bytes are
//! safely stored, so a crash mid-copy cannot leave a partial asset.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Retention {
    /// The original bytes are stored and match their hash.
    Kept,
    /// The stored bytes are gone or no longer match (detected on read).
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExtractionState {
    Pending,
    Running,
    Extracted,
    Failed,
    /// No extractor for this format (kept for formats added before their extractor exists).
    Unsupported,
}

impl ExtractionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Extracted => "extracted",
            Self::Failed => "failed",
            Self::Unsupported => "unsupported",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "extracted" => Self::Extracted,
            "failed" => Self::Failed,
            "unsupported" => Self::Unsupported,
            _ => return None,
        })
    }
    /// Allowed extraction changes; everything else is refused.
    pub fn can_become(self, to: Self) -> bool {
        use ExtractionState::*;
        matches!(
            (self, to),
            (Pending, Running)
                | (Running, Extracted)
                | (Running, Failed)
                | (Running, Pending) // interrupted: back in line
                | (Failed, Pending) // retry
                | (Extracted, Pending) // re-extract (e.g. a newer extractor)
                | (Unsupported, Pending) // the format became supported
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetSummary {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::SourceAsset>,
    /// The original file name.
    pub name: String,
    pub media_type: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
    pub retention: Retention,
    pub extraction: ExtractionState,
    /// User-facing reason when extraction failed or is unsupported.
    pub extraction_error: Option<String>,
    /// Number of extracted text segments (0 until extracted).
    pub segments: u32,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// Where a piece of extracted text sits in its source. Character offsets count Unicode scalar
/// values in the extracted text (end exclusive); lines are 1-based. Slicing the asset's text by
/// `char_start..char_end` gives back exactly the segment's text. For PDFs, `page` is the 1-based
/// page the text is on (a segment never spans pages); `None` for formats without pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextLocator {
    pub line_start: u32,
    pub line_end: u32,
    pub char_start: u32,
    pub char_end: u32,
    #[serde(default)]
    pub page: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextSegment {
    pub seq: u32,
    pub text: String,
    pub locator: TextLocator,
}

/// An asset with its extracted text, for the viewer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetText {
    pub asset: AssetSummary,
    /// The whole extracted text (what locators index into).
    pub text: String,
    pub segments: Vec<TextSegment>,
}
