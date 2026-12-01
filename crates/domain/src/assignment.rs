//! `assignment`: what the project is for, as the student wrote it — the assignment
//! instructions, the research question, the discipline, the required citation style and any
//! formatting notes (project information). The only writer of `assignment`.
//!
//! * Stored in the project's own database, so it travels with the `.folio` package.
//! * One row; every change replaces the whole set at the revision the student saw (a stale
//!   change is refused) and is audited (`assignment.changed`, with the whole new set).
//! * Empty stays empty. Nothing here is filled in by Folio or by the assistant.
//! * Used by: Review (reads the stored instructions unless the student types others for one
//!   question, which is recorded as an override) and `document.create` (a new paper starts in
//!   the required style).

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::document::{AssignmentDetails, AssignmentView, SetAssignment};
use csm::{DocumentStyle, ErrorCode, ErrorEnvelope};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const SET: &str = "assignment.set";

/// Longest instructions kept (Review sends them to the model as they are).
pub const MAX_INSTRUCTIONS: usize = 8_000;
const MAX_FIELD: usize = 1_000;
const MAX_FORMATTING: usize = 4_000;

/// Project-database migration: the project's assignment details (one row).
pub const ASSIGNMENT_V1: Migration = Migration {
    version: 19,
    name: "assignment_details",
    sql: "
        CREATE TABLE assignment (
            id                INTEGER PRIMARY KEY CHECK (id = 1),
            instructions      TEXT NOT NULL,
            research_question TEXT NOT NULL,
            discipline        TEXT NOT NULL,
            citation_style    TEXT,
            formatting        TEXT NOT NULL,
            revision          INTEGER NOT NULL CHECK (revision > 0),
            updated_at        INTEGER NOT NULL
        );
        CREATE TRIGGER assignment_kept BEFORE DELETE ON assignment
            BEGIN SELECT RAISE(ABORT, 'assignment details are changed, never deleted'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(SET, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: SET,
        scope: Scope::Project,
        handler: set,
    });
}

fn style_str(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 => "apa7",
        DocumentStyle::Mla9 => "mla9",
        DocumentStyle::Chicago17 => "chicago17",
        DocumentStyle::Ieee => "ieee",
    }
}

fn style_of(s: &str) -> Option<DocumentStyle> {
    serde_json::from_value(Value::String(s.to_string())).ok()
}

fn style_label(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 => "APA 7th edition",
        DocumentStyle::Mla9 => "MLA 9th edition",
        DocumentStyle::Chicago17 => "Chicago 17th edition",
        DocumentStyle::Ieee => "IEEE",
    }
}

/// The project's assignment details (empty, revision 0, when never set).
pub fn get(conn: &Connection) -> rusqlite::Result<AssignmentView> {
    let row = conn
        .query_row(
            "SELECT instructions, research_question, discipline, citation_style, formatting, revision, updated_at
             FROM assignment WHERE id = 1",
            [],
            |r| {
                let style: Option<String> = r.get(3)?;
                Ok(AssignmentView {
                    details: AssignmentDetails {
                        instructions: r.get(0)?,
                        research_question: r.get(1)?,
                        discipline: r.get(2)?,
                        citation_style: style.as_deref().and_then(style_of),
                        formatting: r.get(4)?,
                    },
                    revision: r.get(5)?,
                    updated_at: Some(r.get(6)?),
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or_default())
}

/// The style a new paper starts in: the required one, when the student gave it.
pub fn required_style(conn: &Connection) -> rusqlite::Result<Option<DocumentStyle>> {
    Ok(get(conn)?.details.citation_style)
}

/// What Review reads as "the assignment": the stored instructions with the research question,
/// discipline, required style and formatting notes the student gave, each on its own line.
/// None when nothing is stored.
pub fn review_text(d: &AssignmentDetails) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if !d.instructions.trim().is_empty() {
        parts.push(d.instructions.trim().to_string());
    }
    let mut add = |label: &str, v: &str| {
        if !v.trim().is_empty() {
            parts.push(format!("{label}: {}", v.trim()));
        }
    };
    add("Research question", &d.research_question);
    add("Discipline", &d.discipline);
    if let Some(s) = d.citation_style {
        add("Required citation style", style_label(s));
    }
    add("Formatting requirements", &d.formatting);
    let text = parts.join("\n");
    (!text.is_empty()).then(|| text.chars().take(MAX_INSTRUCTIONS).collect())
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "assignment write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save the assignment details. Nothing was changed.",
    )
}

fn clean(s: &str) -> String {
    s.trim().to_string()
}

fn set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetAssignment = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "Those assignment details were not understood."))?;
    let d = AssignmentDetails {
        instructions: clean(&p.details.instructions),
        research_question: clean(&p.details.research_question),
        discipline: clean(&p.details.discipline),
        citation_style: p.details.citation_style,
        formatting: clean(&p.details.formatting),
    };
    if d.instructions.chars().count() > MAX_INSTRUCTIONS {
        return Err(invalid(
            ctx,
            "The assignment instructions can be up to 8,000 characters.",
        ));
    }
    if d.formatting.chars().count() > MAX_FORMATTING {
        return Err(invalid(
            ctx,
            "The formatting notes can be up to 4,000 characters.",
        ));
    }
    if d.research_question.chars().count() > MAX_FIELD || d.discipline.chars().count() > MAX_FIELD {
        return Err(invalid(
            ctx,
            "The research question and discipline can be up to 1,000 characters each.",
        ));
    }
    let before = get(ctx.tx()).map_err(|e| storage(ctx, e))?;
    if before.revision != p.expected_revision {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The assignment details changed since you opened them. Nothing was changed; reopen them to see the latest.",
        ));
    }
    let revision = before.revision + 1;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO assignment (id, instructions, research_question, discipline, citation_style, formatting, revision, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET instructions = excluded.instructions,
                 research_question = excluded.research_question, discipline = excluded.discipline,
                 citation_style = excluded.citation_style, formatting = excluded.formatting,
                 revision = excluded.revision, updated_at = excluded.updated_at",
            params![
                d.instructions,
                d.research_question,
                d.discipline,
                d.citation_style.map(style_str),
                d.formatting,
                revision,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let view = get(ctx.tx()).map_err(|e| storage(ctx, e))?;
    let body = serde_json::to_value(&view).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let changed: Vec<&str> = [
        ("instructions", before.details.instructions != d.instructions),
        (
            "research_question",
            before.details.research_question != d.research_question,
        ),
        ("discipline", before.details.discipline != d.discipline),
        (
            "citation_style",
            before.details.citation_style != d.citation_style,
        ),
        ("formatting", before.details.formatting != d.formatting),
    ]
    .into_iter()
    .filter_map(|(k, c)| c.then_some(k))
    .collect();
    ctx.emit(
        "assignment.changed",
        Some("assignment".into()),
        Some(csm::Revision(revision)),
        json!({ "details": view.details, "revision": revision, "changed": changed }),
    );
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_text_lists_only_what_was_given() {
        assert_eq!(review_text(&AssignmentDetails::default()), None);
        let d = AssignmentDetails {
            instructions: "Write 1,500 words.".into(),
            research_question: "Who is to blame?".into(),
            discipline: String::new(),
            citation_style: Some(DocumentStyle::Apa7),
            formatting: String::new(),
        };
        assert_eq!(
            review_text(&d).as_deref(),
            Some("Write 1,500 words.\nResearch question: Who is to blame?\nRequired citation style: APA 7th edition")
        );
    }
}
