//! Acceptance tests for T3.6: the search projection.

use std::time::{Duration, Instant};

use csm::{kinds, Actor, EventDelivery, EventEnvelope, Id, MATCH_END, MATCH_START};
use domain::migrations::{PROJECT, PROJECT_DB_VERSION};
use domain::search::{self, SearchProjection};
use domain::Subscriber;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use storage::Database;

/// A project database with `n` extracted segments spread over assets. Returns the asset IDs too.
fn project(n: usize, per_asset: usize) -> (tempfile::TempDir, Connection) {
    let (d, c, _) = project_with_ids(n, per_asset);
    (d, c)
}

fn project_with_ids(n: usize, per_asset: usize) -> (tempfile::TempDir, Connection, Vec<String>) {
    let dir = tempfile::tempdir().expect("tmp");
    // Files and their search index live in the project database.
    let path = dir.path().join("project.sqlite");
    drop(Database::open(&path, PROJECT, &dir.path().join("b")).expect("db"));
    let mut conn = storage::connect(&path, PROJECT_DB_VERSION).expect("conn");
    let words = [
        "evidence",
        "river",
        "sediment",
        "hypothesis",
        "survey",
        "climate",
        "archive",
        "method",
        "sample",
        "error",
        "budget",
        "café",
        "naïve",
        "data",
        "result",
        "transect",
    ];
    let tx = conn.transaction().expect("tx");
    let mut seed = 7u64;
    let mut ids = Vec::new();
    for a in 0..n.div_ceil(per_asset) {
        let id = Id::<kinds::SourceAsset>::new().to_string();
        ids.push(id.clone());
        tx.execute(
            "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, revision, created_at, updated_at)
             VALUES (?1, ?2, 'text/plain', 1, ?3, 'kept', 'extracted', 1, 1, 1)",
            params![id, format!("source {a}.txt"), format!("{:064x}", a + 1)],
        ).expect("asset");
        let mut offset = 0u32;
        for s in 0..per_asset.min(n - a * per_asset) {
            let text: String = (0..12)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    words[(seed >> 33) as usize % words.len()]
                })
                .collect::<Vec<_>>()
                .join(" ");
            let len = text.chars().count() as u32;
            tx.execute(
                "INSERT INTO asset_segments VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, NULL)",
                params![id, s as i64, text, s as i64 + 1, offset, offset + len],
            )
            .expect("segment");
            offset += len + 2;
        }
    }
    tx.commit().expect("commit");
    (dir, conn, ids)
}

fn canonical_hash(conn: &Connection) -> String {
    let mut h = Sha256::new();
    for table in ["assets", "asset_segments"] {
        let mut st = conn
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
            .expect("prep");
        let cols = st.column_count();
        let mut rows = st.query([]).expect("q");
        while let Some(r) = rows.next().expect("row") {
            for i in 0..cols {
                h.update(format!("{:?}|", r.get_ref(i).expect("v")).as_bytes());
            }
        }
    }
    hex::encode(h.finalize())
}

#[test]
fn rebuild_from_scratch_gives_identical_results_and_never_touches_canonical_tables() {
    let (_d, mut conn) = project(2_000, 100);
    let before_canon = canonical_hash(&conn);
    search::rebuild(&mut conn).expect("first build");
    let queries = [
        "river sediment",
        "evidence",
        "caf",
        "naive",
        "transect budget",
        "hypo",
    ];
    let first: Vec<_> = queries
        .iter()
        .map(|q| search::query(&conn, q, 25).expect("q"))
        .collect();
    conn.execute("DELETE FROM search_index", []).expect("wipe");
    assert!(search::query(&conn, "river", 5).expect("q").hits.is_empty());
    search::rebuild(&mut conn).expect("rebuild");
    let second: Vec<_> = queries
        .iter()
        .map(|q| search::query(&conn, q, 25).expect("q"))
        .collect();
    assert_eq!(first, second);
    assert!(first.iter().all(|r| !r.hits.is_empty()));
    assert_eq!(canonical_hash(&conn), before_canon, "canonical tables unchanged");
}

#[test]
fn hits_carry_exact_locators_and_marked_snippets() {
    let (_d, mut conn) = project(50, 10);
    search::rebuild(&mut conn).expect("build");
    let r = search::query(&conn, "sedim", 10).expect("q");
    for h in &r.hits {
        let seg: String = conn
            .query_row(
                "SELECT text FROM asset_segments WHERE asset_id = ?1 AND seq = ?2",
                params![h.asset_id.to_string(), h.seq],
                |r| r.get(0),
            )
            .expect("segment");
        assert_eq!(
            seg.chars().count() as u32,
            h.locator.char_end - h.locator.char_start
        );
        assert!(h.snippet.contains(MATCH_START) && h.snippet.contains(MATCH_END));
    }
    // Accent-insensitive.
    assert!(!search::query(&conn, "naive", 5).expect("q").hits.is_empty());
}

#[test]
fn user_text_is_never_interpreted_as_search_syntax() {
    let (_d, mut conn) = project(50, 10);
    search::rebuild(&mut conn).expect("build");
    for hostile in [
        "\"",
        "river OR",
        "NEAR(river data)",
        "* ",
        "body:river",
        "^river",
        "a\"b",
        ")))",
        "-river",
        "",
    ] {
        assert!(search::query(&conn, hostile, 10).is_ok(), "{hostile:?}");
    }
}

#[test]
fn the_dispatcher_keeps_the_index_current() {
    let (_d, conn, ids) = project_with_ids(20, 10);
    let path = conn.path().expect("path").to_string();
    let project_id: Id<kinds::Project> = Id::new();
    let mut proj = SearchProjection::new(
        storage::connect(std::path::Path::new(&path), PROJECT_DB_VERSION).expect("c"),
        project_id,
    );
    let asset = ids[0].clone();
    let deliver = |p: &mut SearchProjection, ty: &str, stream: &str, seq: u64| {
        p.deliver(&EventDelivery {
            stream: stream.into(),
            sequence: seq,
            event: EventEnvelope {
                event_id: Id::new(),
                event_type: ty.into(),
                schema_version: 1,
                occurred_at: 0,
                project_id: None,
                record_id: Some(asset.clone()),
                revision: None,
                actor: Actor::System,
                correlation_id: "t".into(),
                causation_id: None,
                payload: serde_json::Value::Null,
            },
        })
    };
    let count = || {
        conn.query_row("SELECT COUNT(*) FROM search_index", [], |r| r.get::<_, i64>(0))
            .expect("n")
    };
    deliver(&mut proj, "asset.extraction_extracted", "another-project", 1).expect("ignored");
    assert_eq!(count(), 0, "events from another project are ignored");
    deliver(
        &mut proj,
        "asset.extraction_extracted",
        &project_id.to_string(),
        1,
    )
    .expect("index");
    assert_eq!(count(), 10);
    deliver(
        &mut proj,
        "asset.extraction_extracted",
        &project_id.to_string(),
        1,
    )
    .expect("again");
    assert_eq!(count(), 10, "redelivery is harmless");
    deliver(&mut proj, "asset.extraction_pending", &project_id.to_string(), 2).expect("remove");
    assert_eq!(count(), 0);
}

#[test]
fn queries_answer_within_100_ms_p95_on_50k_segments() {
    let (_d, mut conn) = project(50_000, 500);
    search::rebuild(&mut conn).expect("build");
    let queries = [
        "river",
        "sediment survey",
        "evi",
        "climate archive method",
        "café",
        "data result",
        "hypothesis",
        "tra",
        "budget error",
        "sample",
        "naïve data",
        "x",
    ];
    let mut times = Vec::new();
    for round in 0..10 {
        for q in &queries {
            let t = Instant::now();
            let r = search::query(&conn, q, 20).expect("q");
            times.push(t.elapsed());
            if round == 0 {
                assert!(r.hits.len() <= 20);
            }
        }
    }
    times.sort();
    let p95 = times[(times.len() * 95) / 100];
    eprintln!(
        "search p95 over {} queries: {:?} (max {:?})",
        times.len(),
        p95,
        times.last()
    );
    // The budget is for a student's computer; shared CI runners (notably Intel macOS) are
    // slower and noisier, so they get more room while still catching a real regression.
    let budget = if std::env::var_os("CI").is_some() {
        300
    } else {
        100
    };
    assert!(
        p95 <= Duration::from_millis(budget),
        "p95 {p95:?} (budget {budget} ms)"
    );
}
