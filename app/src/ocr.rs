//! Local OCR through an installed Tesseract (Apache-2.0), run as its own limited child process.
//!
//! The extractor child cannot start processes (its Job Object forbids children), so OCR runs from
//! the parent: the child draws the picture or page as a normalised PNG under its limits, and the
//! parent hands that PNG to `tesseract stdin stdout` under limits of its own. Nothing leaves the
//! computer. When Tesseract is not installed, Folio says "OCR unavailable" and never guesses.

use std::path::{Path, PathBuf};
use std::time::Duration;

use runtime::{run_limited, Limits, RunError};

/// Shown when no Tesseract can be found.
pub const UNAVAILABLE: &str =
    "OCR unavailable: Tesseract is not installed on this computer, so no text was read from pictures.";

/// Find a Tesseract program: `FOLIO_TESSERACT`, then the PATH.
pub fn locate() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("FOLIO_TESSERACT") {
        let p = PathBuf::from(p);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(UNAVAILABLE.into())
        };
    }
    let name = if cfg!(windows) {
        "tesseract.exe"
    } else {
        "tesseract"
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(windows) {
        dirs.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR"));
    }
    dirs.into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .ok_or_else(|| UNAVAILABLE.into())
}

/// What OCR read on one picture or page: the text, and each word's characters in that text
/// with its box (fractions of the picture), as Tesseract reported them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OcrRead {
    pub text: String,
    pub words: Vec<domain::ocrwords::OcrWord>,
}

/// Read the text in a PNG. Returns the text with page-break characters removed and lines trimmed.
pub fn read_png(tesseract: &Path, png: &[u8]) -> Result<String, String> {
    read_png_words(tesseract, png).map(|r| r.text)
}

/// Read the text in a PNG with Tesseract's word boxes (its TSV output): words on a line joined
/// by a space, lines by a line break, paragraphs by a blank line. A Tesseract that does not
/// answer in TSV gives the text alone (no boxes).
pub fn read_png_words(tesseract: &Path, png: &[u8]) -> Result<OcrRead, String> {
    let limits = Limits {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_time: Duration::from_secs(90),
        wall_time: Duration::from_secs(120),
        max_output_bytes: 16 * 1024 * 1024,
    };
    let args = [
        "stdin".to_string(),
        "stdout".to_string(),
        "--psm".into(),
        "3".into(),
        "tsv".into(),
    ];
    let out = run_limited(&tesseract.to_path_buf(), &args, png, &limits).map_err(|e| match e {
        RunError::TimedOut(_) => "Text recognition took too long and was stopped.".to_string(),
        RunError::OutputTooLarge(_) => "Text recognition produced too much text and was stopped.".to_string(),
        RunError::Failed { .. } => "Text recognition stopped unexpectedly.".to_string(),
        RunError::Spawn(_) | RunError::Limits(_) => UNAVAILABLE.to_string(),
    })?;
    let raw = String::from_utf8_lossy(&out);
    Ok(parse_tsv(&raw).unwrap_or_else(|| OcrRead {
        text: plain_text(&raw),
        words: Vec::new(),
    }))
}

/// Tesseract's TSV: `level page block par line word left top width height conf text`. Level 1
/// is the page (its size); level 5 rows are words. None when the output is not TSV.
pub fn parse_tsv(raw: &str) -> Option<OcrRead> {
    let mut lines = raw.lines();
    let head = lines.next()?;
    if !head.starts_with("level\tpage_num") {
        return None;
    }
    let (mut pw, mut ph) = (0f32, 0f32);
    let mut text = String::new();
    let mut chars = 0u32;
    let mut words = Vec::new();
    let mut last: Option<(u32, u32, u32)> = None;
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 12 {
            continue;
        }
        let n = |i: usize| f[i].trim().parse::<f32>().unwrap_or(0.0);
        match f[0] {
            "1" => {
                pw = n(8);
                ph = n(9);
            }
            "5" => {
                let word = f[11..].join("\t");
                let word = word.trim();
                if word.is_empty() || pw <= 0.0 || ph <= 0.0 {
                    continue;
                }
                let key = (n(2) as u32, n(3) as u32, n(4) as u32);
                if let Some(prev) = last {
                    let sep = if prev == key {
                        " "
                    } else if (prev.0, prev.1) == (key.0, key.1) {
                        "\n"
                    } else {
                        "\n\n"
                    };
                    text.push_str(sep);
                    chars += sep.chars().count() as u32;
                }
                last = Some(key);
                let start = chars;
                text.push_str(word);
                chars += word.chars().count() as u32;
                let clamp = |v: f32| v.clamp(0.0, 1.0);
                words.push(domain::ocrwords::OcrWord {
                    start,
                    end: chars,
                    x: clamp(n(6) / pw),
                    y: clamp(n(7) / ph),
                    w: clamp(n(8) / pw),
                    h: clamp(n(9) / ph),
                });
            }
            _ => {}
        }
    }
    Some(OcrRead { text, words })
}

fn plain_text(raw: &str) -> String {
    let text = raw.replace('\u{c}', "");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    // Collapse runs of blank lines to one, and trim the ends.
    let mut kept: Vec<&str> = Vec::new();
    for l in lines {
        if l.trim().is_empty() && kept.last().is_none_or(|p| p.trim().is_empty()) {
            continue;
        }
        kept.push(l);
    }
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tesseract_tsv_gives_the_text_and_each_words_place() {
        let tsv =
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
1\t1\t0\t0\t0\t0\t0\t0\t1000\t500\t-1\t\n\
2\t1\t1\t0\t0\t0\t100\t50\t800\t100\t-1\t\n\
5\t1\t1\t1\t1\t1\t100\t50\t200\t40\t96.1\tThe\n\
5\t1\t1\t1\t1\t2\t320\t50\t300\t40\t95.0\tsingér\n\
5\t1\t1\t1\t2\t1\t100\t100\t200\t40\t91.0\tsang.\n\
5\t1\t2\t1\t1\t1\t100\t300\t250\t40\t90.0\tNext\n\
5\t1\t2\t1\t1\t2\t400\t300\t10\t40\t-1\t \n";
        let r = parse_tsv(tsv).expect("tsv");
        assert_eq!(r.text, "The singér\nsang.\n\nNext");
        assert_eq!(r.words.len(), 4);
        let w = r.words[1];
        assert_eq!((w.start, w.end), (4, 10));
        let shown: String = r
            .text
            .chars()
            .skip(w.start as usize)
            .take((w.end - w.start) as usize)
            .collect();
        assert_eq!(shown, "singér");
        assert!((w.x - 0.32).abs() < 1e-6 && (w.y - 0.1).abs() < 1e-6);
        assert!((w.w - 0.3).abs() < 1e-6 && (w.h - 0.08).abs() < 1e-6);
        assert_eq!(r.words[3].start, 18);
        // Not TSV: the text alone.
        assert!(parse_tsv("Plain words\n").is_none());
        assert_eq!(plain_text("A\n\n\n\nB\n\u{c}"), "A\n\nB");
    }
}
