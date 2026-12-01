//! Glass Screen: pictures as sources and figures as evidence.
//!
//! A figure keeps three layers apart, always:
//! * **Visible** — what Folio itself read from the pixels (OCR text, size): observed.
//! * **Model reads** — what a vision model says the figure means: a suggestion, with the model
//!   and the session that produced it. Never shown or used as fact.
//! * **Your description** — what the student says the figure shows: declared.
//!
//! A figure can back a statistic only when the number is visible in the text Folio read from it
//! and the student has confirmed it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

/// Where a source's text came from. OCR is less certain than a text layer and is labelled so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TextOrigin {
    /// The file's own text (text files, a PDF's text layer).
    #[default]
    TextLayer,
    /// Recognised from pixels by OCR.
    Ocr,
    /// No text: a picture without OCR, or OCR unavailable.
    None,
}

impl TextOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextLayer => "text_layer",
            Self::Ocr => "ocr",
            Self::None => "none",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "text_layer" => Self::TextLayer,
            "ocr" => Self::Ocr,
            "none" => Self::None,
            _ => return None,
        })
    }
}

/// What a picture is, read from its pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImageFacts {
    pub format: String,
    pub width: u32,
    pub height: u32,
}

/// A region of a picture or of a PDF page, as fractions (0–1) with the origin at the top left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FigureArea {
    /// The PDF page, or none for a picture.
    pub page: Option<u32>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FigureArea {
    /// Inside the unit square and not empty.
    pub fn valid(&self) -> bool {
        let ok = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        ok(self.x)
            && ok(self.y)
            && ok(self.w)
            && ok(self.h)
            && self.w > 0.0
            && self.h > 0.0
            && self.x + self.w <= 1.0 + 1e-4
            && self.y + self.h <= 1.0 + 1e-4
            && self.page.is_none_or(|p| p > 0)
    }
}

/// What Folio knows about a source's pictures (`asset.visual`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetVisual {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub text_origin: TextOrigin,
    /// For a picture source.
    pub image: Option<ImageFacts>,
    /// Pictures found on PDF pages (observed by PDFium).
    pub figures: Vec<FigureArea>,
    /// The PDF's page count, when known.
    pub pages: Option<u32>,
    /// PDF pages whose words were read by OCR because the page had no text layer (a scanned page
    /// in a mixed PDF, or every page of a scanned one). OCR is less certain than a text layer.
    #[serde(default)]
    pub ocr_pages: Vec<u32>,
}

/// A vision model's reading of a figure: a suggestion, never a fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelReading {
    pub text: String,
    pub model: String,
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    #[ts(type = "number")]
    pub at: TimestampMs,
}

/// A figure saved as evidence, with its three layers kept apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FigureView {
    #[ts(type = "string")]
    pub evidence_id: crate::Id<crate::kinds::Evidence>,
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub area: FigureArea,
    /// Visible: text Folio read from the region by OCR (observed), if it ran.
    pub visible_text: Option<String>,
    /// Visible: why there is no OCR text, when there is none ("OCR unavailable", …).
    pub visible_note: Option<String>,
    /// Model reads: the latest vision reading (suggested).
    pub model_reading: Option<ModelReading>,
    /// Your description (declared).
    pub your_description: Option<String>,
    /// A number the student confirmed, which is visible in `visible_text`.
    pub confirmed_number: Option<String>,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `figure.capture` (student): save a region of a picture or PDF page as figure evidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CaptureFigure {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub area: FigureArea,
    #[serde(default)]
    pub description: Option<String>,
}

/// `figure.visible` (Folio itself, after OCR of the region): what is visibly written there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VisibleText {
    pub text: Option<String>,
    /// Why there is no text, when there is none.
    #[serde(default)]
    pub note: Option<String>,
}

/// `figure.describe` (student): your own description (declared).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DescribeFigure {
    pub description: String,
}

/// `figure.read` (assistant only, inside a session): a vision model's reading (suggested).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ReadFigure {
    pub text: String,
    pub model: String,
}

/// `figure.confirm_number` (student): a number visible in the figure, to back a statistic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ConfirmNumber {
    pub number: String,
}
