//! Dictionary packs and encyclopedias through the host (ADR-0052, ADR-0055): the student's file
//! is read only by the limited extractor child (the built `folio --extract`); the host keeps
//! its own copy of a verified pack and its own index of an encyclopedia, and asks the child for
//! one article at a time.

use std::path::PathBuf;

use csm::{kinds, Id};
use extractor::zim::fixture::{e, redirect, write as write_zim};
use folio_app::extract::{Child, EXTRACT_ARG};
use folio_app::host::{CoreHost, DataDirs};
use reference::pack;
use serde_json::{json, Value};

fn child() -> Child {
    Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![EXTRACT_ARG.to_string()],
    }
}

fn host() -> (tempfile::TempDir, CoreHost) {
    folio_app::host::set_child(child());
    let dir = tempfile::tempdir().expect("dir");
    let h = CoreHost::open(&DataDirs::under(dir.path())).expect("host");
    (dir, h)
}

fn cmd(t: &str, payload: Value) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": null,
        "target": null,
        "idempotency_key": null,
        "correlation_id": "reference",
        "payload": payload,
    })
}

fn sample_pack(path: &std::path::Path, id: &str) {
    let _ = std::fs::remove_file(path);
    let mut w = pack::PackWriter::create(
        path,
        &[
            ("id", id),
            ("name", "My slang"),
            ("version", "1"),
            ("licence", "CC BY-SA 4.0"),
            ("attribution", "Contributors"),
        ],
    )
    .expect("pack");
    w.add(&csm::PackEntry {
        word: "rizz".into(),
        pos: Some("noun".into()),
        etymology: None,
        senses: vec![pack::sense("Charm (test).", &["slang"], &[])],
        forms: vec![],
        pronunciations: vec![],
    })
    .expect("add");
    w.finish().expect("finish");
}

#[test]
fn a_pack_is_verified_in_the_child_copied_from_its_entries_read_and_removed() {
    let (dir, h) = host();
    let src = dir.path().join("my-slang.folio-dict");
    sample_pack(&src, "my-slang");
    let fp = pack::verify(&src).expect("fine").fingerprint;
    h.install_pack(&src).expect("installed");
    let o = h.query("reference.packs", &json!({})).expect("packs");
    assert_eq!(o["installed"][0]["id"], "my-slang");
    assert_eq!(o["installed"][0]["problem"], Value::Null);
    // Folio's own copy carries the publisher's fingerprint.
    assert_eq!(o["installed"][0]["fingerprint"], fp.as_str());
    let l = h
        .query(
            "reference.pack.lookup",
            &json!({ "pack_id": "my-slang", "word": "Rizz" }),
        )
        .expect("lookup");
    assert_eq!(l["entries"][0]["senses"][0]["labels"][0], "slang");
    assert!(src.exists());
    let copy = dir.path().join("reference/packs/my-slang.folio-dict");
    assert!(copy.exists());
    assert_eq!(pack::verify(&copy).expect("copy checks out").fingerprint, fp);
    let mut rm = cmd("reference.pack.remove", json!({}));
    rm["target"] = json!({ "record_id": "my-slang", "expected_revision": null });
    h.execute(rm).expect("removed");
    assert!(!copy.exists());
    assert!(src.exists());
    assert!(h
        .query(
            "reference.pack.lookup",
            &json!({ "pack_id": "my-slang", "word": "rizz" })
        )
        .is_err());
}

#[test]
fn hostile_packs_are_refused_and_nothing_is_left_behind() {
    let (dir, h) = host();
    let src = dir.path().join("bad.folio-dict");
    let refuse = |h: &CoreHost, why: &str| {
        let e = h.install_pack(&src).expect_err("refused");
        assert!(e.summary.contains(why), "{}", e.summary);
    };
    sample_pack(&src, "bad");
    let c = rusqlite::Connection::open(&src).expect("open");
    c.execute("UPDATE entries SET word = 'z'", []).expect("tamper");
    drop(c);
    refuse(&h, "changed after it was made");
    sample_pack(&src, "bad2");
    let c = rusqlite::Connection::open(&src).expect("open");
    c.execute_batch("CREATE TRIGGER t AFTER INSERT ON entries BEGIN SELECT 1; END;")
        .expect("tamper");
    drop(c);
    refuse(&h, "may not");
    std::fs::write(
        &src,
        b"SQLite format 3\0 and then nonsense that is not a database at all",
    )
    .expect("w");
    refuse(&h, "not a Folio dictionary pack");
    let left: Vec<_> = std::fs::read_dir(dir.path().join("reference/packs"))
        .map(|d| d.collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "no copy kept: {left:?}");
    let o = h.query("reference.packs", &json!({})).expect("packs");
    assert_eq!(o["installed"].as_array().map(Vec::len), Some(0));
}

fn encyclopedia() -> Vec<extractor::zim::fixture::E> {
    vec![
        e(
            'C',
            "Ray_Charles",
            "Ray Charles",
            0,
            "<h1>Ray Charles</h1><p>An American singer and pianist born in <a href=\"Albany%2C_Georgia\">Albany</a>.</p>\
             <h2>Music</h2><p>He shaped soul music.</p>",
        ),
        e('C', "Albany,_Georgia", "Albany, Georgia", 0, "<p>Albany is a city on the Flint River.</p>"),
        redirect('C', "Ray_Robinson", "Ray Robinson", ('C', "Ray_Charles")),
        redirect('C', "Loop_A", "Loop A", ('C', "Loop_B")),
        redirect('C', "Loop_B", "Loop B", ('C', "Loop_A")),
        e('M', "Title", "", 1, "Wikipedia test"),
        e('M', "Name", "", 1, "wikipedia_en_test"),
        e('M', "Creator", "", 1, "Wikipedia"),
        e('M', "Date", "", 1, "2026-11-01"),
    ]
}

#[test]
fn an_encyclopedia_is_indexed_by_the_child_searched_by_title_and_words_and_read_with_links() {
    let (dir, h) = host();
    let src = dir.path().join("wikipedia_en_test.zim");
    write_zim(&src, encyclopedia(), 5, 1, true);
    h.install_pack(&src).expect("installed");
    let o = h.query("reference.packs", &json!({})).expect("packs");
    let id = o["installed"][0]["id"].as_str().expect("id").to_string();
    assert_eq!(id, "zim-wikipedia-en-test");
    assert_eq!(o["installed"][0]["entries"], 2);
    assert!(dir.path().join(format!("reference/index/{id}.sqlite")).exists());
    let t = h
        .query(
            "reference.article.search",
            &json!({ "pack_id": id, "query": "ray" }),
        )
        .expect("titles");
    assert_eq!(t["hits"].as_array().map(Vec::len), Some(1), "{t}");
    let f = h
        .query(
            "reference.article.fulltext",
            &json!({ "pack_id": id, "query": "flint river" }),
        )
        .expect("words");
    assert_eq!(f["hits"][0]["path"], "Albany,_Georgia");
    assert!(f["coverage"].as_str().unwrap_or("").contains("every article"));
    let a = h
        .query(
            "reference.article",
            &json!({ "pack_id": id, "path": "Ray_Robinson" }),
        )
        .expect("article");
    assert_eq!(a["path"], "Ray_Charles");
    assert_eq!(a["redirected_from"], "Ray Robinson");
    assert_eq!(a["url"], "https://en.wikipedia.org/wiki/Ray_Charles");
    let link = &a["sections"][0]["links"][0];
    assert_eq!(link["path"], "Albany,_Georgia");
    // Following the link opens that article.
    let b = h
        .query(
            "reference.article",
            &json!({ "pack_id": id, "path": link["path"] }),
        )
        .expect("linked article");
    assert_eq!(b["title"], "Albany, Georgia");
    let e = h
        .query("reference.article", &json!({ "pack_id": id, "path": "Loop_A" }))
        .expect_err("circle");
    assert!(e.summary.contains("circle"), "{}", e.summary);
    // The file is swapped for another with the same size: the child's answer names another
    // file, so Folio refuses it.
    let mut b = std::fs::read(&src).expect("r");
    b[8] ^= 0xff;
    std::fs::write(&src, &b).expect("w");
    h.reference_load();
    let e = h
        .query(
            "reference.article",
            &json!({ "pack_id": id, "path": "Ray_Charles" }),
        )
        .expect_err("swapped");
    assert!(e.summary.contains("not the one installed"), "{}", e.summary);
}

#[test]
fn a_damaged_encyclopedia_is_not_installed() {
    let (dir, h) = host();
    let src = dir.path().join("broken.zim");
    write_zim(&src, encyclopedia(), 5, 1, true);
    let mut b = std::fs::read(&src).expect("r");
    let at = b.len() - 50;
    b[at] ^= 0x10;
    std::fs::write(&src, &b).expect("w");
    let e = h.install_pack(&src).expect_err("refused");
    assert!(e.summary.contains("checksum"), "{}", e.summary);
    assert!(
        !dir.path().join("reference/index").exists()
            || std::fs::read_dir(dir.path().join("reference/index"))
                .expect("d")
                .count()
                == 0
    );
}
