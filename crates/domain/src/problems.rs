//! Problems and fixes (ADR-0069): every refused hand-off, import or combination on this computer,
//! kept in the **app** database (never the project record: a refused file never became part of
//! the project), with the reason in plain words and one next step the window offers as a button.
//!
//! Recording is Folio's own act (`group.problem.record`, host-only), audited in the app record;
//! the student may mark one as dealt with (`group.problem.resolve`). Nothing is deleted.
//!
//! **Resolved when the fix works (ADR-0072).** When the step a problem suggested succeeds — the
//! copies are combined, the file opened as a separate copy, a hand-off received, the key
//! confirmed, the name written, the project passed on or the file imported — the host tells the
//! core at that moment (`group.problem.fixed`, Folio's own act, host-only): every open problem
//! that fix answers is resolved and says by what. No polling: only those successful actions
//! re-check the list.

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use csm::{kinds, ErrorCode, ErrorEnvelope, GroupProblem, Id, NextStep, ProblemFix, ProblemKind};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Record a refused attempt (Folio, host-only). Payload: [`NewProblem`].
pub const RECORD: &str = "group.problem.record";
/// Mark a problem as dealt with. Payload: `{ problem_id }`.
pub const RESOLVE: &str = "group.problem.resolve";
/// A suggested fix succeeded (Folio, host-only): resolve the open problems it answers.
/// Payload: [`Fixed`].
pub const FIXED: &str = "group.problem.fixed";

/// App migration (ADR-0072): which fix resolved a problem by itself.
pub const PROBLEMS_APP_V2: Migration = Migration {
    version: 18,
    name: "group_problems_fixed_by",
    sql: "ALTER TABLE group_problems ADD COLUMN fixed_by TEXT;",
};

/// The most problems kept (oldest dealt-with ones are no longer listed past this).
pub const LIST_MAX: usize = 200;

/// App migration: refused attempts on this computer.
pub const PROBLEMS_APP_V1: Migration = Migration {
    version: 16,
    name: "group_problems",
    sql: "
        CREATE TABLE group_problems (
            id           TEXT PRIMARY KEY,
            at           INTEGER NOT NULL,
            kind         TEXT NOT NULL,
            project_id   TEXT,
            project_name TEXT NOT NULL,
            file_name    TEXT NOT NULL,
            other_name   TEXT NOT NULL,
            reason       TEXT NOT NULL,
            next_step    TEXT NOT NULL,
            fingerprints TEXT NOT NULL,
            resolved_at  INTEGER
        );
        CREATE INDEX group_problems_at ON group_problems (at);
        CREATE TRIGGER group_problems_kept BEFORE DELETE ON group_problems
            BEGIN SELECT RAISE(ABORT, 'problems are kept'); END;
        CREATE TRIGGER group_problems_fixed BEFORE UPDATE OF id, at, kind, project_id, reason, next_step ON group_problems
            BEGIN SELECT RAISE(ABORT, 'a problem is kept as recorded'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(RECORD, &[ActorClass::System]);
    policy.grant(RESOLVE, &[ActorClass::User]);
    policy.grant(FIXED, &[ActorClass::System]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: RECORD,
        scope: Scope::App,
        handler: record,
    })
    .register(CommandSpec {
        command_type: RESOLVE,
        scope: Scope::App,
        handler: resolve,
    })
    .register(CommandSpec {
        command_type: FIXED,
        scope: Scope::App,
        handler: fixed,
    });
}

/// `group.problem.fixed` payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Fixed {
    pub fix: ProblemFix,
    /// The project the fix was in (ignored for a name written: that answers every project).
    #[serde(default)]
    pub project_id: Option<String>,
    /// The file imported (an import problem names no project, only its file).
    #[serde(default)]
    pub file_name: Option<String>,
}

/// Which open problems a successful fix answers: (kinds it applies to — empty: any — and the
/// next steps it carries out).
pub fn answers(fix: ProblemFix) -> (&'static [ProblemKind], &'static [NextStep]) {
    use NextStep as N;
    use ProblemKind as K;
    match fix {
        // Both are what a refused "both changed" file offered.
        ProblemFix::Combined | ProblemFix::OpenedSeparate => {
            (&[K::Receive, K::Combine], &[N::Combine, N::OpenSeparate])
        }
        ProblemFix::Received => (
            &[K::Receive],
            &[N::TryAgain, N::CompareFingerprints, N::AskStudent],
        ),
        ProblemFix::KeyConfirmed => (&[], &[N::AskConfirm, N::AskInstructor]),
        ProblemFix::NameWritten => (&[], &[N::WriteName]),
        ProblemFix::Passed => (&[K::Pass], &[N::TryAgain, N::WriteName]),
        ProblemFix::Imported => (&[K::Import], &[N::TryAgain]),
    }
}

fn fixed(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: Fixed = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The fix was incomplete."))?;
    let (kinds, steps) = answers(p.fix);
    let open: Vec<(String, String, String, Option<String>, String)> = ctx
        .tx()
        .prepare(
            "SELECT id, kind, next_step, project_id, file_name FROM group_problems WHERE resolved_at IS NULL ORDER BY at",
        )
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect()
        })
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the problems."))?;
    let now = csm::now_ms();
    let mut resolved = Vec::new();
    for (id, kind, next, project, file) in open {
        let kind_ok = kinds.is_empty() || kinds.iter().any(|k| word(k) == kind);
        let step_ok = steps.iter().any(|s| word(s) == next);
        let place_ok = match p.fix {
            ProblemFix::NameWritten => true,
            ProblemFix::Imported => project.is_none() && p.file_name.as_deref() == Some(file.as_str()),
            _ => project.is_some() && project == p.project_id,
        };
        if !(kind_ok && step_ok && place_ok) {
            continue;
        }
        ctx.tx()
            .execute(
                "UPDATE group_problems SET resolved_at = ?2, fixed_by = ?3 WHERE id = ?1 AND resolved_at IS NULL",
                params![id, now, word(&p.fix)],
            )
            .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save that."))?;
        ctx.emit(
            "group.problem.resolved",
            Some(id.clone()),
            None,
            json!({ "problem_id": id, "fixed_by": word(&p.fix) }),
        );
        resolved.push(id);
    }
    Ok(json!({ "resolved": resolved }))
}

/// `group.problem.record` payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewProblem {
    pub kind: ProblemKind,
    pub project_id: Option<String>,
    pub project_name: String,
    pub file_name: String,
    pub other_name: String,
    pub reason: String,
    pub next_step: NextStep,
    pub fingerprints: Vec<(String, String)>,
}

fn word<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn cut(s: &str, n: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(n)
        .collect()
}

fn record(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: NewProblem = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The problem was incomplete."))?;
    let id = Id::<kinds::Event>::new().to_string();
    let now = csm::now_ms();
    let fps: Vec<(String, String)> = p
        .fingerprints
        .iter()
        .take(8)
        .map(|(a, b)| (cut(a, 80), cut(b, 40)))
        .collect();
    ctx.tx()
        .execute(
            "INSERT INTO group_problems (id, at, kind, project_id, project_name, file_name, other_name, reason, next_step, fingerprints)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                now,
                word(&p.kind),
                p.project_id,
                cut(&p.project_name, 200),
                cut(&p.file_name, 200),
                cut(&p.other_name, 80),
                cut(&p.reason, 2_000),
                word(&p.next_step),
                serde_json::to_string(&fps).unwrap_or_else(|_| "[]".into()),
            ],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not keep the problem."))?;
    // The app record says that something was refused and what kind; the reason stays in the table.
    ctx.emit(
        "group.problem.recorded",
        Some(id.clone()),
        None,
        json!({ "problem_id": id, "kind": word(&p.kind), "next_step": word(&p.next_step), "project_id": p.project_id }),
    );
    Ok(json!({ "problem_id": id }))
}

fn resolve(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let id = payload["problem_id"]
        .as_str()
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Which problem?"))?
        .to_string();
    let n = ctx
        .tx()
        .execute(
            "UPDATE group_problems SET resolved_at = ?2 WHERE id = ?1 AND resolved_at IS NULL",
            params![id, csm::now_ms()],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save that."))?;
    if n == 0 {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That problem is not open on this computer.",
        ));
    }
    ctx.emit(
        "group.problem.resolved",
        Some(id.clone()),
        None,
        json!({ "problem_id": id }),
    );
    Ok(json!({ "problem_id": id }))
}

/// Problems on this computer, newest first (for one project, or all).
pub fn list(app: &Connection, project: Option<&str>) -> rusqlite::Result<Vec<GroupProblem>> {
    let mut st = app.prepare(
        "SELECT id, at, kind, project_id, project_name, file_name, other_name, reason, next_step, fingerprints, resolved_at,
                fixed_by
         FROM group_problems WHERE (?1 IS NULL OR project_id = ?1 OR project_id IS NULL)
         ORDER BY at DESC, id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![project, LIST_MAX as i64], |r| {
        let kind: String = r.get(2)?;
        let next: String = r.get(8)?;
        let fps: String = r.get(9)?;
        Ok(GroupProblem {
            id: r.get(0)?,
            at: r.get(1)?,
            kind: serde_json::from_value(Value::String(kind)).unwrap_or(ProblemKind::Receive),
            project_id: r.get(3)?,
            project_name: r.get(4)?,
            file_name: r.get(5)?,
            other_name: r.get(6)?,
            reason: r.get(7)?,
            next_step: serde_json::from_value(Value::String(next)).unwrap_or(NextStep::None),
            fingerprints: serde_json::from_str(&fps).unwrap_or_default(),
            resolved_at: r.get(10)?,
            fixed_by: r
                .get::<_, Option<String>>(11)?
                .and_then(|f| serde_json::from_value(Value::String(f)).ok()),
        })
    })?;
    rows.collect()
}

/// The next step for a refusal, from the core's own (fixed, English) reasons. Unknown reasons get
/// "try again" for files and nothing otherwise: the reason itself is always shown.
pub fn next_step_for(kind: ProblemKind, reason: &str) -> NextStep {
    let r = reason.to_lowercase();
    if r.contains("instructor") && (r.contains("pass") || r.contains("passed")) {
        return NextStep::AskStudent;
    }
    if r.contains("write your name") {
        return NextStep::WriteName;
    }
    if r.contains("different key")
        || r.contains("key listed for")
        || r.contains("not signed by their earlier key")
    {
        return NextStep::CompareFingerprints;
    }
    if r.contains("not confirmed") || r.contains("confirm your new key") {
        return if r.contains("instructor") {
            NextStep::AskInstructor
        } else {
            NextStep::AskConfirm
        };
    }
    if r.contains("you can combine") {
        return NextStep::Combine;
    }
    if r.contains("separate copy") {
        return NextStep::OpenSeparate;
    }
    if r.contains("were both changed") {
        return NextStep::Combine;
    }
    if r.contains("password") || r.contains("choose the file again") || r.contains("damaged") {
        return NextStep::TryAgain;
    }
    match kind {
        ProblemKind::Receive | ProblemKind::Import => NextStep::TryAgain,
        _ => NextStep::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_get_a_next_step() {
        use NextStep as N;
        use ProblemKind as K;
        assert_eq!(
            next_step_for(K::Receive, "Ben Okafor is signed in this file with a different key from the one this computer knows for them."),
            N::CompareFingerprints
        );
        assert_eq!(
            next_step_for(K::Receive, "Your copy and this file were both changed after they parted (they share the first 9 events), so taking it as it is would lose work. You can combine them"),
            N::Combine
        );
        assert_eq!(
            next_step_for(K::Receive, "Your copy and this file were both changed after they parted. Open it as a separate copy beside yours."),
            N::OpenSeparate
        );
        assert_eq!(
            next_step_for(K::Pass, "Dr. Reyes is the group's instructor. An instructor reviews, comments and confirms keys, but does not pass the project on"),
            N::AskStudent
        );
        assert_eq!(
            next_step_for(K::Pass, "Write your name in Members first"),
            N::WriteName
        );
        assert_eq!(next_step_for(K::Import, "Something odd"), N::TryAgain);
        assert_eq!(next_step_for(K::Key, "Something odd"), N::None);
    }
}
