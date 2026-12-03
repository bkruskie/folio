//! Where each word read by OCR sits on its picture or page (ADR-0055): Tesseract's word boxes,
//! kept with the source's text so an OCR quotation's exact line can be cut out of the picture
//! for the student to check it (use case R7), and so a region drawn in Glass Screen can be
//! matched to the words of the text it covers.
//!
//! A word is its characters in the source's whole extracted text (`start..end`, the same
//! counting as every locator) and its box as fractions of the picture or page (origin top
//! left). Boxes are what Tesseract reported, never estimated; sources read before Folio kept
//! them have none, and that is said. A Folio Capture snapshot's lines get their boxes from the
//! browser's own layout, recorded with the capture (ADR-0029), so a captured quote also points
//! to its page and region.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use storage::Migration;

use csm::{kinds, Id};

/// Project migration: OCR word boxes per picture or page.
pub const OCR_WORDS_V1: Migration = Migration {
    version: 30,
    name: "ocr_word_boxes",
    sql: "
        CREATE TABLE ocr_words (
            asset_id  TEXT NOT NULL REFERENCES assets (id),
            page      INTEGER NOT NULL,
            words     TEXT NOT NULL,
            PRIMARY KEY (asset_id, page)
        );
    ",
};

/// One word read by OCR: its characters in the source's text and its box on the picture or
/// page, as fractions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OcrWord {
    pub start: u32,
    pub end: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The words of one picture (`page` None) or one PDF page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PageWords {
    pub page: Option<u32>,
    pub words: Vec<OcrWord>,
}

impl PageWords {
    /// The same words, `by` characters further on in the text (a page joined after others).
    pub fn shifted(mut self, by: u32) -> Self {
        for w in &mut self.words {
            w.start += by;
            w.end += by;
        }
        self
    }
}

/// Replace the stored words of a source with `pages`.
pub fn store(conn: &Connection, id: Id<kinds::SourceAsset>, pages: &[PageWords]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM ocr_words WHERE asset_id = ?1", [id.to_string()])?;
    for p in pages.iter().filter(|p| !p.words.is_empty()) {
        // Compact: [start, end, x, y, w, h] per word, fractions to 1/10,000.
        let rows: Vec<[f64; 6]> = p
            .words
            .iter()
            .map(|w| {
                let r = |v: f32| (f64::from(v) * 10_000.0).round() / 10_000.0;
                [
                    f64::from(w.start),
                    f64::from(w.end),
                    r(w.x),
                    r(w.y),
                    r(w.w),
                    r(w.h),
                ]
            })
            .collect();
        conn.execute(
            "INSERT INTO ocr_words (asset_id, page, words) VALUES (?1, ?2, ?3)",
            params![
                id.to_string(),
                p.page.unwrap_or(0),
                serde_json::to_string(&rows).unwrap_or_default()
            ],
        )?;
    }
    Ok(())
}

/// The words OCR read on a picture (`page` None) or a PDF page; empty when none were kept.
pub fn words(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    page: Option<u32>,
) -> rusqlite::Result<Vec<OcrWord>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT words FROM ocr_words WHERE asset_id = ?1 AND page = ?2",
            params![id.to_string(), page.unwrap_or(0)],
            |r| r.get(0),
        )
        .optional()?;
    let rows: Vec<[f64; 6]> = raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(rows
        .into_iter()
        .map(|r| OcrWord {
            start: r[0] as u32,
            end: r[1] as u32,
            x: r[2] as f32,
            y: r[3] as f32,
            w: r[4] as f32,
            h: r[5] as f32,
        })
        .collect())
}

/// The box around the words that overlap characters `start..end`, with a margin, or None when
/// no kept word does.
pub fn bbox_of_range(words: &[OcrWord], start: u32, end: u32) -> Option<[f32; 4]> {
    let hit: Vec<&OcrWord> = words.iter().filter(|w| w.start < end && w.end > start).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for w in &hit {
        x0 = x0.min(w.x);
        y0 = y0.min(w.y);
        x1 = x1.max(w.x + w.w);
        y1 = y1.max(w.y + w.h);
    }
    if hit.is_empty() || x1 <= x0 || y1 <= y0 {
        return None;
    }
    // A margin of half a line height around the words (so ascenders and the lines around
    // them show), kept inside the picture.
    let line = hit.iter().map(|w| w.h).fold(0.0f32, f32::max);
    let (mx, my) = (line * 0.8, line * 0.6);
    let x0 = (x0 - mx).max(0.0);
    let y0 = (y0 - my).max(0.0);
    let x1 = (x1 + mx).min(1.0);
    let y1 = (y1 + my).min(1.0);
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// The words whose box centre lies inside `region` (`[x, y, w, h]`, fractions), in reading
/// order (as OCR gave them), and the characters they span in the text.
pub fn in_region(words: &[OcrWord], region: [f32; 4]) -> (Vec<OcrWord>, Option<(u32, u32)>) {
    let [rx, ry, rw, rh] = region;
    let inside: Vec<OcrWord> = words
        .iter()
        .filter(|w| {
            let (cx, cy) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
            cx >= rx && cx <= rx + rw && cy >= ry && cy <= ry + rh
        })
        .copied()
        .collect();
    let span = inside
        .iter()
        .map(|w| w.start)
        .min()
        .zip(inside.iter().map(|w| w.end).max());
    (inside, span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: u32, end: u32, x: f32, y: f32) -> OcrWord {
        OcrWord {
            start,
            end,
            x,
            y,
            w: 0.1,
            h: 0.02,
        }
    }

    #[test]
    fn a_range_gives_the_box_of_its_words_with_a_margin_inside_the_picture() {
        let words = [w(0, 5, 0.1, 0.1), w(6, 11, 0.25, 0.1), w(12, 17, 0.1, 0.2)];
        let b = bbox_of_range(&words, 6, 11).expect("box");
        assert!(b[0] < 0.25 && b[0] > 0.2 && b[1] < 0.1 && (b[0] + b[2]) > 0.35);
        assert!(b[1] + b[3] < 0.2, "the next line is not included: {b:?}");
        // Two lines: both inside.
        let b = bbox_of_range(&words, 0, 17).expect("box");
        assert!(b[1] + b[3] > 0.22);
        assert!(bbox_of_range(&words, 40, 50).is_none());
        let edge = [w(0, 3, 0.0, 0.0)];
        let b = bbox_of_range(&edge, 0, 3).expect("box");
        assert!(b[0] >= 0.0 && b[1] >= 0.0);
    }

    #[test]
    fn a_region_holds_the_words_whose_centre_is_inside_it() {
        let words = [w(0, 5, 0.1, 0.1), w(6, 11, 0.25, 0.1), w(12, 17, 0.1, 0.5)];
        let (inside, span) = in_region(&words, [0.0, 0.0, 0.5, 0.3]);
        assert_eq!(inside.len(), 2);
        assert_eq!(span, Some((0, 11)));
        assert_eq!(in_region(&words, [0.9, 0.9, 0.1, 0.1]).1, None);
    }
}
