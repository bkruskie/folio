//! Acceptance tests for T3.2 (assets + state machine) and T3.3 (import pipeline).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, ExtractionState, Id, Retention, TaskState, TextLocator};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{project, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

const APP_VERSION: u32 = domain::migrations::APP_DB_VERSION;

/// Test extractor: one segment per line, with exact locators.
fn line_extractor() -> Extractor {
    Arc::new(|path: &Path, _media: &str| {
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

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

impl Fx {
    fn new(extractor: Extractor) -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        assets::grant(&mut policy);
        tasks::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Sources" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(csm::Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        let sched = Scheduler::start(SchedulerConfig {
            app_db: dir.path().join("app.sqlite"),
            app_db_version: APP_VERSION,
            data_root: dir.path().to_path_buf(),
            limits: SchedulerConfig::default_limits(),
            notify: Arc::new(|| {}),
        });
        for (kind, job) in assets::jobs(extractor) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
        }
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, bytes).expect("write");
        p
    }
    fn import(&mut self, paths: &[&Path]) -> Result<Value, csm::ErrorEnvelope> {
        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": list }));
        let r = self.core.execute(&user(), &c).map(|o| o.result);
        self.sched.poke();
        r
    }
    fn settle(&self) {
        assert!(
            self.sched.wait_idle(Duration::from_secs(15)),
            "background work finished"
        );
        if std::env::var("BP_DEBUG").is_ok() {
            eprintln!(
                "DEBUG {:?}",
                self.tasks()
                    .iter()
                    .map(|t| (&t.kind, t.state, &t.error))
                    .collect::<Vec<_>>()
            );
        }
    }
    fn assets(&self) -> Vec<csm::AssetSummary> {
        assets::list(self.core.project_db().expect("open").conn()).expect("list")
    }
    fn tasks(&self) -> Vec<csm::TaskSummary> {
        tasks::list(self.core.app_db().conn(), Some(self.project), 100).expect("tasks")
    }
    fn blob_count(&self) -> usize {
        let blobs = domain::project::project_dir(self.dir.path(), self.project).join("blobs");
        std::fs::read_dir(&blobs)
            .expect("blobs")
            .flatten()
            .filter(|e| e.file_name() != "tmp")
            .map(|e| std::fs::read_dir(e.path()).map(|d| d.count()).unwrap_or(0))
            .sum()
    }
}

fn user() -> Session {
    Session::new(Actor::user())
}

#[test]
fn a_text_file_is_imported_with_byte_progress_then_extracted_with_exact_locators() {
    let mut fx = Fx::new(line_extractor());
    let body = "First line\n\nSecond line, with ünïcode ✓\nThird".repeat(20_000); // ~1 MB
    let path = fx.file("notes.txt", body.as_bytes());
    fx.import(&[&path]).expect("queued");
    fx.settle();

    let a = &fx.assets()[0];
    assert_eq!(
        (a.name.as_str(), a.media_type.as_str(), a.size),
        ("notes.txt", "text/plain", body.len() as u64)
    );
    assert_eq!(
        (a.retention, a.extraction),
        (Retention::Kept, ExtractionState::Extracted)
    );

    // Progress counted real bytes: the import task ended at exactly the file size.
    let import = fx
        .tasks()
        .into_iter()
        .find(|t| t.kind == "asset.import")
        .expect("import task");
    assert_eq!(import.state, TaskState::Succeeded);
    assert_eq!(
        (import.progress_done, import.progress_total),
        (Some(body.len() as u64), Some(body.len() as u64))
    );

    // Every locator slices back to exactly its segment's text.
    let t = assets::text(fx.core.project_db().expect("open").conn(), a.id)
        .expect("text")
        .expect("asset");
    assert_eq!(t.text, body);
    let chars: Vec<char> = t.text.chars().collect();
    assert!(!t.segments.is_empty());
    for s in &t.segments {
        let slice: String = chars[s.locator.char_start as usize..s.locator.char_end as usize]
            .iter()
            .collect();
        assert_eq!(slice, s.text);
    }
}

#[test]
fn a_duplicate_file_is_linked_to_the_existing_source_not_copied() {
    let mut fx = Fx::new(line_extractor());
    let a = fx.file("a.md", b"# Same content");
    let b = fx.file("renamed copy.md", b"# Same content");
    fx.import(&[&a]).expect("first");
    fx.settle();
    fx.import(&[&b]).expect("second");
    fx.settle();
    assert_eq!(fx.assets().len(), 1, "one source");
    assert_eq!(fx.blob_count(), 1, "one stored copy");
    let dup = fx
        .tasks()
        .into_iter()
        .find(|t| t.label == "Import renamed copy.md")
        .expect("task");
    assert_eq!(dup.state, TaskState::Succeeded);
    let result: String = fx
        .core
        .app_db()
        .conn()
        .query_row(
            "SELECT result FROM tasks WHERE id = ?1",
            [dup.id.to_string()],
            |r| r.get(0),
        )
        .expect("result");
    let result: Value = serde_json::from_str(&result).expect("json");
    assert_eq!(result["duplicate"], json!(true));
    assert_eq!(result["asset_id"], json!(fx.assets()[0].id.to_string()));
}

#[test]
fn files_that_are_not_what_they_claim_are_refused_with_a_reason_and_leave_nothing() {
    let mut fx = Fx::new(line_extractor());
    let folder = fx.dir.path().join("inbox/a-folder.txt");
    std::fs::create_dir_all(&folder).expect("dir");
    let huge = fx.dir.path().join("inbox/huge.txt");
    std::fs::File::create(&huge)
        .expect("f")
        .set_len(assets::MAX_IMPORT_BYTES + 1)
        .expect("sparse");
    let cases: Vec<(PathBuf, &str)> = vec![
        (fx.file("tool.exe", b"MZ"), "cannot read this kind of file yet"),
        (fx.file("fake.pdf", b"not a pdf at all"), "not a PDF"),
        (fx.file("fake.png", b"not a picture at all"), "not a PNG picture"),
        (fx.file("short.jpg", &[0xFF, 0xD8]), "not a JPEG picture"),
        (
            fx.file("riff.webp", b"RIFF\0\0\0\0WAVEfmt "),
            "not a WebP picture",
        ),
        (
            fx.file("latin1.txt", &[0x63, 0x61, 0x66, 0xE9, 0x0A]),
            "not UTF-8",
        ),
        (folder, "not folders"),
        (huge, "larger than 256 MB"),
        (fx.dir.path().join("inbox/missing.md"), "could not be found"),
    ];
    let paths: Vec<&Path> = cases.iter().map(|(p, _)| p.as_path()).collect();
    fx.import(&paths).expect("queued");
    fx.settle();
    for (path, reason) in &cases {
        let name = path.file_name().expect("n").to_string_lossy();
        let t = fx
            .tasks()
            .into_iter()
            .find(|t| t.label == format!("Import {name}"))
            .expect("task");
        assert_eq!(t.state, TaskState::Failed, "{name}");
        assert!(
            t.error.as_deref().unwrap_or("").contains(reason),
            "{name}: {:?}",
            t.error
        );
    }
    assert!(fx.assets().is_empty());
    assert_eq!(fx.blob_count(), 0, "a refused file leaves no stored copy behind");
}

#[test]
fn the_import_request_itself_is_checked() {
    let mut fx = Fx::new(line_extractor());
    assert_eq!(
        fx.import(&[Path::new("relative/notes.txt")])
            .expect_err("relative")
            .code,
        ErrorCode::ValidationPayload
    );
    assert_eq!(
        fx.import(&[]).expect_err("empty").code,
        ErrorCode::ValidationPayload
    );
    let many: Vec<PathBuf> = (0..201).map(|i| fx.dir.path().join(format!("{i}.txt"))).collect();
    let refs: Vec<&Path> = many.iter().map(PathBuf::as_path).collect();
    assert_eq!(
        fx.import(&refs).expect_err("too many").code,
        ErrorCode::ValidationPayload
    );
    assert!(fx.tasks().is_empty(), "nothing was queued");
    // Agents cannot import.
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": ["/x.txt"] }));
    assert_eq!(
        fx.core.execute(&agent, &c).expect_err("denied").code,
        ErrorCode::AuthDenied
    );
}

#[test]
fn every_illegal_extraction_change_is_refused() {
    use ExtractionState::*;
    let all = [Pending, Running, Extracted, Failed, Unsupported];
    let mut fx = Fx::new(Arc::new(|_: &Path, _: &str| Err("held for the test".to_string())));
    let p = fx.file("x.md", b"hello");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let conn = fx.core.project_db().expect("open").conn();
    let id = fx.assets()[0].id;
    // Put the asset in each state directly, then try every change from it.
    for from in all {
        for to in all {
            conn.execute(
                "UPDATE assets SET extraction = ?1 WHERE id = ?2",
                [from.as_str(), &id.to_string()],
            )
            .expect("set");
            let before = assets::get(conn, id).expect("g").expect("a");
            let r = assets::set_extraction(conn, &Actor::System, "t", id, to, None);
            if from.can_become(to) {
                assert!(r.is_ok(), "{from:?} -> {to:?}");
            } else {
                assert!(r.is_err(), "{from:?} -> {to:?} must be refused");
                assert_eq!(assets::get(conn, id).expect("g").expect("a"), before);
            }
        }
    }
}

#[test]
fn failed_extraction_leaves_the_source_saved_and_says_why() {
    let mut fx = Fx::new(Arc::new(|_: &Path, _: &str| {
        Err("The extractor ran out of memory.".to_string())
    }));
    let p = fx.file("big.md", b"# Title\n\ntext");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let a = &fx.assets()[0];
    assert_eq!(a.retention, Retention::Kept, "the file itself is safe");
    assert_eq!(a.extraction, ExtractionState::Failed);
    assert_eq!(
        a.extraction_error.as_deref(),
        Some("The extractor ran out of memory.")
    );
}

#[test]
fn a_pdf_is_queued_for_extraction_like_any_other_source() {
    let mut fx = Fx::new(line_extractor());
    let p = fx.file("paper.pdf", b"%PDF-1.7\nstand-in text for the test extractor");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let a = &fx.assets()[0];
    assert_eq!(
        (a.media_type.as_str(), a.retention, a.extraction),
        ("application/pdf", Retention::Kept, ExtractionState::Extracted)
    );
    assert!(fx
        .tasks()
        .iter()
        .any(|t| t.kind == "asset.extract" && t.state == TaskState::Succeeded));
}

#[test]
fn pdfs_saved_before_pdf_support_are_extracted_when_the_project_opens() {
    let mut fx = Fx::new(line_extractor());
    let p = fx.file("old.pdf", b"%PDF-1.4\nolder import");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let conn = fx.core.project_db().expect("open").conn();
    let id = fx.assets()[0].id;
    // As M3 left them: saved, "text not available yet".
    conn.execute(
        "UPDATE assets SET extraction = 'unsupported' WHERE id = ?1",
        [id.to_string()],
    )
    .expect("set");
    conn.execute("DELETE FROM asset_segments WHERE asset_id = ?1", [id.to_string()])
        .expect("clear");
    assert_eq!(
        assets::resume(conn, fx.core.app_db().conn(), fx.project).expect("resume"),
        1
    );
    fx.sched.poke();
    fx.settle();
    assert_eq!(fx.assets()[0].extraction, ExtractionState::Extracted);
}

#[test]
fn a_changed_stored_file_is_detected_and_reported_as_missing() {
    let mut fx = Fx::new(Arc::new(|_: &Path, _: &str| Err("hold".into())));
    let p = fx.file("doc.md", b"original");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let a = fx.assets().remove(0);
    let blob = domain::project::project_dir(fx.dir.path(), fx.project)
        .join("blobs")
        .join(&a.sha256[..2])
        .join(&a.sha256);
    let mut perms = std::fs::metadata(&blob).expect("m").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&blob, perms).expect("chmod");
    std::fs::write(&blob, b"tampered").expect("tamper");
    let mut retry = CommandEnvelope::new(assets::EXTRACT, Some(fx.project), json!({}));
    retry.target = Some(csm::Target {
        record_id: a.id.to_string(),
        expected_revision: None,
    });
    fx.core.execute(&user(), &retry).expect("retry");
    let conn = fx.core.project_db().expect("open").conn();
    assets::resume(conn, fx.core.app_db().conn(), fx.project).expect("queue");
    fx.sched.poke();
    fx.settle();
    let a = fx.assets().remove(0);
    assert_eq!(a.retention, Retention::Missing);
    assert!(a
        .extraction_error
        .as_deref()
        .unwrap_or("")
        .contains("changed outside Folio"));
}

#[test]
fn interrupted_extraction_is_queued_again_when_the_project_opens() {
    let mut fx = Fx::new(line_extractor());
    let p = fx.file("later.txt", b"some text");
    fx.import(&[&p]).expect("q");
    fx.settle();
    let a = fx.assets().remove(0);
    assert_eq!(a.extraction, ExtractionState::Extracted);
    // Now pretend Folio stopped mid-extraction: state says running, no task is alive.
    let conn = fx.core.project_db().expect("open").conn();
    conn.execute(
        "UPDATE assets SET extraction = 'running' WHERE id = ?1",
        [a.id.to_string()],
    )
    .expect("set");
    let n = assets::resume(conn, fx.core.app_db().conn(), fx.project).expect("resume");
    assert_eq!(n, 1);
    fx.sched.poke();
    fx.settle();
    eprintln!(
        "DEBUG {:?}",
        fx.tasks()
            .iter()
            .map(|t| (&t.kind, t.state, &t.error))
            .collect::<Vec<_>>()
    );
    assert_eq!(fx.assets()[0].extraction, ExtractionState::Extracted);
}

#[test]
fn a_crash_mid_copy_leaves_no_partial_asset() {
    let dir = tempfile::tempdir().expect("tmp");
    let status = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args(["--exact", "copy_crash_child", "--nocapture", "--include-ignored"])
        .env("BP_COPY_CRASH_DIR", dir.path())
        .status()
        .expect("spawn");
    assert!(!status.success(), "the child was killed mid-copy");
    let project_id = std::fs::read_to_string(dir.path().join("project-id")).expect("id");
    let project_id: Id<kinds::Project> = project_id.parse().expect("id");
    let pdir = domain::project::project_dir(dir.path(), project_id);
    let conn = storage::connect(
        &pdir.join(domain::project::DB_FILE),
        domain::migrations::PROJECT_DB_VERSION,
    )
    .expect("conn");
    assert!(assets::list(&conn).expect("list").is_empty(), "no asset record");
    let stored: usize = std::fs::read_dir(pdir.join("blobs"))
        .expect("blobs")
        .flatten()
        .filter(|e| e.file_name() != "tmp")
        .count();
    assert_eq!(stored, 0, "no stored blob");
    let blobs = storage::BlobStore::open(&pdir.join("blobs")).expect("blobs");
    assert!(
        blobs.clean_tmp(Duration::ZERO) >= 1,
        "the abandoned temporary copy is cleaned up"
    );
}

/// Child half of the crash test: starts a large import and aborts part-way through the copy.
#[test]
#[ignore]
fn copy_crash_child() {
    let Some(dir) = std::env::var_os("BP_COPY_CRASH_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let db = Database::open(&dir.join("app.sqlite"), APP, &dir.join("backups")).expect("db");
    let mut policy = Policy::new();
    project::grant(&mut policy);
    assets::grant(&mut policy);
    let mut core = Core::new(db, policy).with_data_root(&dir);
    project::register(&mut core);
    assets::register(&mut core);
    let r = core
        .execute(
            &user(),
            &CommandEnvelope::new(project::CREATE, None, json!({ "name": "C" })),
        )
        .expect("c");
    let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
    std::fs::write(dir.join("project-id"), id.to_string()).expect("write id");
    let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
    open.target = Some(csm::Target {
        record_id: id.to_string(),
        expected_revision: None,
    });
    project::open(&mut core, &user(), &open).expect("open");
    let big = dir.join("big.txt");
    std::fs::write(&big, "x".repeat(200 * 1024 * 1024)).expect("big file");
    let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [big.to_string_lossy()] }));
    core.execute(&user(), &c).expect("queue");
    let sched = Scheduler::start(SchedulerConfig {
        app_db: dir.join("app.sqlite"),
        app_db_version: APP_VERSION,
        data_root: dir.clone(),
        limits: SchedulerConfig::default_limits(),
        notify: Arc::new(|| {}),
    });
    for (kind, job) in assets::jobs(line_extractor()) {
        sched.register(kind, job);
    }
    let conn = storage::connect(&dir.join("app.sqlite"), APP_VERSION).expect("conn");
    loop {
        let done: Option<i64> = conn
            .query_row(
                "SELECT progress_done FROM tasks WHERE kind = 'asset.import'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(None);
        if done.is_some_and(|d| d > 0 && d < 200 * 1024 * 1024) {
            std::process::abort(); // mid-copy
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn several_files_imported_at_once_all_arrive() {
    let mut fx = Fx::new(line_extractor());
    let paths: Vec<PathBuf> = (0..8)
        .map(|i| {
            fx.file(
                &format!("note-{i}.md"),
                format!("# Note {i}\n\nbody {i}").as_bytes(),
            )
        })
        .collect();
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    fx.import(&refs).expect("queued");
    fx.settle();
    let failed: Vec<_> = fx
        .tasks()
        .into_iter()
        .filter(|t| t.state != TaskState::Succeeded)
        .map(|t| (t.label, t.error))
        .collect();
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(fx.assets().len(), 8);
    assert!(fx
        .assets()
        .iter()
        .all(|a| a.extraction == ExtractionState::Extracted));
}

/// Threat table, "path traversal or symlink tricks": a link to a file elsewhere is refused, not
/// followed; nothing is copied from where it points. (Unix here; Windows reparse points are
/// refused by the same check, which CI cannot exercise without administrator rights.)
#[cfg(unix)]
#[test]
fn a_symlink_to_a_file_elsewhere_is_refused_not_followed() {
    let mut fx = Fx::new(line_extractor());
    let secret = fx.file("elsewhere/secret.txt", b"private notes that must not be imported");
    let link = fx.dir.path().join("looks-innocent.txt");
    std::os::unix::fs::symlink(&secret, &link).expect("symlink");
    fx.import(&[&link]).expect("queued");
    fx.settle();
    let t = fx
        .tasks()
        .into_iter()
        .find(|t| t.kind == assets::IMPORT_TASK)
        .expect("task");
    assert_eq!(t.state, csm::TaskState::Failed);
    assert!(
        t.error.as_deref().unwrap_or("").contains("link to another file"),
        "{:?}",
        t.error
    );
    assert!(fx.assets().is_empty(), "nothing was imported");
    assert_eq!(fx.blob_count(), 0, "no bytes were copied");
}
