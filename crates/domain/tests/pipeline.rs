//! Acceptance tests for T1.6 (command pipeline) and T1.7 (outbox dispatcher, core side).
//! Each negative test also proves "no side effect": no rows, no outbox events.

use std::collections::HashSet;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, EventDelivery, Id};
use domain::migrations::{CORE, PROJECT};
use domain::{ActorClass, CommandSpec, Core, HandlerCtx, Policy, Scope, Session, Subscriber};
use serde_json::{json, Value};
use storage::{Database, Migration};

/// Test-only app database: core tables plus the audit log the pipeline writes to.
const APP_DB: &[Migration] = &[CORE[0], domain::audit::migration(2)];

const NOTES: Migration = Migration {
    version: 3,
    name: "test_notes",
    sql: "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);",
};

fn create_note(ctx: &mut HandlerCtx<'_>, p: &Value) -> Result<Value, csm::ErrorEnvelope> {
    let body = p["body"]
        .as_str()
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "body required"))?;
    ctx.tx()
        .execute("INSERT INTO notes (body) VALUES (?1)", [body])
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "insert"))?;
    let id = ctx.tx().last_insert_rowid();
    ctx.emit("note.created", Some(id.to_string()), None, json!({"id": id}));
    Ok(json!({"id": id}))
}

fn create_then_fail(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, csm::ErrorEnvelope> {
    ctx.tx()
        .execute("INSERT INTO notes (body) VALUES ('partial')", [])
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "x"))?;
    ctx.emit("note.created", None, None, json!({}));
    Err(ctx.error(ErrorCode::ValidationPayload, "deliberate failure after a write"))
}

fn ping(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, csm::ErrorEnvelope> {
    ctx.emit("app.pinged", None, None, json!({}));
    Ok(json!("pong"))
}

struct Fixture {
    _dir: tempfile::TempDir,
    core: Core,
    project: Id<kinds::Project>,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = Database::open(
        &dir.path().join("app.sqlite"),
        APP_DB,
        &dir.path().join("backups"),
    )
    .expect("app db");
    let mut policy = Policy::new();
    policy
        .grant("note.create", &[ActorClass::User])
        .grant("note.fail", &[ActorClass::User])
        .grant("app.ping", &[ActorClass::User, ActorClass::System])
        .grant("project.delete", &[ActorClass::User]);
    let mut core = Core::new(app, policy);
    core.register(CommandSpec {
        command_type: "note.create",
        scope: Scope::Project,
        handler: create_note,
    })
    .register(CommandSpec {
        command_type: "note.fail",
        scope: Scope::Project,
        handler: create_then_fail,
    })
    .register(CommandSpec {
        command_type: "app.ping",
        scope: Scope::App,
        handler: ping,
    })
    .register(CommandSpec {
        command_type: "admin.reset",
        scope: Scope::App,
        handler: ping,
    });
    let project = Id::new();
    let migs = [PROJECT[0], PROJECT[1], NOTES];
    core.attach_project(
        project,
        &dir.path().join("p1/project.sqlite"),
        &migs,
        &dir.path().join("backups"),
    )
    .expect("attach");
    Fixture {
        _dir: dir,
        core,
        project,
    }
}

fn user() -> Session {
    Session::new(Actor::user())
}

fn counts(core: &Core) -> (i64, i64, i64) {
    let p = core.project_db().expect("project").conn();
    let notes = p
        .query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))
        .expect("notes");
    let pout = p
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
        .expect("outbox");
    let aout = core
        .app_db()
        .conn()
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
        .expect("app outbox");
    (notes, pout, aout)
}

fn note(f: &Fixture, body: &str) -> CommandEnvelope {
    CommandEnvelope::new("note.create", Some(f.project), json!({"body": body}))
}

#[test]
fn happy_path_writes_record_and_outbox_event_atomically() {
    let mut f = fixture();
    let out = f.core.execute(&user(), &note(&f, "hello")).expect("ok");
    assert_eq!(out.result, json!({"id": 1}));
    assert!(!out.replayed);
    assert_eq!(counts(&f.core), (1, 1, 0));
}

#[test]
fn unknown_command_and_wrong_contract_version_are_rejected_without_side_effects() {
    let mut f = fixture();
    let mut c = note(&f, "x");
    c.command_type = "note.delete_everything".into();
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("unknown").code,
        ErrorCode::ValidationUnknownCommand
    );
    let mut c = note(&f, "x");
    c.contract_version = "0.9".into();
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("version").code,
        ErrorCode::ValidationContractVersion
    );
    assert_eq!(counts(&f.core), (0, 0, 0));
}

#[test]
fn deny_by_default_and_the_assistant_cannot_use_user_only_commands() {
    let mut f = fixture();
    let admin = CommandEnvelope::new("admin.reset", None, json!({}));
    assert_eq!(
        f.core.execute(&user(), &admin).expect_err("no grant").code,
        ErrorCode::AuthDenied
    );
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert_eq!(
        f.core.execute(&agent, &note(&f, "x")).expect_err("agent").code,
        ErrorCode::AuthDenied
    );
    assert_eq!(counts(&f.core), (0, 0, 0));
}

#[test]
fn tampered_project_id_is_rejected_with_no_side_effect() {
    let mut f = fixture();
    let mut c = note(&f, "x");
    c.project_id = Some(Id::new());
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("scope").code,
        ErrorCode::AuthScopeMismatch
    );
    let mut c = note(&f, "x");
    c.project_id = None;
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("scope").code,
        ErrorCode::AuthScopeMismatch
    );
    let mut ping = CommandEnvelope::new("app.ping", Some(f.project), json!({}));
    assert_eq!(
        f.core.execute(&user(), &ping).expect_err("app scope").code,
        ErrorCode::AuthScopeMismatch
    );
    ping.project_id = None;
    f.core
        .execute(&user(), &ping)
        .expect("app command ok without project");
    assert_eq!(counts(&f.core), (0, 0, 1));
}

#[test]
fn idempotent_retry_replays_stored_result_once() {
    let mut f = fixture();
    let mut c = note(&f, "once");
    c.idempotency_key = Some("k-1".into());
    let first = f.core.execute(&user(), &c).expect("first");
    let mut retry = c.clone();
    retry.command_id = Id::new(); // a fresh envelope for the same intent
    retry.payload = json!({"body": "once"});
    let second = f.core.execute(&user(), &retry).expect("retry");
    assert_eq!(first.result, second.result);
    assert!(second.replayed);
    assert_eq!(counts(&f.core), (1, 1, 0), "one note, one event");
}

#[test]
fn same_key_different_payload_is_a_conflict() {
    let mut f = fixture();
    let mut c = note(&f, "a");
    c.idempotency_key = Some("k-2".into());
    f.core.execute(&user(), &c).expect("first");
    c.payload = json!({"body": "b"});
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("conflict").code,
        ErrorCode::ConflictIdempotency
    );
    assert_eq!(counts(&f.core), (1, 1, 0));
}

#[test]
fn handler_failure_rolls_back_writes_and_events() {
    let mut f = fixture();
    let c = CommandEnvelope::new("note.fail", Some(f.project), json!({}));
    let e = f.core.execute(&user(), &c).expect_err("fails");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert_eq!(e.correlation_id, c.correlation_id);
    assert_eq!(
        counts(&f.core),
        (0, 0, 0),
        "partial write and event were rolled back"
    );
}

#[test]
fn oversized_or_unprintable_request_identifiers_are_rejected() {
    let mut f = fixture();
    let mut c = note(&f, "x");
    c.correlation_id = "x".repeat(129);
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("long").code,
        ErrorCode::ValidationPayload
    );
    let mut c = note(&f, "x");
    c.idempotency_key = Some("line\nbreak".into());
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("ctrl").code,
        ErrorCode::ValidationPayload
    );
    let mut c = note(&f, "x");
    c.correlation_id = String::new();
    assert_eq!(
        f.core.execute(&user(), &c).expect_err("empty").code,
        ErrorCode::ValidationPayload
    );
    assert_eq!(counts(&f.core), (0, 0, 0));
}

#[test]
fn missing_project_is_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = Database::open(&dir.path().join("app.sqlite"), APP_DB, &dir.path().join("b")).expect("app");
    let mut policy = Policy::new();
    policy.grant("note.create", &[ActorClass::User]);
    let mut core = Core::new(app, policy);
    core.register(CommandSpec {
        command_type: "note.create",
        scope: Scope::Project,
        handler: create_note,
    });
    let c = CommandEnvelope::new("note.create", Some(Id::new()), json!({"body": "x"}));
    assert_eq!(
        core.execute(&user(), &c).expect_err("none open").code,
        ErrorCode::NotFoundProject
    );
}

/// A subscriber that records deliveries and deduplicates by event ID, as consumers must.
#[derive(Default)]
struct Recorder {
    seen: HashSet<String>,
    unique: Vec<(String, u64)>,
    duplicates: usize,
    refuse_next: bool,
}
impl Subscriber for Recorder {
    fn deliver(&mut self, d: &EventDelivery) -> Result<(), String> {
        if self.refuse_next {
            self.refuse_next = false;
            return Err("busy".into());
        }
        if self.seen.insert(d.event.event_id.to_string()) {
            self.unique.push((d.stream.clone(), d.sequence));
        } else {
            self.duplicates += 1;
        }
        Ok(())
    }
}

#[test]
fn dispatcher_delivers_in_order_once_and_redelivers_after_interruption() {
    let mut f = fixture();
    for b in ["one", "two", "three"] {
        f.core.execute(&user(), &note(&f, b)).expect("note");
    }
    let mut r = Recorder::default();
    assert_eq!(f.core.dispatch(&mut [&mut r]).expect("dispatch"), 3);
    let seqs: Vec<u64> = r.unique.iter().map(|(_, s)| *s).collect();
    assert_eq!(seqs, vec![1, 2, 3]);
    assert_eq!(
        f.core.dispatch(&mut [&mut r]).expect("again"),
        0,
        "nothing left to deliver"
    );

    // Simulate a crash after delivery but before marking: the event comes again,
    // and the deduplicating subscriber ignores it.
    f.core
        .project_db()
        .expect("p")
        .conn()
        .execute("UPDATE outbox SET delivered_at = NULL WHERE sequence = 3", [])
        .expect("reset");
    assert_eq!(f.core.dispatch(&mut [&mut r]).expect("redeliver"), 1);
    assert_eq!(r.duplicates, 1);
    assert_eq!(r.unique.len(), 3);
}

#[test]
fn refused_delivery_stays_pending_and_is_retried_in_order() {
    let mut f = fixture();
    f.core.execute(&user(), &note(&f, "a")).expect("a");
    f.core.execute(&user(), &note(&f, "b")).expect("b");
    let mut r = Recorder {
        refuse_next: true,
        ..Default::default()
    };
    assert_eq!(f.core.dispatch(&mut [&mut r]).expect("first pass"), 0);
    assert_eq!(f.core.dispatch(&mut [&mut r]).expect("second pass"), 2);
    assert_eq!(r.unique.iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![1, 2]);
}

/// Counts deliveries and end-of-pass flushes; can fail its next flush.
#[derive(Default)]
struct Batcher {
    delivered: usize,
    flushes: usize,
    fail_flush: bool,
}
impl Subscriber for Batcher {
    fn deliver(&mut self, _d: &EventDelivery) -> Result<(), String> {
        self.delivered += 1;
        Ok(())
    }
    fn flush(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.fail_flush) {
            return Err("disk full".into());
        }
        self.flushes += 1;
        Ok(())
    }
}

#[test]
fn a_pass_ends_with_one_flush_and_a_failed_flush_leaves_the_pass_to_retry() {
    let mut f = fixture();
    for b in ["one", "two", "three"] {
        f.core.execute(&user(), &note(&f, b)).expect("note");
    }
    // A failed flush: nothing is marked delivered, so the next pass sees all three again.
    let mut b = Batcher {
        fail_flush: true,
        ..Default::default()
    };
    assert_eq!(f.core.dispatch(&mut [&mut b]).expect("pass"), 0);
    assert_eq!((b.delivered, b.flushes), (3, 0));
    // Three events, one flush (an expensive rebuild runs once, not three times).
    assert_eq!(f.core.dispatch(&mut [&mut b]).expect("pass"), 3);
    assert_eq!((b.delivered, b.flushes), (6, 1));
    // Nothing pending: no flush either.
    assert_eq!(f.core.dispatch(&mut [&mut b]).expect("pass"), 0);
    assert_eq!(b.flushes, 1);
}

#[test]
fn events_carry_actor_correlation_and_causation() {
    let mut f = fixture();
    let c = note(&f, "trace me");
    f.core.execute(&user(), &c).expect("ok");
    let json: String = f
        .core
        .project_db()
        .expect("p")
        .conn()
        .query_row("SELECT envelope FROM outbox", [], |r| r.get(0))
        .expect("row");
    let ev: csm::EventEnvelope = serde_json::from_str(&json).expect("event");
    assert_eq!(ev.actor, Actor::user());
    assert_eq!(ev.correlation_id, c.correlation_id);
    assert_eq!(ev.causation_id, Some(c.command_id.to_string()));
    assert_eq!(ev.project_id, Some(f.project));
    assert!(
        !json.contains("trace me"),
        "event payload must not copy record text"
    );
}
