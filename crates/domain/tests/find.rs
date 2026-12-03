//! ADR-0064: one search across everything in a project, and its benchmark.

use std::time::Instant;

use csm::{FindKind, FindQuery, MATCH_END, MATCH_START};
use domain::find::{self, FindProjection};
use domain::migrations::{PROJECT, PROJECT_DB_VERSION};
use domain::{search, Subscriber};
use rusqlite::{params, Connection};
use serde_json::json;
use storage::Database;

fn empty_project() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("project.sqlite");
    drop(Database::open(&path, PROJECT, &dir.path().join("b")).expect("db"));
    let conn = storage::connect(&path, PROJECT_DB_VERSION).expect("conn");
    (dir, conn)
}

fn asset(conn: &Connection, id: &str, name: &str, passages: &[(&str, Option<u32>)], at: i64) {
    conn.execute(
        "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, revision, created_at, updated_at)
         VALUES (?1, ?2, 'text/plain', 1, ?3, 'kept', 'extracted', 1, ?4, ?4)",
        params![id, name, format!("{:0>64}", id.len() + name.len() + at as usize), at],
    )
    .expect("asset");
    let mut offset = 0u32;
    for (seq, (text, page)) in passages.iter().enumerate() {
        let len = text.chars().count() as u32;
        conn.execute(
            "INSERT INTO asset_segments VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7)",
            params![id, seq as i64, text, seq as i64 + 1, offset, offset + len, page],
        )
        .expect("segment");
        offset += len + 2;
    }
}

fn para(seg: &str, text: &str) -> serde_json::Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": text }] })
}

const DOC: &str = "doc_01a1cdcbf7cb7a478afc86e0dc7f7ca1";
const AST: &str = "ast_01a1cdcbf7cb7a478afc86e0dc7f7ca2";
const CAP_AST: &str = "ast_01a1cdcbf7cb7a478afc86e0dc7f7ca3";
const SRC: &str = "src_01a1cdcbf7cb7a478afc86e0dc7f7ca4";

/// A small project with one of everything, written straight into its tables.
fn project() -> (tempfile::TempDir, Connection) {
    let (d, conn) = empty_project();
    asset(
        &conn,
        AST,
        "coastal-erosion.pdf",
        &[
            (
                "Rising sea levels drive coastal erosion along the estuary.",
                Some(1),
            ),
            ("The café survey sampled sediment at twelve transects.", Some(2)),
            ("Erosion budgets were estimated from aerial photographs.", Some(3)),
        ],
        1_000,
    );
    asset(
        &conn,
        CAP_AST,
        "news page.html",
        &[("A news report on erosion and sea walls.", None)],
        2_000,
    );
    conn.execute(
        "INSERT INTO sources (id, kind, fields, field_states, asset_id, revision, created_at, updated_at)
         VALUES (?1, 'article', ?2, '{}', ?3, 1, 1000, 1000)",
        params![
            SRC,
            json!({"title": "Coastal erosion in estuaries", "authors": [{"family": "Núñez", "given": "Ana"}], "issued": "2021"}).to_string(),
            AST
        ],
    )
    .expect("source");
    conn.execute(
        "INSERT INTO captures (id, asset_id, source_id, url, url_key, title, mode, captured_at, fingerprint, pages, created_at)
         VALUES ('cap_01a1cdcbf7cb7a478afc86e0dc7f7ca5', ?1, NULL, 'https://news.example/erosion', 'news.example/erosion', 'Sea walls fail', 'page', 2000, 'f', 1, 2000)",
        [CAP_AST],
    )
    .expect("capture");
    let body = json!({ "type": "doc", "content": [
        para("seg_a", "Coastal erosion is accelerating because of rising sea levels."),
        para("seg_b", "My hypothesis is that sea walls shift erosion down the coast."),
    ]});
    conn.execute(
        "INSERT INTO documents (id, name, status, settings, body, words, revision, created_at, updated_at)
         VALUES (?1, 'Essay draft', 'active', '{}', ?2, 20, 3, 100, 3000)",
        params![DOC, body.to_string()],
    )
    .expect("doc");
    for (seg, rev, text) in [
        ("seg_a", 1, "Coastal erosion is a mystery to geologists."),
        (
            "seg_a",
            3,
            "Coastal erosion is accelerating because of rising sea levels.",
        ),
        (
            "seg_b",
            2,
            "My hypothesis is that sea walls shift erosion down the coast.",
        ),
    ] {
        conn.execute(
            "INSERT INTO segment_history (document_id, segment_id, revision, at, change, text, origins)
             VALUES (?1, ?2, ?3, ?4, 'edited', ?5, '[]')",
            params![DOC, seg, rev, rev * 1000, text],
        )
        .expect("history");
    }
    conn.execute(
        "INSERT INTO evidence (id, kind, text, asset_id, source_id, char_start, char_end, page, author, state, revision, created_at, updated_at)
         VALUES ('evd_01a1cdcbf7cb7a478afc86e0dc7f7ca6', 'quote', 'Rising sea levels drive coastal erosion', ?1, ?2, 0, 39, 1, '{\"type\":\"user\"}', 'accepted', 1, 1500, 1500)",
        params![AST, SRC],
    )
    .expect("evidence");
    conn.execute(
        "INSERT INTO evidence (id, kind, text, asset_id, source_id, author, state, revision, created_at, updated_at)
         VALUES ('evd_01a1cdcbf7cb7a478afc86e0dc7f7ca7', 'quote', 'erosion rejected quote', ?1, ?2, '{\"type\":\"user\"}', 'rejected', 1, 1500, 1500)",
        params![AST, SRC],
    )
    .expect("evidence");
    conn.execute(
        "INSERT INTO claims (id, text, kind, kind_basis, revision, created_at, updated_at)
         VALUES ('clm_01a1cdcbf7cb7a478afc86e0dc7f7ca8', 'Sea walls move erosion elsewhere', 'interpretation', 'declared', 1, 1600, 1600)",
        [],
    )
    .expect("claim");
    conn.execute(
        "INSERT INTO source_notes (id, asset_id, page, text, revision, created_at, updated_at)
         VALUES ('nte_01a1cdcbf7cb7a478afc86e0dc7f7ca9', ?1, 2, 'Check the naïve sampling of erosion here', 1, 1700, 1700)",
        [AST],
    )
    .expect("note");
    conn.execute(
        "INSERT INTO concepts (id, term, definition, source_ids, revision, created_at, updated_at)
         VALUES ('cpt_01a1cdcbf7cb7a478afc86e0dc7f7caa', 'Longshore drift', 'Movement of sediment along a coast causing erosion', '[]', 1, 1800, 1800)",
        [],
    )
    .expect("concept");
    conn.execute(
        "INSERT INTO ai_sessions (id, mode, model, backend, model_name, started_at, revision)
         VALUES ('ais_01a1cdcbf7cb7a478afc86e0dc7f7cab', 'research', '{}', 'llama', 'tiny', 1900, 1)",
        [],
    )
    .expect("session");
    for (id, seq, role, text) in [
        (
            "msg_01a1cdcbf7cb7a478afc86e0dc7f7cac",
            1,
            "student",
            "What causes erosion near sea walls?",
        ),
        (
            "msg_01a1cdcbf7cb7a478afc86e0dc7f7cad",
            2,
            "assistant",
            "Sea walls reflect wave energy, which can increase erosion nearby.",
        ),
    ] {
        conn.execute(
            "INSERT INTO ai_messages (id, session_id, seq, role, content, created_at)
             VALUES (?1, 'ais_01a1cdcbf7cb7a478afc86e0dc7f7cab', ?2, ?3, ?4, 1900)",
            params![id, seq, role, text],
        )
        .expect("message");
    }
    conn.execute(
        "INSERT INTO paper_comments (id, document_id, segment_id, char_start, char_end, quote, anchored_revision, text, author, status, revision, created_at, updated_at)
         VALUES ('cmt_01a1cdcbf7cb7a478afc86e0dc7f7cae', ?1, 'seg_b', 0, 13, 'My hypothesis', 3, 'Is erosion measured or assumed?', 'student', 'open', 1, 2500, 2500)",
        [DOC],
    )
    .expect("comment");
    conn.execute(
        "INSERT INTO code_runs (id, kind, document_id, segment_id, document_revision, language, code, code_sha256, code_origins,
            interpreter, interpreter_version, started_at, finished_at, ended, isolation, limits, stdout, stderr, outputs_sha256)
         VALUES ('crn_01a1cdcbf7cb7a478afc86e0dc7f7caf', 'run', ?1, 'seg_b', 3, 'python', 'print(erosion_rate)', 'x', '[]', 'python', '3', 2600, 2601, 'ok', 'none', '{}', '0.42 m per year of erosion', '', 'y')",
        [DOC],
    )
    .expect("code run");
    // Who made each record, as the project's record says (the person filter reads it).
    for (k, id) in [
        DOC,
        SRC,
        "evd_01a1cdcbf7cb7a478afc86e0dc7f7ca6",
        "clm_01a1cdcbf7cb7a478afc86e0dc7f7ca8",
        "nte_01a1cdcbf7cb7a478afc86e0dc7f7ca9",
        "cpt_01a1cdcbf7cb7a478afc86e0dc7f7caa",
        "ais_01a1cdcbf7cb7a478afc86e0dc7f7cab",
        "cmt_01a1cdcbf7cb7a478afc86e0dc7f7cae",
        "crn_01a1cdcbf7cb7a478afc86e0dc7f7caf",
        "cap_01a1cdcbf7cb7a478afc86e0dc7f7ca5",
    ]
    .into_iter()
    .enumerate()
    {
        conn.execute(
            "INSERT INTO audit (at, actor, command_type, event_type, record_id, correlation_id, payload, prev_hash, hash)
             VALUES (1, '{\"type\":\"user\"}', 'x', 'x.made', ?1, 'c', '{}', 'p', ?2)",
            params![id, format!("h{k}")],
        )
        .expect("audit");
    }
    (d, conn)
}

fn build(conn: &mut Connection) {
    search::rebuild(conn).expect("passages");
    find::rebuild(conn).expect("find");
}

fn q(text: &str) -> FindQuery {
    FindQuery {
        text: text.into(),
        ..Default::default()
    }
}

fn kinds(r: &csm::FindResults) -> Vec<FindKind> {
    r.groups.iter().map(|g| g.kind).collect()
}

#[test]
fn one_search_finds_every_kind_grouped_with_the_students_own_material_first() {
    let (_d, mut conn) = project();
    build(&mut conn);
    let r = find::find(&conn, &q("erosion")).expect("find");
    assert_eq!(
        kinds(&r),
        vec![
            FindKind::Paper,
            FindKind::Note,
            FindKind::Evidence,
            FindKind::Claim,
            FindKind::Comment,
            FindKind::Concept,
            FindKind::SourceText,
            FindKind::Source,
            FindKind::Capture,
            FindKind::Ai,
            FindKind::Code,
        ]
    );
    // Rejected evidence is not offered; earlier versions only when asked.
    let ev = r
        .groups
        .iter()
        .find(|g| g.kind == FindKind::Evidence)
        .expect("ev");
    assert_eq!(ev.total, 1);
    for g in &r.groups {
        assert_eq!(g.total as usize, g.hits.len(), "{:?}", g.kind);
        for h in &g.hits {
            assert!(
                h.snippet.contains(MATCH_START) && h.snippet.contains(MATCH_END),
                "{h:?}"
            );
        }
    }
    // AI conversations are labelled: the answer is the assistant's, the question is not.
    let ai = r.groups.iter().find(|g| g.kind == FindKind::Ai).expect("ai");
    assert!(ai.label.contains("AI"));
    assert!(ai
        .hits
        .iter()
        .any(|h| h.ai && h.person.as_deref() == Some("assistant")));
    assert!(ai.hits.iter().any(|h| !h.ai));
    // The captured page's text is under captures, not source text.
    let cap = r
        .groups
        .iter()
        .find(|g| g.kind == FindKind::Capture)
        .expect("cap");
    assert!(cap
        .hits
        .iter()
        .any(|h| h.place.asset_id.as_deref() == Some(CAP_AST)));
    let text = r
        .groups
        .iter()
        .find(|g| g.kind == FindKind::SourceText)
        .expect("text");
    assert!(text.hits.iter().all(|h| h.place.asset_id.as_deref() == Some(AST)));
    assert_eq!(r.total, r.groups.iter().map(|g| g.total).sum::<u64>());
}

#[test]
fn hits_open_at_their_exact_place() {
    let (_d, mut conn) = project();
    build(&mut conn);
    let r = find::find(&conn, &q("transects")).expect("find");
    let h = &r.groups[0].hits[0];
    assert_eq!(h.kind, FindKind::SourceText);
    assert_eq!(h.place.asset_id.as_deref(), Some(AST));
    assert_eq!(h.place.source_id.as_deref(), Some(SRC));
    assert_eq!(h.place.page, Some(2));
    let start = h.place.char_start.expect("start") as usize;
    let end = h.place.char_end.expect("end") as usize;
    let whole: String = conn
        .query_row(
            "SELECT group_concat(text, char(10) || char(10)) FROM (SELECT text FROM asset_segments WHERE asset_id = ?1 ORDER BY seq)",
            [AST],
            |r| r.get(0),
        )
        .expect("text");
    let passage: String = whole.chars().skip(start).take(end - start).collect();
    assert!(passage.contains("transects"));

    let r = find::find(&conn, &q("hypothesis")).expect("find");
    let paper = &r
        .groups
        .iter()
        .find(|g| g.kind == FindKind::Paper)
        .expect("paper")
        .hits[0];
    assert_eq!(paper.place.document_id.as_deref(), Some(DOC));
    assert_eq!(paper.place.segment_id.as_deref(), Some("seg_b"));
    assert_eq!(paper.title, "Essay draft");
    let note = &find::find(&conn, &q("sampling")).expect("find").groups[0];
    assert_eq!(note.kind, FindKind::Note);
    assert_eq!(note.hits[0].place.page, Some(2));
    assert_eq!(note.hits[0].place.asset_id.as_deref(), Some(AST));
}

#[test]
fn phrases_prefixes_and_accents() {
    let (_d, mut conn) = project();
    build(&mut conn);
    // A phrase must match in order; the same words apart do not.
    let r = find::find(&conn, &q("\"rising sea levels\"")).expect("phrase");
    assert!(r.total >= 3);
    let r = find::find(&conn, &q("\"levels sea rising\"")).expect("phrase");
    assert_eq!(r.total, 0);
    // Prefix: the last word, or any word ending in *.
    assert!(find::find(&conn, &q("transec")).expect("p").total > 0);
    assert!(find::find(&conn, &q("hypoth* walls")).expect("p").total > 0);
    // Accents and case are ignored both ways.
    assert!(find::find(&conn, &q("CAFE")).expect("a").total > 0);
    assert!(find::find(&conn, &q("naive")).expect("a").total > 0);
    assert!(find::find(&conn, &q("nunez")).expect("a").groups[0].kind == FindKind::Source);
    // Search syntax typed by the student is just words.
    assert_eq!(find::find(&conn, &q("erosion NOT walls")).expect("s").total, 0);
    assert_eq!(find::find(&conn, &q("\"")).expect("s").total, 0);
}

#[test]
fn earlier_versions_only_when_asked_and_never_the_text_it_has_now() {
    let (_d, mut conn) = project();
    build(&mut conn);
    assert_eq!(find::find(&conn, &q("mystery")).expect("f").total, 0);
    let mut with = q("mystery");
    with.versions = true;
    let r = find::find(&conn, &with).expect("f");
    assert_eq!(kinds(&r), vec![FindKind::PaperVersion]);
    assert_eq!(r.groups[0].hits[0].place.revision, Some(1));
    assert_eq!(r.groups[0].hits[0].place.segment_id.as_deref(), Some("seg_a"));
    // Text the paper still has is the current paper's hit, not an earlier version's.
    let mut with = q("accelerating");
    with.versions = true;
    assert_eq!(
        kinds(&find::find(&conn, &with).expect("f")),
        vec![FindKind::Paper]
    );
}

#[test]
fn filters_by_kind_source_person_and_date() {
    let (_d, mut conn) = project();
    build(&mut conn);
    let mut f = q("erosion");
    f.kinds = vec![FindKind::Claim, FindKind::Concept];
    assert_eq!(
        kinds(&find::find(&conn, &f).expect("k")),
        vec![FindKind::Claim, FindKind::Concept]
    );

    let mut f = q("erosion");
    f.source = Some(SRC.into());
    let r = find::find(&conn, &f).expect("s");
    assert_eq!(
        kinds(&r),
        vec![
            FindKind::Note,
            FindKind::Evidence,
            FindKind::SourceText,
            FindKind::Source
        ]
    );
    let mut f = q("erosion");
    f.source = Some(CAP_AST.into());
    assert_eq!(kinds(&find::find(&conn, &f).expect("s")), vec![FindKind::Capture]);

    let mut f = q("erosion");
    f.person = Some("assistant".into());
    let r = find::find(&conn, &f).expect("p");
    assert_eq!(kinds(&r), vec![FindKind::Ai]);
    assert!(r.groups[0].hits.iter().all(|h| h.ai));

    let mut f = q("erosion");
    f.from = Some(1_550);
    f.to = Some(1_850);
    assert_eq!(
        kinds(&find::find(&conn, &f).expect("d")),
        vec![FindKind::Note, FindKind::Claim, FindKind::Concept]
    );
}

#[test]
fn kept_current_by_events_and_the_same_as_a_rebuild() {
    let (_d, mut conn) = project();
    build(&mut conn);
    let queries = [
        "erosion",
        "sea walls",
        "\"rising sea\"",
        "drift",
        "transect",
        "wave",
    ];
    let snapshot = |c: &Connection| -> Vec<csm::FindResults> {
        queries
            .iter()
            .map(|t| {
                let mut x = find::find(c, &q(t)).expect("q");
                x.elapsed_ms = 0;
                x
            })
            .collect()
    };
    // Change records, then let the projection follow the events that name them.
    conn.execute(
        "UPDATE claims SET withdrawn = 1 WHERE id = 'clm_01a1cdcbf7cb7a478afc86e0dc7f7ca8'",
        [],
    )
    .expect("withdraw");
    conn.execute(
        "UPDATE concepts SET definition = 'Waves carry sand along the shore', revision = 2 WHERE id = 'cpt_01a1cdcbf7cb7a478afc86e0dc7f7caa'",
        [],
    )
    .expect("concept");
    let body = json!({ "type": "doc", "content": [ para("seg_a", "Wave energy and drift explain it.") ]});
    conn.execute(
        "UPDATE documents SET body = ?1, revision = 4 WHERE id = ?2",
        params![body.to_string(), DOC],
    )
    .expect("save");
    conn.execute(
        "INSERT INTO segment_history (document_id, segment_id, revision, at, change, text, origins)
         VALUES (?1, 'seg_a', 4, 4000, 'edited', 'Wave energy and drift explain it.', '[]')",
        [DOC],
    )
    .expect("history");
    let path = conn.path().expect("path").to_string();
    let project: csm::Id<csm::kinds::Project> = csm::Id::new();
    let mut p = FindProjection::new(
        storage::connect(std::path::Path::new(&path), PROJECT_DB_VERSION).expect("c"),
        project,
    );
    for id in [
        "clm_01a1cdcbf7cb7a478afc86e0dc7f7ca8",
        "cpt_01a1cdcbf7cb7a478afc86e0dc7f7caa",
        DOC,
        "seg_a",
        "msg_01a1cdcbf7cb7a478afc86e0dc7f7cad",
    ] {
        let d = csm::EventDelivery {
            stream: project.to_string(),
            sequence: 1,
            event: csm::EventEnvelope {
                event_id: csm::Id::new(),
                event_type: "x.changed".into(),
                schema_version: 1,
                occurred_at: 1,
                project_id: Some(project),
                record_id: Some(id.into()),
                revision: None,
                actor: csm::Actor::user(),
                correlation_id: "t".into(),
                causation_id: None,
                payload: json!({}),
            },
        };
        p.deliver(&d).expect("deliver");
    }
    p.flush().expect("flush");
    let followed = snapshot(&conn);
    assert!(followed[0].groups.iter().all(|g| g.kind != FindKind::Claim));
    assert!(followed[3].groups.iter().any(|g| g.kind == FindKind::Paper));
    assert!(followed[3].groups.iter().any(|g| g.kind == FindKind::Concept));
    find::rebuild(&mut conn).expect("rebuild");
    let rebuilt = snapshot(&conn);
    assert_eq!(followed, rebuilt);
    // Rebuilding twice gives the same answers again (a projection, not a record).
    find::rebuild(&mut conn).expect("rebuild");
    assert_eq!(snapshot(&conn), rebuilt);
}

// ---- benchmark --------------------------------------------------------------------------------

/// Pseudo-random words with a long-tailed (Zipf-like) frequency, as in real prose.
struct Words {
    seed: u64,
    vocab: Vec<String>,
}

impl Words {
    fn new() -> Words {
        let syll = [
            "ka", "ro", "mi", "te", "lu", "sa", "ne", "po", "di", "va", "gor", "lin", "tre", "bas", "quo",
            "fen",
        ];
        let mut vocab = Vec::new();
        for a in syll {
            for b in syll {
                for c in ["", "s", "tion", "al", "ing", "ed"] {
                    vocab.push(format!("{a}{b}{c}"));
                }
            }
        }
        for w in [
            "the", "of", "and", "in", "to", "erosion", "climate", "café", "sediment", "survey",
        ] {
            vocab.insert(0, w.to_string());
        }
        Words { seed: 42, vocab }
    }
    fn next(&mut self) -> &str {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let u = ((self.seed >> 11) as f64) / ((1u64 << 53) as f64);
        // Rank ~ n^u: rank 1 very common, the tail rare.
        let n = self.vocab.len() as f64;
        let i = (n.powf(u) - 1.0) as usize;
        &self.vocab[i.min(self.vocab.len() - 1)]
    }
    fn text(&mut self, words: usize) -> String {
        let mut s = String::with_capacity(words * 7);
        for k in 0..words {
            if k > 0 {
                s.push(if k % 17 == 0 { '.' } else { ' ' });
                if k % 17 == 0 {
                    s.push(' ');
                }
            }
            let w = self.next().to_string();
            s.push_str(&w);
        }
        s
    }
}

/// `sources` sources of `pages` pages each (one passage per page, ~`words` words), plus a
/// student's paper, notes, evidence and claims.
fn big_project(sources: usize, pages: usize, words: usize) -> (tempfile::TempDir, Connection) {
    let (d, mut conn) = empty_project();
    let mut w = Words::new();
    let tx = conn.transaction().expect("tx");
    for s in 0..sources {
        let id = format!("ast_{:032x}", s + 1);
        tx.execute(
            "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, revision, created_at, updated_at)
             VALUES (?1, ?2, 'application/pdf', 1, ?3, 'kept', 'extracted', 1, ?4, ?4)",
            params![id, format!("source {s}.pdf"), format!("{:064x}", s + 1), s as i64],
        )
        .expect("asset");
        let mut st = tx
            .prepare_cached("INSERT INTO asset_segments VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7)")
            .expect("prep");
        let mut offset = 0u32;
        for p in 0..pages {
            let text = w.text(words);
            let len = text.chars().count() as u32;
            st.execute(params![
                id,
                p as i64,
                text,
                p as i64 + 1,
                offset,
                offset + len,
                p as i64 + 1
            ])
            .expect("seg");
            offset += len + 2;
        }
        tx.execute(
            "INSERT INTO sources (id, kind, fields, field_states, asset_id, revision, created_at, updated_at)
             VALUES (?1, 'article', ?2, '{}', ?3, 1, 1, 1)",
            params![
                format!("src_{:032x}", s + 1),
                json!({"title": w.text(8)}).to_string(),
                id
            ],
        )
        .expect("source");
        for k in 0..10 {
            tx.execute(
                "INSERT INTO evidence (id, kind, text, asset_id, author, state, revision, created_at, updated_at)
                 VALUES (?1, 'quote', ?2, ?3, '{\"type\":\"user\"}', 'accepted', 1, 1, 1)",
                params![format!("evd_{:032x}", s * 10 + k + 1), w.text(30), id],
            )
            .expect("ev");
            tx.execute(
                "INSERT INTO source_notes (id, asset_id, page, text, revision, created_at, updated_at)
                 VALUES (?1, ?2, 1, ?3, 1, 1, 1)",
                params![format!("nte_{:032x}", s * 10 + k + 1), id, w.text(40)],
            )
            .expect("note");
        }
    }
    let content: Vec<serde_json::Value> = (0..400).map(|i| para(&format!("seg_{i}"), &w.text(60))).collect();
    tx.execute(
        "INSERT INTO documents (id, name, status, settings, body, words, revision, created_at, updated_at)
         VALUES (?1, 'Thesis', 'active', '{}', ?2, 24000, 1, 1, 1)",
        params![DOC, json!({"type": "doc", "content": content}).to_string()],
    )
    .expect("doc");
    for i in 0..500 {
        tx.execute(
            "INSERT INTO claims (id, text, kind, kind_basis, revision, created_at, updated_at)
             VALUES (?1, ?2, 'interpretation', 'declared', 1, 1, 1)",
            params![format!("clm_{:032x}", i + 1), w.text(20)],
        )
        .expect("claim");
    }
    tx.commit().expect("commit");
    (d, conn)
}

fn bench(sources: usize, pages: usize, words: usize, target_ms: u128) {
    let made = Instant::now();
    let (_d, mut conn) = big_project(sources, pages, words);
    let made = made.elapsed();
    let indexed = Instant::now();
    build(&mut conn);
    let indexed = indexed.elapsed();
    let queries = [
        "the",
        "erosion",
        "climate sediment",
        "\"of the\"",
        "kar",
        "gorlintion",
        "café survey",
        "basquo* fen",
        "zzzz",
    ];
    let mut worst = 0u128;
    let mut report = Vec::new();
    for text in queries {
        let mut times = Vec::new();
        let mut total = 0;
        for _ in 0..5 {
            let t = Instant::now();
            let r = find::find(&conn, &q(text)).expect("find");
            times.push(t.elapsed().as_micros());
            total = r.total;
        }
        times.sort();
        let median = times[2] / 1000;
        worst = worst.max(median);
        report.push(format!("{text:>16}: {median:>4} ms median, {total} matches"));
    }
    eprintln!(
        "find benchmark: {sources} sources × {pages} pages × {words} words (made in {made:?}, indexed in {indexed:?})\n{}",
        report.join("\n")
    );
    assert!(
        worst < target_ms,
        "slowest median {worst} ms, target {target_ms} ms"
    );
}

#[test]
fn benchmark_small_project_answers_quickly() {
    bench(20, 100, 250, 150);
}

/// The ADR-0064 target: 200 sources, 20,000 pages, every query under 150 ms. Slow to build
/// (≈ 5 million words), so run on demand:
/// `cargo test -p domain --test find -- --ignored --nocapture`.
#[test]
#[ignore]
fn benchmark_200_sources_20000_pages() {
    bench(200, 100, 250, 150);
}
