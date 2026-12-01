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

/// Read the text in a PNG. Returns the text with page-break characters removed and lines trimmed.
pub fn read_png(tesseract: &Path, png: &[u8]) -> Result<String, String> {
    let limits = Limits {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_time: Duration::from_secs(90),
        wall_time: Duration::from_secs(120),
        max_output_bytes: 4 * 1024 * 1024,
    };
    let args = [
        "stdin".to_string(),
        "stdout".to_string(),
        "--psm".into(),
        "3".into(),
    ];
    let out = run_limited(&tesseract.to_path_buf(), &args, png, &limits).map_err(|e| match e {
        RunError::TimedOut(_) => "Text recognition took too long and was stopped.".to_string(),
        RunError::OutputTooLarge(_) => "Text recognition produced too much text and was stopped.".to_string(),
        RunError::Failed { .. } => "Text recognition stopped unexpectedly.".to_string(),
        RunError::Spawn(_) | RunError::Limits(_) => UNAVAILABLE.to_string(),
    })?;
    let text = String::from_utf8_lossy(&out).replace('\u{c}', "");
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
    Ok(kept.join("\n"))
}
