//! Encyclopedia (ZIM) files and dictionary packs read in the limited child, through a file
//! handle (ADR-0054): good files answer with what the main process needs, hostile ones are
//! refused in words or stopped by the child's limits, never trusted.

use std::path::{Path, PathBuf};

use extractor::zim::fixture::{cluster, e, redirect, write as write_zim, write_with, E};
use extractor::{file_request, parse_response, Response, FILE_ARG};
use runtime::{run_limited_file, Limits, RunError};
use sha2::{Digest, Sha256};

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_folio-extractor"))
}

fn ask(path: &Path, mode: &str, article: Option<&str>, check: bool) -> Result<Response, String> {
    let f = std::fs::File::open(path).expect("open");
    let limits = Limits {
        memory_bytes: 512 * 1024 * 1024,
        max_output_bytes: 64 * 1024 * 1024,
        ..Limits::default()
    };
    let out = run_limited_file(
        &exe(),
        &[FILE_ARG.to_string(), file_request(mode, article, check)],
        f,
        &limits,
    )
    .map_err(|e: RunError| e.to_string())?;
    parse_response(&out)
}

fn refused(r: Result<Response, String>) -> String {
    match r {
        Ok(Response::Refused { reason, .. }) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn entries() -> Vec<E> {
    vec![
        e(
            'C',
            "Ray_Charles",
            "Ray Charles",
            0,
            "<h1>Ray Charles</h1><p>An American singer born in <a href=\"Albany\">Albany</a>.</p>",
        ),
        e('C', "Albany", "Albany", 0, "<p>Albany is a city in Georgia.</p>"),
        redirect('C', "Ray_Robinson", "Ray Robinson", ('C', "Ray_Charles")),
        redirect('C', "Loop_A", "Loop A", ('C', "Loop_B")),
        redirect('C', "Loop_B", "Loop B", ('C', "Loop_A")),
        e('M', "Title", "", 1, "Test encyclopedia"),
        e('M', "Name", "", 1, "wikipedia_en_test"),
        e('M', "Date", "", 1, "2026-11-01"),
    ]
}

#[test]
fn a_zim_file_is_indexed_and_read_in_the_child() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.zim");
    write_zim(&p, entries(), 5, 1, true);
    let ix = match ask(&p, "zim_index", None, true) {
        Ok(Response::ZimIndexed { index, .. }) => index,
        other => panic!("{other:?}"),
    };
    assert_eq!(ix.articles, 2);
    assert_eq!(ix.broken_redirects, 2);
    assert!(ix.checksum.is_some());
    assert_eq!(
        ix.metadata.get("Title").map(String::as_str),
        Some("Test encyclopedia")
    );
    assert!(ix
        .titles
        .iter()
        .any(|t| t.title == "Ray Robinson" && t.target.as_deref() == Some("Ray_Charles")));
    assert!(ix
        .texts
        .iter()
        .any(|t| t.path == "Albany" && t.text.contains("city in Georgia")));
    let a = match ask(&p, "zim_article", Some("Ray_Robinson"), false) {
        Ok(Response::ZimArticle { article, .. }) => article,
        other => panic!("{other:?}"),
    };
    assert_eq!(a.uuid, ix.uuid);
    assert_eq!(a.path, "Ray_Charles");
    assert_eq!(a.redirected_from.as_deref(), Some("Ray Robinson"));
    assert_eq!(a.sections[0].links[0].path, "Albany");
    assert!(refused(ask(&p, "zim_article", Some("Loop_A"), false)).contains("circle"));
    assert!(refused(ask(&p, "zim_article", Some("Nowhere"), false)).contains("not in this file"));
}

#[test]
fn hostile_zim_files_are_refused_or_stopped_by_the_child() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("h.zim");
    // Not a ZIM file at all.
    std::fs::write(&p, vec![0x41u8; 4096]).expect("w");
    assert_eq!(
        refused(ask(&p, "zim_index", None, true)),
        "This is not a ZIM file."
    );
    // A changed byte fails the checksum at install.
    write_zim(&p, entries(), 5, 1, true);
    let mut b = std::fs::read(&p).expect("r");
    let at = b.len() - 40;
    b[at] ^= 1;
    std::fs::write(&p, &b).expect("w");
    assert!(refused(ask(&p, "zim_index", None, true)).contains("checksum"));
    // An index that points past the end of the file.
    write_zim(&p, entries(), 5, 1, true);
    let mut b = std::fs::read(&p).expect("r");
    b[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    std::fs::write(&p, &b).expect("w");
    assert!(refused(ask(&p, "zim_index", None, false)).contains("damaged"));
    // A cluster whose offsets lie: reported per article, never trusted.
    let mut list = entries();
    let mut lying = cluster(&[b"<p>a</p>".to_vec(), b"<p>b</p>".to_vec()], 1);
    lying[1..5].copy_from_slice(&9_999u32.to_le_bytes());
    write_with(&p, &mut list, 1, 1, false, Some(lying));
    let r = ask(&p, "zim_index", None, false);
    let Ok(Response::ZimIndexed { index, .. }) = r else {
        panic!("{r:?}")
    };
    assert!(index.unreadable > 0);
    // A decompression bomb (zstd, 160 MiB of zeros in a few KiB) is stopped at Folio's
    // cluster limit inside the child, which has a memory limit of its own.
    let mut list = entries();
    let bomb = cluster(&[b"<p>x</p>".to_vec(), vec![0u8; 160 * 1024 * 1024]], 5);
    assert!(bomb.len() < 1024 * 1024);
    write_with(&p, &mut list, 5, 1, false, Some(bomb));
    let why = refused(ask(&p, "zim_article", Some("Albany"), false));
    assert!(
        why.contains("larger than Folio reads") || why.contains("damaged"),
        "{why}"
    );
}

/// A dictionary pack written by hand (the extractor cannot use the reference crate's writer).
fn make_pack(path: &Path, rows: &[(&str, &str)], tamper: Option<&str>) {
    let _ = std::fs::remove_file(path);
    let c = rusqlite::Connection::open(path).expect("open");
    c.execute_batch(
        "CREATE TABLE pack_manifest (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE entries (id INTEGER PRIMARY KEY, word TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL);
         CREATE INDEX entries_key ON entries (key);",
    )
    .expect("schema");
    let mut h = Sha256::new();
    for (i, (w, gloss)) in rows.iter().enumerate() {
        let body = format!(
            "{{\"word\":\"{w}\",\"pos\":null,\"etymology\":null,\"senses\":[{{\"glosses\":[\"{gloss}\"],\"labels\":[],\"examples\":[]}}],\"forms\":[],\"pronunciations\":[]}}"
        );
        let id = i as i64 + 1;
        h.update(format!("{id}\t{w}\t{w}\t{body}\n").as_bytes());
        c.execute(
            "INSERT INTO entries VALUES (?1, ?2, ?2, ?3)",
            rusqlite::params![id, w, body],
        )
        .expect("row");
    }
    let sum: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let n = rows.len().to_string();
    for (k, v) in [
        ("format", extractor::pack::FORMAT),
        ("id", "test-pack"),
        ("kind", "dictionary"),
        ("name", "Test"),
        ("version", "1"),
        ("licence", "CC0"),
        ("attribution", "Folio tests"),
        ("entries", n.as_str()),
        ("content_sha256", sum.as_str()),
    ] {
        c.execute(
            "INSERT INTO pack_manifest VALUES (?1, ?2)",
            rusqlite::params![k, v],
        )
        .expect("manifest");
    }
    if let Some(sql) = tamper {
        c.execute_batch(sql).expect("tamper");
    }
}

#[test]
fn a_pack_is_verified_in_the_child_and_its_entries_come_back() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("p.folio-dict");
    make_pack(&p, &[("rizz", "Charm."), ("yeet", "To throw.")], None);
    let v = match ask(&p, "pack_verify", None, false) {
        Ok(Response::Pack { pack, .. }) => pack,
        other => panic!("{other:?}"),
    };
    assert_eq!(v.entries.len(), 2);
    assert_eq!(v.entries[0].word, "rizz");
    assert_eq!(v.fingerprint, extractor::pack::fingerprint(&v.manifest));
    // What came back checks out again (the main process does this before writing its copy).
    extractor::pack::check_rows(&v.manifest, &v.entries).expect("rows");
}

#[test]
fn hostile_packs_are_refused_in_the_child() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("p.folio-dict");
    // A changed entry.
    make_pack(
        &p,
        &[("rizz", "Charm.")],
        Some("UPDATE entries SET body = replace(body, 'Charm', 'Harm');"),
    );
    assert!(refused(ask(&p, "pack_verify", None, false)).contains("changed after it was made"));
    // A trigger or view (code in the schema) is refused before anything is read.
    make_pack(
        &p,
        &[("rizz", "Charm.")],
        Some("CREATE TRIGGER t AFTER INSERT ON entries BEGIN SELECT 1; END;"),
    );
    assert!(refused(ask(&p, "pack_verify", None, false)).contains("may not"));
    make_pack(
        &p,
        &[("rizz", "Charm.")],
        Some("CREATE VIEW v AS SELECT * FROM entries;"),
    );
    assert!(refused(ask(&p, "pack_verify", None, false)).contains("may not"));
    // An entry that is not an entry.
    make_pack(&p, &[("rizz", "Charm.")], None);
    {
        let c = rusqlite::Connection::open(&p).expect("open");
        c.execute_batch("UPDATE entries SET body = 'not json';")
            .expect("tamper");
    }
    assert!(!refused(ask(&p, "pack_verify", None, false)).is_empty());
    // Malformed SQLite: the right header, garbage pages.
    make_pack(&p, &[("rizz", "Charm.")], None);
    let mut b = std::fs::read(&p).expect("r");
    let n = b.len();
    for (i, x) in b[100..n].iter_mut().enumerate() {
        *x = (i * 7 + 3) as u8;
    }
    std::fs::write(&p, &b).expect("w");
    let why = refused(ask(&p, "pack_verify", None, false));
    assert!(
        why.contains("not a Folio dictionary pack") || why.contains("damaged"),
        "{why}"
    );
    // Not SQLite at all, and empty.
    std::fs::write(&p, b"hello").expect("w");
    assert!(refused(ask(&p, "pack_verify", None, false)).contains("not a Folio dictionary pack"));
    std::fs::write(&p, b"").expect("w");
    assert!(refused(ask(&p, "pack_verify", None, false)).contains("not a Folio dictionary pack"));
}
