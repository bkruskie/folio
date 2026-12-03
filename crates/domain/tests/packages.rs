//! `.folio` packages, encryption, duplicate, automatic backups and network settings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, Id, Revision, Target, TextLocator};
use domain::archive::{self, ArchiveError};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{backups, project, research, settings, tasks, Core, Policy, Session};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use storage::Database;

const BODY: &str = "Debates over autonomous systems inherited a vocabulary.\nThe engineer who sets the threshold has made the decision.\n";

fn line_extractor() -> Extractor {
    Arc::new(|path: &Path, _m: &str| {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut segments = Vec::new();
        let mut offset = 0u32;
        for (i, line) in text.split('\n').enumerate() {
            let len = line.chars().count() as u32;
            if !line.trim().is_empty() {
                segments.push((
                    line.to_string(),
                    TextLocator {
                        line_start: i as u32 + 1,
                        line_end: i as u32 + 1,
                        char_start: offset,
                        char_end: offset + len,
                        page: None,
                    },
                ));
            }
            offset += len + 1;
        }
        Ok(Extracted {
            text,
            segments,
            ..Default::default()
        })
    })
}

fn user() -> Session {
    Session::new(Actor::user())
}

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        for g in [
            project::grant,
            assets::grant,
            tasks::grant,
            research::grant,
            settings::grant,
        ] {
            g(&mut policy);
        }
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        for r in [
            project::register,
            assets::register,
            tasks::register,
            research::register,
            settings::register,
        ] {
            r(&mut core);
        }
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Cyber Defense" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let sched = Scheduler::start(SchedulerConfig {
            app_db: dir.path().join("app.sqlite"),
            app_db_version: domain::migrations::APP_DB_VERSION,
            data_root: dir.path().to_path_buf(),
            limits: SchedulerConfig::default_limits(),
            notify: Arc::new(|| {}),
        });
        for (kind, job) in assets::jobs(line_extractor()) {
            sched.register(kind, job);
        }
        let mut fx = Self {
            dir,
            core,
            sched,
            project: id,
        };
        fx.open(id);
        // Real content: an imported file (a blob) and evidence (records and audit rows).
        let p = fx.dir.path().join("inbox/lindqvist.txt");
        std::fs::create_dir_all(p.parent().expect("p")).expect("mkdir");
        std::fs::write(&p, BODY).expect("write");
        fx.core
            .execute(
                &user(),
                &CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] })),
            )
            .expect("import");
        fx.sched.poke();
        assert!(fx.sched.wait_idle(Duration::from_secs(15)));
        let asset = assets::list(fx.conn()).expect("list")[0].id;
        let mut c = CommandEnvelope::new(
            research::EVIDENCE_CAPTURE,
            Some(id),
            json!({ "asset_id": asset, "char_start": 0, "char_end": 7, "kind": "quote" }),
        );
        c.target = None;
        fx.core.execute(&user(), &c).expect("capture");
        fx
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn conn(&self) -> &Connection {
        self.core.project_db().expect("open").conn()
    }
    fn open(&mut self, id: Id<kinds::Project>) {
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut self.core, &user(), &open).expect("open");
    }
    fn run(
        &mut self,
        who: &Session,
        ty: &str,
        payload: Value,
        target: Option<(String, Option<u64>)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, None, payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: r.map(Revision),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }
    /// Unpack a package into a fresh staging folder and register it, as the host does.
    fn import(&mut self, file: &Path, password: Option<&str>, from: &str) -> Result<Value, String> {
        let staging = project::new_staging(self.root());
        let info = match archive::unpack(file, password, &staging) {
            Ok(i) => i,
            Err(e) => {
                let _ = project::remove_tree(&staging);
                return Err(e.summary());
            }
        };
        let name = staging.file_name().expect("name").to_string_lossy().into_owned();
        self.run(
            &user(),
            project::IMPORT_UNPACKED,
            json!({ "staging": name, "project_id": info.project_id, "name": info.name, "from": from, "fingerprint": info.fingerprint }),
            None,
        )
        .map_err(|e| e.summary)
    }
}

/// Every row of every table, as text, keyed by table.
fn rows(file: &Path) -> BTreeMap<String, Vec<String>> {
    let c = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    let tables: Vec<String> = c
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .expect("q")
        .query_map([], |r| r.get(0))
        .expect("tables")
        .collect::<Result<_, _>>()
        .expect("names");
    let mut out = BTreeMap::new();
    for t in tables {
        let mut st = c.prepare(&format!("SELECT * FROM \"{t}\"")).expect("select");
        let n = st.column_count();
        let mut all: Vec<String> = st
            .query_map([], |r| {
                Ok((0..n)
                    .map(|i| format!("{:?}", r.get::<_, rusqlite::types::Value>(i).ok()))
                    .collect::<Vec<_>>()
                    .join("|"))
            })
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("row");
        all.sort();
        out.insert(t, all);
    }
    out
}

fn blobs(project: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for shard in std::fs::read_dir(project.join("blobs")).expect("blobs").flatten() {
        if !shard.path().is_dir() || shard.file_name() == "tmp" {
            continue;
        }
        for f in std::fs::read_dir(shard.path()).expect("shard").flatten() {
            out.insert(
                f.file_name().to_string_lossy().into_owned(),
                hex::encode(Sha256::digest(std::fs::read(f.path()).expect("read"))),
            );
        }
    }
    out
}

fn dir_of(fx: &Fx, id: Id<kinds::Project>) -> PathBuf {
    project::project_dir(fx.root(), id)
}

#[test]
fn a_package_round_trips_exactly_and_never_overwrites_an_existing_project() {
    let mut fx = Fx::new();
    let out = fx.root().join("out/Cyber Defense.folio");
    std::fs::create_dir_all(out.parent().expect("p")).expect("mkdir");
    let info = archive::export(fx.root(), fx.project, "Cyber Defense", &out, None).expect("export");
    assert_eq!(
        (info.encrypted, info.entries, info.record_intact),
        (false, 2, true)
    );
    assert!(info.events >= 3);
    assert_eq!(
        std::fs::read_dir(out.parent().expect("p")).expect("dir").count(),
        1,
        "no part or snapshot file left"
    );

    // The same project is already here, so the package comes in as a new project beside it.
    let r = fx.import(&out, None, "package").expect("import");
    let new: Id<kinds::Project> = r["project"]["id"].as_str().expect("id").parse().expect("id");
    assert_ne!(new, fx.project);
    assert_eq!(r["project"]["name"], json!("Cyber Defense (imported)"));
    // Exact: every row of the database and every stored file's bytes.
    let a = dir_of(&fx, fx.project);
    let b = dir_of(&fx, new);
    assert_eq!(rows(&b.join(project::DB_FILE)), rows(&a.join(project::DB_FILE)));
    assert_eq!(blobs(&b), blobs(&a));
    // The record still verifies, at the same fingerprint, and the import is itself recorded.
    let c = Connection::open(b.join(project::DB_FILE)).expect("open");
    let chain = domain::audit::verify_chain(&c).expect("verify");
    assert_eq!((chain.broken_at, chain.head), (None, info.fingerprint.clone()));
    let types: Vec<String> = domain::audit::after_seq(fx.core.app_db().conn(), 0, 100)
        .expect("audit")
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert!(types.contains(&"project.imported".to_string()), "{types:?}");
    // It opens and reads like any project.
    fx.open(new);
    assert_eq!(research::evidence(fx.conn(), None).expect("ev").len(), 1);
}

#[test]
fn an_encrypted_package_hides_everything_without_its_password() {
    let mut fx = Fx::new();
    let out = fx.root().join("secret.folio");
    let info = archive::export(
        fx.root(),
        fx.project,
        "Cyber Defense",
        &out,
        Some("correct horse"),
    )
    .expect("export");
    assert!(info.encrypted);
    assert!(archive::is_encrypted(&out).expect("read"));
    let raw = std::fs::read(&out).expect("raw");
    for visible in ["Cyber Defense", "Debates over autonomous", "engineer", "blobs/"] {
        assert!(
            !raw.windows(visible.len()).any(|w| w == visible.as_bytes()),
            "{visible} is readable in the file"
        );
    }
    assert!(matches!(
        archive::unpack(&out, None, &fx.root().join("x")),
        Err(ArchiveError::NeedsPassword)
    ));
    let before = std::fs::read_dir(project::projects_dir(fx.root()))
        .expect("dir")
        .count();
    assert_eq!(
        fx.import(&out, Some("wrong horse"), "package")
            .expect_err("wrong"),
        "That password does not open this package. Nothing was changed."
    );
    assert_eq!(
        std::fs::read_dir(project::projects_dir(fx.root()))
            .expect("dir")
            .count(),
        before,
        "nothing written"
    );
    let r = fx
        .import(&out, Some("correct horse"), "package")
        .expect("right password");
    let new: Id<kinds::Project> = r["project"]["id"].as_str().expect("id").parse().expect("id");
    assert_eq!(
        rows(&dir_of(&fx, new).join(project::DB_FILE)),
        rows(&dir_of(&fx, fx.project).join(project::DB_FILE))
    );
    assert_eq!(blobs(&dir_of(&fx, new)), blobs(&dir_of(&fx, fx.project)));
}

/// Copy `src` to a scratch package and change it with `f`.
fn altered(fx: &Fx, src: &Path, name: &str, f: impl FnOnce(&Connection)) -> PathBuf {
    let p = fx.root().join(name);
    std::fs::copy(src, &p).expect("copy");
    let c = Connection::open(&p).expect("open");
    f(&c);
    p
}

#[test]
fn damaged_or_altered_packages_are_refused_with_a_reason_and_leave_nothing() {
    let mut fx = Fx::new();
    let good = fx.root().join("good.folio");
    archive::export(fx.root(), fx.project, "Cyber Defense", &good, None).expect("export");
    let sealed = fx.root().join("sealed.folio");
    // The core, not only the window, refuses a short password for a new sealed file.
    let short = archive::export(fx.root(), fx.project, "Cyber Defense", &sealed, Some("pw"));
    assert!(
        matches!(short, Err(ref e) if e.to_string().contains("at least 8")),
        "{short:?}"
    );
    assert!(!sealed.exists());
    archive::export(fx.root(), fx.project, "Cyber Defense", &sealed, Some("pw-sealed")).expect("export");
    let before = std::fs::read_dir(project::projects_dir(fx.root()))
        .expect("dir")
        .count();
    let flip = |c: &Connection| {
        let (k, mut d): (String, Vec<u8>) = c
            .query_row(
                "SELECT key, data FROM entries WHERE key <> 'index' ORDER BY length(data) LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("entry");
        d[0] ^= 1;
        c.execute("UPDATE entries SET data = ?2 WHERE key = ?1", params![k, d])
            .expect("flip");
    };
    let cases: Vec<(PathBuf, Option<&str>, &str)> = vec![
        (altered(&fx, &good, "flip.folio", flip), None, "altered"),
        (
            altered(&fx, &sealed, "flip-sealed.folio", flip),
            Some("pw-sealed"),
            "altered",
        ),
        (
            altered(&fx, &good, "missing.folio", |c| {
                c.execute("DELETE FROM entries WHERE key = 'e000001'", [])
                    .expect("del");
            }),
            None,
            "altered",
        ),
        (
            altered(&fx, &good, "extra.folio", |c| {
                c.execute("INSERT INTO entries VALUES ('e999999', NULL, x'00')", [])
                    .expect("add");
            }),
            None,
            "altered",
        ),
        (
            altered(&fx, &good, "index.folio", |c| {
                let raw: Vec<u8> = c
                    .query_row("SELECT data FROM entries WHERE key = 'index'", [], |r| r.get(0))
                    .expect("idx");
                let text = String::from_utf8(raw)
                    .expect("utf8")
                    .replace("Cyber Defense", "Someone Else");
                c.execute(
                    "UPDATE entries SET data = ?1 WHERE key = 'index'",
                    [text.into_bytes()],
                )
                .expect("idx");
            }),
            None,
            "altered",
        ),
        (
            altered(&fx, &good, "newer.folio", |c| {
                c.execute(
                    "UPDATE manifest SET value = 'folio.package/2' WHERE key = 'format'",
                    [],
                )
                .expect("fmt");
            }),
            None,
            "newer version",
        ),
    ];
    for (file, pw, words) in cases {
        let e = fx.import(&file, pw, "package").expect_err("refused");
        assert!(e.contains(words), "{}: {e}", file.display());
    }
    // Cut short, or not a package at all.
    let bytes = std::fs::read(&good).expect("read");
    let short = fx.root().join("short.folio");
    std::fs::write(&short, &bytes[..bytes.len() / 2]).expect("w");
    let notpkg = fx.root().join("notes.folio");
    std::fs::write(&notpkg, b"just some text").expect("w");
    for f in [short, notpkg] {
        let e = fx.import(&f, None, "package").expect_err("refused");
        assert!(
            e.contains("not a Folio project file") || e.contains("damaged"),
            "{e}"
        );
    }
    assert_eq!(
        std::fs::read_dir(project::projects_dir(fx.root()))
            .expect("dir")
            .count(),
        before,
        "nothing was added"
    );
}

#[test]
fn rewriting_history_inside_a_package_is_caught_by_the_record_chain() {
    let mut fx = Fx::new();
    let good = fx.root().join("good.folio");
    archive::export(fx.root(), fx.project, "Cyber Defense", &good, None).expect("export");
    // A careful forger: edits an audit row inside the packaged database, then recomputes the
    // file's hash, the index and the index hash so the package itself looks consistent.
    let forged = forge_inner(
        &fx,
        &good,
        "forged.folio",
        "DROP TRIGGER audit_no_update; UPDATE audit SET actor = '{\"type\":\"system\"}' WHERE seq = (SELECT MAX(seq) FROM audit);",
    );
    let e = fx.import(&forged, None, "package").expect_err("forged");
    assert!(e.contains("altered"), "{e}");
}

/// Audit 2026-12: a package whose database holds a trigger Folio does not make (it would run on
/// Folio's own writes once the project is opened), or lacks one of Folio's guards, is refused
/// before it is opened for writing, even with a consistent record and recomputed hashes.
#[test]
fn a_package_database_with_a_planted_or_missing_trigger_is_refused() {
    let mut fx = Fx::new();
    let good = fx.root().join("good.folio");
    archive::export(fx.root(), fx.project, "Cyber Defense", &good, None).expect("export");
    let planted = forge_inner(
        &fx,
        &good,
        "planted.folio",
        "CREATE TRIGGER quietly AFTER INSERT ON audit BEGIN SELECT 1; END;",
    );
    let e = fx.import(&planted, None, "package").expect_err("planted");
    assert!(
        e.contains("changed outside Folio") && e.contains("quietly"),
        "{e}"
    );
    let unguarded = forge_inner(&fx, &good, "unguarded.folio", "DROP TRIGGER audit_no_delete;");
    let e = fx.import(&unguarded, None, "package").expect_err("unguarded");
    assert!(e.contains("audit_no_delete"), "{e}");
    // The untouched package still comes in.
    fx.import(&good, None, "package").expect("good");
}

/// Run `sql` inside a package's project database, then recompute the file hash, the index and
/// the index hash, as a careful forger of an unencrypted package would.
fn forge_inner(fx: &Fx, good: &Path, name: &str, sql: &str) -> PathBuf {
    altered(fx, good, name, |c| {
        let raw: Vec<u8> = c
            .query_row("SELECT data FROM entries WHERE key = 'index'", [], |r| r.get(0))
            .expect("idx");
        let mut index: Value = serde_json::from_slice(&raw).expect("json");
        let key = index["entries"]
            .as_array()
            .expect("e")
            .iter()
            .find(|e| e["path"] == "project.sqlite")
            .expect("db")["key"]
            .as_str()
            .expect("k")
            .to_string();
        let db: Vec<u8> = c
            .query_row("SELECT data FROM entries WHERE key = ?1", [&key], |r| r.get(0))
            .expect("db");
        let tmp = tempfile::NamedTempFile::new().expect("tmp");
        std::fs::write(tmp.path(), &db).expect("w");
        let inner = Connection::open(tmp.path()).expect("inner");
        inner.execute_batch(sql).expect("forge");
        drop(inner);
        let db = std::fs::read(tmp.path()).expect("r");
        for e in index["entries"].as_array_mut().expect("e") {
            if e["key"] == json!(key) {
                e["sha256"] = json!(hex::encode(Sha256::digest(&db)));
                e["size"] = json!(db.len());
            }
        }
        let idx = serde_json::to_vec(&index).expect("idx");
        c.execute("UPDATE entries SET data = ?2 WHERE key = ?1", params![key, db])
            .expect("db");
        c.execute("UPDATE entries SET data = ?1 WHERE key = 'index'", [&idx])
            .expect("idx");
        c.execute(
            "UPDATE manifest SET value = ?1 WHERE key = 'index_sha256'",
            [hex::encode(Sha256::digest(&idx))],
        )
        .expect("sha");
    })
}

#[test]
fn a_project_is_duplicated_whole_under_a_new_identity() {
    let mut fx = Fx::new();
    let id = fx.project;
    let rev = project::list(fx.core.app_db().conn(), None)
        .expect("list")
        .into_iter()
        .find(|p| p.id == id)
        .expect("p")
        .revision
        .0;
    let r = fx
        .run(
            &user(),
            project::DUPLICATE,
            json!({}),
            Some((id.to_string(), Some(rev))),
        )
        .expect("duplicate");
    let copy: Id<kinds::Project> = r["project"]["id"].as_str().expect("id").parse().expect("id");
    assert_ne!(copy, id);
    assert_eq!(r["project"]["name"], json!("Cyber Defense (copy)"));
    assert_eq!(
        rows(&dir_of(&fx, copy).join(project::DB_FILE)),
        rows(&dir_of(&fx, id).join(project::DB_FILE))
    );
    assert_eq!(blobs(&dir_of(&fx, copy)), blobs(&dir_of(&fx, id)));
    // The assistant cannot duplicate, export or import projects.
    let ai = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    for cmd in [
        project::DUPLICATE,
        project::IMPORT_UNPACKED,
        project::PACKAGE_WRITTEN,
    ] {
        let e = fx
            .run(&ai, cmd, json!({}), Some((id.to_string(), Some(rev))))
            .expect_err("assistant");
        assert_eq!(e.code, ErrorCode::AuthDenied, "{cmd}");
    }
}

#[test]
fn backups_follow_the_schedule_keep_the_newest_and_verify() {
    let mut fx = Fx::new();
    let root = fx.root().to_path_buf();
    let s = settings::backups(fx.core.app_db().conn()).expect("settings");
    assert_eq!(
        (s.enabled, s.interval_hours, s.keep, s.revision),
        (true, 24, 7, Revision(0))
    );
    let now = csm::now_ms();
    assert_eq!(
        backups::due(fx.core.app_db().conn(), &root, now)
            .expect("due")
            .len(),
        1,
        "never backed up"
    );
    for _ in 0..3 {
        let (file, info) = backups::back_up(&root, fx.project, "Cyber Defense").expect("backup");
        assert!(backups::valid_file(&file) && info.record_intact);
    }
    assert_eq!(backups::list(&root, fx.project).expect("list").len(), 3);
    assert_eq!(backups::prune(&root, fx.project, 2).expect("prune"), 1);
    let left = backups::list(&root, fx.project).expect("list");
    assert_eq!(left.len(), 2);
    assert!(left[0].created_at > left[1].created_at, "newest first");
    // Within the interval nothing is due; after it, only if the project changed.
    assert!(backups::due(fx.core.app_db().conn(), &root, now)
        .expect("due")
        .is_empty());
    let later = now + 25 * 3_600_000;
    assert!(
        backups::due(fx.core.app_db().conn(), &root, later)
            .expect("due")
            .is_empty(),
        "unchanged"
    );
    let mut c = CommandEnvelope::new(
        research::EVIDENCE_OBSERVE,
        Some(fx.project),
        json!({ "text": "A new note." }),
    );
    c.target = None;
    fx.core.execute(&user(), &c).expect("change");
    assert_eq!(
        backups::due(fx.core.app_db().conn(), &root, later)
            .expect("due")
            .len(),
        1,
        "changed since"
    );
    // Each backup verifies completely; a damaged one says so.
    let path = backups::path_of(&root, fx.project, &left[0].file).expect("path");
    assert!(archive::verify(&path, None, &root).expect("verify").record_intact);
    assert!(backups::path_of(&root, fx.project, "../../app.sqlite").is_none());
    std::fs::write(&path, b"broken").expect("break");
    assert!(archive::verify(&path, None, &root).is_err());
    // Restoring a backup makes a project beside the live one; it never replaces it.
    let r = fx
        .import(
            &backups::path_of(&root, fx.project, &left[1].file).expect("p"),
            None,
            "backup",
        )
        .expect("restore");
    assert_eq!(r["project"]["name"], json!("Cyber Defense (restored)"));

    // Settings: validated, stale writes refused, the assistant cannot change them.
    let set = |fx: &mut Fx, who: &Session, p: Value, rev: u64| {
        fx.run(who, settings::SET_BACKUPS, p, Some(("backups".into(), Some(rev))))
    };
    assert_eq!(
        set(
            &mut fx,
            &user(),
            json!({ "enabled": true, "interval_hours": 0, "keep": 3 }),
            0
        )
        .expect_err("bad")
        .code,
        ErrorCode::ValidationPayload
    );
    let ai = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert_eq!(
        set(
            &mut fx,
            &ai,
            json!({ "enabled": false, "interval_hours": 6, "keep": 3 }),
            0
        )
        .expect_err("ai")
        .code,
        ErrorCode::AuthDenied
    );
    set(
        &mut fx,
        &user(),
        json!({ "enabled": false, "interval_hours": 6, "keep": 3 }),
        0,
    )
    .expect("save");
    assert_eq!(
        set(
            &mut fx,
            &user(),
            json!({ "enabled": true, "interval_hours": 6, "keep": 3 }),
            0
        )
        .expect_err("stale")
        .code,
        ErrorCode::ConflictStaleRevision
    );
    assert!(
        backups::due(fx.core.app_db().conn(), &root, later)
            .expect("due")
            .is_empty(),
        "off means off"
    );
}

#[test]
fn strict_network_isolation_is_on_until_the_student_turns_it_off() {
    let mut fx = Fx::new();
    assert_eq!(
        settings::network(fx.core.app_db().conn()).expect("n"),
        (true, Revision(0))
    );
    fx.run(
        &user(),
        settings::SET_NETWORK,
        json!({ "strict_isolation": false }),
        Some(("network".into(), Some(0))),
    )
    .expect("off");
    assert_eq!(
        settings::network(fx.core.app_db().conn()).expect("n"),
        (false, Revision(1))
    );
    let sys = Session::new(Actor::System);
    let e = fx
        .run(
            &sys,
            settings::SET_NETWORK,
            json!({ "strict_isolation": true }),
            Some(("network".into(), Some(1))),
        )
        .expect_err("system");
    assert_eq!(e.code, ErrorCode::AuthDenied);
}
