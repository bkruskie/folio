//! Glass Screen OCR: pictures and scanned PDF pages are drawn in the limited extractor child and
//! read by Tesseract in a limited child of its own. OCR text is marked as OCR, with page locators
//! for scanned PDFs and none for pictures; without Tesseract Folio says so and invents nothing.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

#[cfg(unix)]
use csm::TextOrigin;
#[cfg(unix)]
use folio_app::extract::extractor_with;
use folio_app::extract::{locate_pdfium, Child};

fn child() -> Result<Child, String> {
    Ok(Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![folio_app::extract::EXTRACT_ARG.to_string()],
    })
}

fn pdfium() -> Result<PathBuf, String> {
    locate_pdfium(None)
}

#[cfg(unix)]
fn no_ocr() -> Result<PathBuf, String> {
    Err(folio_app::ocr::UNAVAILABLE.into())
}

/// A stand-in Tesseract that reads the picture from stdin and answers with fixed words.
#[cfg(unix)]
fn fake_tesseract(dir: &Path, words: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("tesseract");
    std::fs::write(
        &p,
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s\\n\\f' '{words}'\n"),
    )
    .expect("write");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    p
}

#[cfg(unix)]
fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).expect("write");
    p
}

/// A real picture of printed words: a text PDF page drawn as PNG by the child.
fn picture_of_words(lines: &[&str]) -> Vec<u8> {
    let pdf = extractor::sample_pdf_with_image(lines, (500.0, 50.0, 10.0, 10.0));
    child()
        .expect("child")
        .page_png(&pdf, &pdfium().expect("pdfium"), 1, 2400)
        .expect("drawn")
}

#[cfg(unix)]
#[test]
fn a_scanned_pdf_is_read_by_ocr_with_page_locators_marked_ocr() {
    let dir = tempfile::tempdir().expect("tmp");
    let scan = extractor::sample_pdf_with_image(&[], (0.0, 0.0, 612.0, 792.0));
    let path = write(dir.path(), "scan.pdf", &scan);
    let tess = fake_tesseract(dir.path(), "Incidents fell 37% between 2019 and 2021.");
    let ex = extractor_with(child, pdfium(), move || Ok(tess.clone()));
    let x = ex(&path, "application/pdf").expect("read by OCR");
    assert_eq!(
        x.text_origin,
        TextOrigin::Ocr,
        "OCR text is never passed off as a text layer"
    );
    assert_eq!(x.text, "Incidents fell 37% between 2019 and 2021.");
    assert_eq!(x.pages, Some(1));
    assert!(!x.segments.is_empty());
    for (words, l) in &x.segments {
        assert_eq!(l.page, Some(1), "every OCR segment names its page");
        let sliced: String = x
            .text
            .chars()
            .skip(l.char_start as usize)
            .take((l.char_end - l.char_start) as usize)
            .collect();
        assert_eq!(&sliced, words, "the locator slices back to the words");
    }

    // Without Tesseract: a clear refusal, nothing invented.
    let ex = extractor_with(child, pdfium(), no_ocr);
    let why = ex(&path, "application/pdf").expect_err("no OCR");
    assert!(why.contains("OCR unavailable"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_picture_gets_ocr_text_without_pages_or_none_when_ocr_is_missing() {
    let dir = tempfile::tempdir().expect("tmp");
    let png = picture_of_words(&["Figure 2"]);
    let path = write(dir.path(), "chart.png", &png);

    let tess = fake_tesseract(dir.path(), "Figure 2 Reported incidents");
    let ex = extractor_with(child, pdfium(), move || Ok(tess.clone()));
    let x = ex(&path, "image/png").expect("read");
    assert_eq!(x.text_origin, TextOrigin::Ocr);
    assert_eq!(x.text, "Figure 2 Reported incidents");
    assert!(
        x.segments.iter().all(|(_, l)| l.page.is_none()),
        "a picture has no pages"
    );
    let img = x.image.expect("facts from the child");
    assert_eq!(img.format, "png");
    assert!(img.width > 0 && !img.thumbnail_png.is_empty());

    let ex = extractor_with(child, pdfium(), no_ocr);
    let x = ex(&path, "image/png").expect("still imported");
    assert_eq!(x.text_origin, TextOrigin::None);
    assert!(x.text.is_empty() && x.segments.is_empty(), "no OCR, no words");

    // A hostile picture is refused by the child; the parent carries on.
    let bad = write(
        dir.path(),
        "bad.png",
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xff\xff\xff",
    );
    assert!(extractor_with(child, pdfium(), no_ocr)(&bad, "image/png").is_err());
}

/// With a real Tesseract installed, printed words in a picture are read back.
#[test]
fn real_tesseract_reads_printed_words_when_installed() {
    let Ok(tess) = folio_app::ocr::locate() else {
        eprintln!("Tesseract not installed: skipped");
        return;
    };
    let png = picture_of_words(&["Reported incidents fell 37 percent"]);
    let text = folio_app::ocr::read_png(&tess, &png).expect("read");
    assert!(text.contains("37"), "{text:?}");
    assert!(text.to_lowercase().contains("incidents"), "{text:?}");
}
