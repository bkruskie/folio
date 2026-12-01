//! Text extraction through a limited child process: Folio runs its own executable in
//! `--extract` mode (so only one program ships), under Windows Job Object limits (see `runtime`).
//! The child receives the bytes on stdin; its answer is parsed and every locator verified before
//! anything is stored.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use std::path::PathBuf;

use domain::assets::{Extracted, Extractor};
use runtime::{run_limited, Limits, RunError};
use sha2::{Digest, Sha256};

/// The argument that switches the executable into extractor mode.
pub const EXTRACT_ARG: &str = "--extract";

/// The pinned PDFium build (ADR-0019; see tools/fetch_pdfium.py).
#[cfg(windows)]
const PDFIUM: (&str, &str) = (
    "pdfium.dll",
    "fb898a1f5ace57805834f390407500bdb6ef93eff326a252ad334a8aae809d8e",
);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PDFIUM: (&str, &str) = (
    "libpdfium.dylib",
    "33c98063af28c0b7cbf8227f4422bf5c15942df2455cf7f0a5dce3dc601d52b0",
);
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const PDFIUM: (&str, &str) = (
    "libpdfium.dylib",
    "bbd84063a8d475c4b433056cce13451c65c2ef41e643cccbf22ba9dcc220a90d",
);
#[cfg(not(any(windows, target_os = "macos")))]
const PDFIUM: (&str, &str) = (
    "libpdfium.so",
    "224f8ece41f7e35891f11c10073b7b7062d7a18e9ef870586162a85c46130f7d",
);

/// Find the bundled PDFium and check it is exactly the pinned build. Returns its path, or why PDF
/// extraction is unavailable. Looks in `FOLIO_PDFIUM`, the installed resources, next to the
/// program, and (development builds only) the source tree.
pub fn locate_pdfium(resource_dir: Option<&Path>) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("FOLIO_PDFIUM") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(r) = resource_dir {
        candidates.push(r.join("pdfium").join(PDFIUM.0));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join("pdfium").join(PDFIUM.0));
    }
    #[cfg(debug_assertions)]
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/pdfium")
            .join(PDFIUM.0),
    );
    let found = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or("PDF support files are missing from this installation.")?;
    let bytes = std::fs::read(&found).map_err(|_| "PDF support files could not be read.".to_string())?;
    if hex::encode(Sha256::digest(&bytes)) != PDFIUM.1 {
        return Err("PDF support files failed verification and were not used.".into());
    }
    Ok(found)
}

pub fn process_extractor(pdfium: Result<PathBuf, String>) -> Extractor {
    Arc::new(move |path: &Path, media_type: &str| {
        let pdf_lib = if media_type == "application/pdf" {
            Some(pdfium.clone()?)
        } else {
            None
        };
        let exe = std::env::current_exe().map_err(|_| "Folio could not find its own program.".to_string())?;
        let bytes = std::fs::read(path).map_err(|_| "The stored copy could not be read.".to_string())?;
        let limits = Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: Duration::from_secs(120),
            wall_time: Duration::from_secs(180),
            // The answer holds the text twice (whole and segmented) plus JSON escaping.
            max_output_bytes: (bytes.len() * 6).max(8 * 1024 * 1024),
        };
        let out = run_limited(
            &exe,
            &[EXTRACT_ARG.to_string()],
            &extractor::request_bytes_with(media_type, &bytes, pdf_lib.as_deref()),
            &limits,
        )
        .map_err(|e| match e {
            RunError::TimedOut(_) => "Extraction took too long and was stopped.".to_string(),
            RunError::OutputTooLarge(_) => {
                "Extraction produced more text than allowed and was stopped.".to_string()
            }
            RunError::Failed { .. } => {
                "The extractor stopped unexpectedly (it may have reached its memory limit).".to_string()
            }
            RunError::Spawn(_) | RunError::Limits(_) => "The extractor could not be started.".to_string(),
        })?;
        match extractor::parse_response(&out)? {
            extractor::Response::Extracted { text, segments, .. } => {
                extractor::verify(&text, &segments)?;
                Ok(Extracted {
                    text,
                    segments: segments.into_iter().map(|s| (s.text, s.locator)).collect(),
                })
            }
            extractor::Response::Refused { reason, .. } => Err(reason),
        }
    })
}
