//! Folio dictionary packs: written, verified, refused when changed, read.

use std::path::Path;

use csm::PackEntry;
use reference::pack::{self, DictPack, PackWriter};

fn entry(word: &str, pos: &str, gloss: &str, labels: &[&str]) -> PackEntry {
    PackEntry {
        word: word.into(),
        pos: Some(pos.into()),
        etymology: Some("Written for Folio's tests.".into()),
        senses: vec![pack::sense(gloss, labels, &["An example written for this test."])],
        forms: vec![],
        pronunciations: vec![],
    }
}

fn make(path: &Path) -> String {
    let mut w = PackWriter::create(
        path,
        &[
            ("id", "test-slang"),
            ("name", "Test slang"),
            ("version", "2026.11"),
            ("licence", "CC BY-SA 4.0"),
            ("attribution", "Test contributors"),
            ("entry_url", "https://example.org/wiki/{word}"),
            ("data_date", "2026-11-20"),
        ],
    )
    .expect("create");
    w.add(&entry(
        "rizz",
        "noun",
        "Charisma, especially in romance.",
        &["slang", "Internet"],
    ))
    .expect("add");
    w.add(&entry("no cap", "phrase", "Honestly; no lie.", &["slang"]))
        .expect("add");
    w.add(&entry("Rizz", "verb", "To charm.", &["slang"]))
        .expect("add");
    w.add(&entry(
        "recieve",
        "verb",
        "Misspelling of receive.",
        &["misspelling"],
    ))
    .expect("add");
    w.finish().expect("finish")
}

#[test]
fn a_pack_is_verified_and_read() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    let fp = make(&p);
    let m = pack::verify(&p).expect("verified");
    assert_eq!(m.fingerprint, fp);
    assert_eq!(m.id(), "test-slang");
    assert_eq!(m.entries(), 4);
    let d = DictPack::open(&p, &fp).expect("open");
    let found = d.lookup("RIZZ", 10);
    assert_eq!(found.len(), 2, "both entries with the same look-up form");
    assert_eq!(found[0].senses[0].labels, vec!["slang", "Internet"]);
    assert!(d.has("no cap") && d.has("No  Cap") && !d.has("cap"));
    assert!(
        !d.has("recieve"),
        "a misspelling entry never makes a word correct"
    );
    assert_eq!(
        d.lookup("recieve", 5).len(),
        1,
        "it is still shown when looked up"
    );
    assert_eq!(
        d.entry_url("no cap").as_deref(),
        Some("https://example.org/wiki/no_cap")
    );
}

#[test]
fn a_changed_entry_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    make(&p);
    let c = rusqlite::Connection::open(&p).expect("open");
    c.execute(
        "UPDATE entries SET body = replace(body, 'Charisma', 'Charm') WHERE id = 1",
        [],
    )
    .expect("tamper");
    drop(c);
    let why = pack::verify(&p).expect_err("refused");
    assert!(why.contains("do not match its manifest"), "{why}");
}

#[test]
fn a_removed_or_added_entry_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    make(&p);
    let c = rusqlite::Connection::open(&p).expect("open");
    c.execute("DELETE FROM entries WHERE id = 2", []).expect("tamper");
    drop(c);
    assert!(pack::verify(&p).expect_err("refused").contains("holds 3"));
}

#[test]
fn a_changed_manifest_changes_the_fingerprint_and_is_not_opened_as_installed() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    let fp = make(&p);
    let c = rusqlite::Connection::open(&p).expect("open");
    c.execute(
        "UPDATE pack_manifest SET value = 'Public domain' WHERE key = 'licence'",
        [],
    )
    .expect("tamper");
    drop(c);
    let m = pack::verify(&p).expect("still consistent");
    assert_ne!(m.fingerprint, fp, "the licence is part of the fingerprint");
    assert!(DictPack::open(&p, &fp).is_err());
}

#[test]
fn packs_that_hold_more_than_data_are_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    make(&p);
    let c = rusqlite::Connection::open(&p).expect("open");
    c.execute_batch("CREATE TRIGGER t AFTER INSERT ON entries BEGIN SELECT 1; END;")
        .expect("trigger");
    drop(c);
    assert!(pack::verify(&p).expect_err("refused").contains("may not"));
    std::fs::write(&p, b"plain text").expect("w");
    assert!(pack::verify(&p).is_err());
}

#[test]
fn a_manifest_missing_its_licence_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.folio-dict");
    let mut w = PackWriter::create(
        &p,
        &[("id", "x"), ("name", "X"), ("version", "1"), ("attribution", "A")],
    )
    .expect("create");
    w.add(&entry("a", "noun", "b", &[])).expect("add");
    w.finish().expect("finish");
    assert!(pack::verify(&p).expect_err("refused").contains("no licence"));
}

/// A pack made by the committed converter (`data/build_wiktionary_pack.py`) from a small JSONL
/// sample written for Folio in kaikki.org's shape, so the script and Folio agree on the format.
#[test]
fn the_converter_scripts_pack_is_accepted() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample-wiktionary.folio-dict");
    let m = pack::verify(&p).expect("verified");
    assert_eq!(m.get("licence"), Some("CC BY-SA 4.0 and GFDL"));
    let d = DictPack::open(&p, &m.fingerprint).expect("open");
    let e = d.lookup("rizz", 5);
    assert!(!e.is_empty());
    assert!(e[0].senses.iter().any(|s| s.labels.iter().any(|l| l == "slang")));
    assert!(e[0].etymology.is_some());
    assert_eq!(
        d.entry_url("rizz").as_deref(),
        Some("https://en.wiktionary.org/wiki/rizz")
    );
}
