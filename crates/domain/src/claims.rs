//! `claims` domain module: what the paper asserts, what kind of statement each claim is, and
//! what bears on it. The only writer of `claims` and `claim_links`.
//!
//! Two questions are kept apart for every claim and link (ADR-0026):
//! * **What is it?** The claim's kind (quotation … hypothesis, argument) is the student's call. The
//!   assistant may suggest a kind; a suggestion stays a suggestion until the student confirms it.
//! * **How does Folio know?** `observed` (Folio saw it: a quotation found word for word),
//!   `declared` (the student said so or accepted it) or `suggested` (the assistant proposed it
//!   and nobody has confirmed it). Nothing suggested is ever reported as fact.
//!
//! A claim's standing is computed from its accepted links each time it is read, by the rules in
//! [`standing`]. A challenge never lowers or hides a claim: it makes it *contested*, and the
//! challenge is listed beside it.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use csm::{
    kinds, Basis, ClaimKind, ClaimLinkView, ClaimRelation, ClaimStanding, ClaimView, CreateClaim, DecideLink,
    ErrorCode, ErrorEnvelope, EvidenceKind, EvidenceState, Id, LinkClaim, LinkTarget, QuoteCheck, Revision,
    SetKind, SuggestKind, WithdrawLink, WithdrawnLinkView,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const CREATE: &str = "claim.create";
pub const SET_KIND: &str = "claim.set_kind";
pub const SUGGEST_KIND: &str = "claim.suggest_kind";
pub const LINK: &str = "claim.link";
pub const PROPOSE_LINK: &str = "claim.propose_link";
pub const DECIDE_LINK: &str = "claim.decide_link";
pub const WITHDRAW: &str = "claim.withdraw";
pub const WITHDRAW_LINK: &str = "claim.withdraw_link";

const MAX_TEXT: usize = 4_000;

/// An evidence row as standing reads it: kind, quote check, source and file.
type EvidenceFacts = (String, Option<String>, Option<String>, Option<String>);
/// An evidence row as a new claim reads it: kind, text, quote check, source, file, state.
type EvidenceRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);
const MAX_REASON: usize = 2_000;
const MAX_EVIDENCE: usize = 50;

/// Project-database migration: claims and what bears on them.
pub const CLAIMS_V1: Migration = Migration {
    version: 8,
    name: "claims",
    sql: "
        CREATE TABLE claims (
            id             TEXT PRIMARY KEY,
            text           TEXT NOT NULL,
            kind           TEXT NOT NULL,
            kind_basis     TEXT NOT NULL CHECK (kind_basis IN ('declared','suggested')),
            suggested_kind TEXT,
            withdrawn      INTEGER NOT NULL DEFAULT 0 CHECK (withdrawn IN (0,1)),
            revision       INTEGER NOT NULL CHECK (revision > 0),
            created_at     INTEGER NOT NULL,
            updated_at     INTEGER NOT NULL
        );
        CREATE TABLE claim_links (
            id           TEXT PRIMARY KEY,
            claim_id     TEXT NOT NULL REFERENCES claims (id),
            relation     TEXT NOT NULL CHECK (relation IN ('supports','challenges','qualifies','rests_on')),
            target_type  TEXT NOT NULL CHECK (target_type IN ('evidence','claim')),
            target_id    TEXT NOT NULL,
            basis        TEXT NOT NULL CHECK (basis IN ('declared','suggested')),
            suggested_by TEXT,
            state        TEXT NOT NULL CHECK (state IN ('proposed','accepted','rejected')),
            reason       TEXT,
            created_at   INTEGER NOT NULL,
            updated_at   INTEGER NOT NULL,
            CHECK (state <> 'accepted' OR basis = 'declared'),
            CHECK (NOT (target_type = 'claim' AND target_id = claim_id))
        );
        CREATE INDEX claim_links_claim ON claim_links (claim_id);
        CREATE INDEX claim_links_target ON claim_links (target_type, target_id);
        CREATE TRIGGER claims_never_deleted BEFORE DELETE ON claims
            BEGIN SELECT RAISE(ABORT, 'claims are withdrawn, never deleted'); END;
        CREATE TRIGGER claim_links_never_deleted BEFORE DELETE ON claim_links
            BEGIN SELECT RAISE(ABORT, 'links are rejected, never deleted'); END;
        CREATE TRIGGER claim_links_fixed BEFORE UPDATE OF claim_id, relation, target_type, target_id, suggested_by
            ON claim_links BEGIN SELECT RAISE(ABORT, 'a link''s ends never change'); END;
    ",
};

/// Project-database migration: a link can be withdrawn, with a reason, and kept. Changing how
/// something bears on a claim is a withdrawal plus a new link (`replaced_by`); both stay.
pub const CLAIM_LINKS_V2: Migration = Migration {
    version: 25,
    name: "claim_link_withdrawal",
    sql: "
        ALTER TABLE claim_links ADD COLUMN withdrawn_at INTEGER;
        ALTER TABLE claim_links ADD COLUMN withdraw_reason TEXT;
        ALTER TABLE claim_links ADD COLUMN replaced_by TEXT;
        CREATE TRIGGER claim_links_withdrawn_stays BEFORE UPDATE ON claim_links
            WHEN OLD.withdrawn_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a withdrawn link stays as it was withdrawn'); END;
        CREATE TRIGGER claim_links_withdrawal_has_reason BEFORE UPDATE OF withdrawn_at ON claim_links
            WHEN NEW.withdrawn_at IS NOT NULL AND (NEW.withdraw_reason IS NULL OR length(trim(NEW.withdraw_reason)) = 0)
            BEGIN SELECT RAISE(ABORT, 'withdrawing a link needs a reason'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [CREATE, SET_KIND, LINK, DECIDE_LINK, WITHDRAW, WITHDRAW_LINK] {
        policy.grant(c, &[ActorClass::User]);
    }
    for c in [SUGGEST_KIND, PROPOSE_LINK] {
        policy.grant(c, &[ActorClass::Assistant]);
    }
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 8] = [
        (WITHDRAW_LINK, withdraw_link),
        (CREATE, create),
        (SET_KIND, set_kind),
        (SUGGEST_KIND, suggest_kind),
        (LINK, link),
        (PROPOSE_LINK, propose_link),
        (DECIDE_LINK, decide_link),
        (WITHDRAW, withdraw),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Reading and standing

fn word(k: ClaimKind) -> &'static str {
    match k {
        ClaimKind::Quotation => "quotation",
        ClaimKind::Paraphrase => "paraphrase",
        ClaimKind::Summary => "summary",
        ClaimKind::Statistic => "statistic",
        ClaimKind::Synthesis => "synthesis",
        ClaimKind::Interpretation => "interpretation",
        ClaimKind::Inference => "inference",
        ClaimKind::Assumption => "assumption",
        ClaimKind::Hypothesis => "hypothesis",
        ClaimKind::Argument => "argument",
        ClaimKind::Observation => "observation",
    }
}

fn basis_of(s: &str) -> Basis {
    if s == "declared" {
        Basis::Declared
    } else {
        Basis::Suggested
    }
}

/// A claim's live links and, apart, the ones the student withdrew.
fn links_of(
    conn: &Connection,
    claim: &str,
) -> rusqlite::Result<(Vec<ClaimLinkView>, Vec<WithdrawnLinkView>)> {
    let all = all_links_of(conn, claim)?;
    let mut live = Vec::new();
    let mut gone = Vec::new();
    for (l, w) in all {
        match w {
            None => live.push(l),
            Some((at, reason, replaced_by)) => gone.push(WithdrawnLinkView {
                link: l,
                withdraw_reason: reason,
                withdrawn_at: at,
                replaced_by,
            }),
        }
    }
    Ok((live, gone))
}

type Withdrawal = (i64, String, Option<Id<kinds::Relationship>>);

fn all_links_of(
    conn: &Connection,
    claim: &str,
) -> rusqlite::Result<Vec<(ClaimLinkView, Option<Withdrawal>)>> {
    let mut st = conn.prepare(
        "SELECT id, relation, target_type, target_id, basis, suggested_by, state, reason, created_at,
                withdrawn_at, withdraw_reason, replaced_by
         FROM claim_links WHERE claim_id = ?1 ORDER BY created_at, id",
    )?;
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let rows = st.query_map([claim], |r| {
        let id: String = r.get(0)?;
        let relation: String = r.get(1)?;
        let ty: String = r.get(2)?;
        let target: String = r.get(3)?;
        let basis: String = r.get(4)?;
        let by: Option<String> = r.get(5)?;
        let state: String = r.get(6)?;
        let target = if ty == "evidence" {
            LinkTarget::Evidence {
                id: target.parse().map_err(|e: csm::IdError| bad(3, e.to_string()))?,
            }
        } else {
            LinkTarget::Claim {
                id: target.parse().map_err(|e: csm::IdError| bad(3, e.to_string()))?,
            }
        };
        let view = ClaimLinkView {
            id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
            relation: ClaimRelation::parse(&relation).ok_or_else(|| bad(1, relation.clone()))?,
            target,
            basis: basis_of(&basis),
            suggested_by: by
                .map(|b| b.parse().map_err(|e: csm::IdError| bad(5, e.to_string())))
                .transpose()?,
            state: EvidenceState::parse(&state).ok_or_else(|| bad(6, state.clone()))?,
            reason: r.get(7)?,
            created_at: r.get(8)?,
        };
        let at: Option<i64> = r.get(9)?;
        let replaced: Option<String> = r.get(11)?;
        let w = match at {
            Some(at) => Some((
                at,
                r.get::<_, Option<String>>(10)?.unwrap_or_default(),
                replaced
                    .map(|x| x.parse().map_err(|e: csm::IdError| bad(11, e.to_string())))
                    .transpose()?,
            )),
            None => None,
        };
        Ok((view, w))
    })?;
    rows.collect()
}

/// Where a claim stands, by stated rules, from its accepted links.
pub fn standing(
    conn: &Connection,
    claim: &str,
    kind: ClaimKind,
    kind_basis: Basis,
    links: &[ClaimLinkView],
) -> rusqlite::Result<ClaimStanding> {
    let accepted: Vec<&ClaimLinkView> = links
        .iter()
        .filter(|l| l.state == EvidenceState::Accepted)
        .collect();
    let mut evidence = HashSet::new();
    let mut found = 0u32;
    let mut sources = HashSet::new();
    let mut rests = false;
    for l in &accepted {
        if !matches!(l.relation, ClaimRelation::Supports | ClaimRelation::RestsOn) {
            continue;
        }
        rests = true;
        if let LinkTarget::Evidence { id } = &l.target {
            if !evidence.insert(id.to_string()) {
                continue;
            }
            let row: Option<EvidenceFacts> = conn
                .query_row(
                    "SELECT kind, quote_check, source_id, asset_id FROM evidence WHERE id = ?1 AND state = 'accepted'",
                    [id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((k, check, src, asset)) = row {
                if k == "quote" && check.as_deref() == Some("found") {
                    found += 1;
                }
                if let Some(s) = src.or(asset) {
                    sources.insert(s);
                }
            }
        }
    }
    // A challenge is answered when another claim challenges the challenger. A link on X that
    // points at Y with `challenges` reads "Y challenges X" (ClaimRelation), so for a claim
    // challenger B the answer is an accepted challenge recorded on B itself.
    let mut unanswered = 0u32;
    let mut challengers = Vec::new();
    for l in accepted
        .iter()
        .filter(|l| l.relation == ClaimRelation::Challenges)
    {
        let (ty, id) = match &l.target {
            LinkTarget::Evidence { id } => ("evidence", id.to_string()),
            LinkTarget::Claim { id } => ("claim", id.to_string()),
        };
        let answered: bool = if ty == "claim" {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM claim_links WHERE relation = 'challenges' AND state = 'accepted' AND withdrawn_at IS NULL
                     AND claim_id = ?1 AND target_type = 'claim')",
                params![id],
                |r| r.get(0),
            )?
        } else {
            // Evidence carries no links of its own, so a challenge from evidence is answered
            // when the student qualifies the challenged claim with another claim (a condition
            // or limit that takes the evidence into account).
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM claim_links WHERE relation = 'qualifies' AND state = 'accepted' AND withdrawn_at IS NULL
                     AND claim_id = ?1 AND target_type = 'claim')",
                params![claim],
                |r| r.get(0),
            )?
        };
        if !answered {
            unanswered += 1;
            // Name the challenger by its own words, so the student knows what to answer.
            let sql = if ty == "claim" {
                "SELECT text FROM claims WHERE id = ?1"
            } else {
                "SELECT text FROM evidence WHERE id = ?1"
            };
            let words: String = conn
                .query_row(sql, [&id], |r| r.get(0))
                .optional()?
                .unwrap_or_default();
            let short: String = words.chars().take(80).collect();
            let more = if words.chars().count() > 80 { "…" } else { "" };
            challengers.push(format!("“{short}{more}”"));
        }
    }
    let mut gaps = Vec::new();
    if kind_basis == Basis::Suggested {
        gaps.push(
            "Confirm what kind of statement this is; its kind is only the assistant's suggestion.".into(),
        );
    }
    if kind.needs_source() && evidence.is_empty() {
        gaps.push(format!("No accepted evidence supports this {}.", word(kind)));
    }
    if kind == ClaimKind::Quotation && found == 0 {
        gaps.push("This quotation is not matched word for word to its source.".into());
    }
    if kind == ClaimKind::Synthesis && sources.len() < 2 {
        gaps.push("A synthesis needs evidence from at least two sources.".into());
    }
    if kind == ClaimKind::Inference && !rests {
        gaps.push("Say what this inference rests on.".into());
    }
    for c in challengers {
        gaps.push(format!("Answer or acknowledge the challenge from {c}."));
    }
    Ok(ClaimStanding {
        evidence: evidence.len() as u32,
        found_word_for_word: found,
        sources: sources.len() as u32,
        contested: accepted.iter().any(|l| l.relation == ClaimRelation::Challenges),
        unanswered_challenges: unanswered,
        tentative: kind.tentative(),
        gaps,
    })
}

fn claim_row(conn: &Connection, r: &rusqlite::Row<'_>) -> rusqlite::Result<ClaimView> {
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let id: String = r.get(0)?;
    let kind: String = r.get(2)?;
    let basis: String = r.get(3)?;
    let suggested: Option<String> = r.get(4)?;
    let kind = ClaimKind::parse(&kind).ok_or_else(|| bad(2, kind.clone()))?;
    let kind_basis = basis_of(&basis);
    let (links, withdrawn_links) = links_of(conn, &id)?;
    let standing = standing(conn, &id, kind, kind_basis, &links)?;
    Ok(ClaimView {
        id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
        text: r.get(1)?,
        kind,
        kind_basis,
        suggested_kind: suggested
            .and_then(|s| ClaimKind::parse(&s))
            .filter(|s| *s != kind),
        withdrawn: r.get::<_, i64>(5)? == 1,
        links,
        withdrawn_links,
        standing,
        revision: Revision(r.get(6)?),
        created_at: r.get(7)?,
    })
}

const COLS: &str = "id, text, kind, kind_basis, suggested_kind, withdrawn, revision, created_at";

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ClaimView>> {
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM claims ORDER BY created_at, id"))?;
    let mut rows = st.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(claim_row(conn, r)?);
    }
    Ok(out)
}

pub fn get(conn: &Connection, id: Id<kinds::Claim>) -> rusqlite::Result<Option<ClaimView>> {
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM claims WHERE id = ?1"))?;
    let mut rows = st.query([id.to_string()])?;
    match rows.next()? {
        Some(r) => Ok(Some(claim_row(conn, r)?)),
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------------------------
// Handlers

fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "claims write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}
fn text_ok(ctx: &HandlerCtx<'_>, s: &str, max: usize, what: &str) -> Result<String, ErrorEnvelope> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(invalid(
            ctx,
            &format!("Write the {what} (at most {max} characters)."),
        ));
    }
    Ok(t.to_string())
}
fn reason_ok(ctx: &HandlerCtx<'_>, r: &Option<String>) -> Result<Option<String>, ErrorEnvelope> {
    match r.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => text_ok(ctx, s, MAX_REASON, "reason").map(Some),
    }
}

fn current(ctx: &HandlerCtx<'_>, check_revision: bool) -> Result<ClaimView, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which claim this is for."))?;
    let id: Id<kinds::Claim> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a claim."))?;
    let c = get(ctx.tx(), id).map_err(|e| storage(ctx, e))?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That claim does not exist. Nothing was changed.",
        )
    })?;
    if check_revision && t.expected_revision != Some(c.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This claim changed since you opened it. Nothing was changed; reload to see the latest.",
        ));
    }
    if c.withdrawn {
        return Err(invalid(ctx, "This claim was withdrawn."));
    }
    Ok(c)
}

fn bump(ctx: &HandlerCtx<'_>, c: &ClaimView, set: &str, value: Option<&str>) -> Result<(), ErrorEnvelope> {
    let sql = format!(
        "UPDATE claims SET {set}, revision = revision + 1, updated_at = ?3 WHERE id = ?1 AND revision = ?2"
    );
    let (id, rev, now) = (c.id.to_string(), c.revision.0, csm::now_ms());
    let n = match value {
        Some(v) => ctx.tx().execute(&sql, params![id, rev, now, v]),
        None => ctx.tx().execute(&sql, params![id, rev, now]),
    }
    .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This claim changed. Nothing was changed.",
        ));
    }
    Ok(())
}

fn emit(ctx: &mut HandlerCtx<'_>, event: &str, id: Id<kinds::Claim>) -> Result<Value, ErrorEnvelope> {
    let v = get(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "claim vanished"))?;
    let body = serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(event, Some(id.to_string()), Some(v.revision), body.clone());
    Ok(body)
}

/// Accepted evidence: its kind, text, quote check and where it came from.
fn accepted_evidence(
    ctx: &HandlerCtx<'_>,
    id: Id<kinds::Evidence>,
) -> Result<(EvidenceKind, String, Option<QuoteCheck>, Option<String>), ErrorEnvelope> {
    let row: Option<EvidenceRow> = ctx
        .tx()
        .query_row(
            "SELECT kind, text, quote_check, source_id, asset_id, state FROM evidence WHERE id = ?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let (kind, text, check, src, asset, state) =
        row.ok_or_else(|| invalid(ctx, "It cites evidence that is not in this project."))?;
    if state != "accepted" {
        return Err(invalid(ctx, "It cites evidence you have not accepted."));
    }
    let kind =
        EvidenceKind::parse(&kind).ok_or_else(|| ctx.error(ErrorCode::StorageCorrupt, "evidence kind"))?;
    let check = check.map(|c| {
        if c == "found" {
            QuoteCheck::Found
        } else {
            QuoteCheck::NotFound
        }
    });
    Ok((kind, text, check, src.or(asset)))
}

fn insert_link(
    ctx: &HandlerCtx<'_>,
    claim: Id<kinds::Claim>,
    relation: ClaimRelation,
    to: &LinkTarget,
    suggested_by: Option<Id<kinds::AiSession>>,
    reason: Option<String>,
) -> Result<Id<kinds::Relationship>, ErrorEnvelope> {
    let (ty, target) = match to {
        LinkTarget::Evidence { id } => {
            accepted_evidence(ctx, *id)?;
            ("evidence", id.to_string())
        }
        LinkTarget::Claim { id } => {
            if *id == claim {
                return Err(invalid(ctx, "A claim cannot bear on itself."));
            }
            let live: Option<i64> = ctx
                .tx()
                .query_row(
                    "SELECT withdrawn FROM claims WHERE id = ?1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| storage(ctx, e))?;
            match live {
                Some(0) => ("claim", id.to_string()),
                Some(_) => return Err(invalid(ctx, "That claim was withdrawn.")),
                None => return Err(invalid(ctx, "That claim is not in this project.")),
            }
        }
    };
    let dup: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM claim_links WHERE claim_id = ?1 AND relation = ?2 AND target_type = ?3
                 AND target_id = ?4 AND state <> 'rejected' AND withdrawn_at IS NULL)",
            params![claim.to_string(), relation.as_str(), ty, target],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if dup {
        return Err(invalid(ctx, "That link is already there."));
    }
    let id: Id<kinds::Relationship> = Id::new();
    let (basis, state) = if suggested_by.is_some() {
        ("suggested", "proposed")
    } else {
        ("declared", "accepted")
    };
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO claim_links (id, claim_id, relation, target_type, target_id, basis, suggested_by, state, reason, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                id.to_string(),
                claim.to_string(),
                relation.as_str(),
                ty,
                target,
                basis,
                suggested_by.map(|s| s.to_string()),
                state,
                reason,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    Ok(id)
}

/// A figure supports a statistic only through a number the student confirmed as visibly in it.
fn figure_guard(
    ctx: &HandlerCtx<'_>,
    kind: ClaimKind,
    text: &str,
    relation: ClaimRelation,
    to: &LinkTarget,
) -> Result<(), ErrorEnvelope> {
    let LinkTarget::Evidence { id } = to else {
        return Ok(());
    };
    if kind != ClaimKind::Statistic || !matches!(relation, ClaimRelation::Supports | ClaimRelation::RestsOn) {
        return Ok(());
    }
    match crate::vision::statistic_check(ctx.tx(), *id, text).map_err(|e| storage(ctx, e))? {
        Ok(()) => Ok(()),
        Err(why) => Err(invalid(ctx, why)),
    }
}

fn create(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CreateClaim = decode(ctx, payload)?;
    let text = text_ok(ctx, &p.text, MAX_TEXT, "claim")?;
    if p.evidence.len() > MAX_EVIDENCE {
        return Err(invalid(ctx, "Cite at most 50 pieces of evidence."));
    }
    let mut seen = HashSet::new();
    let mut sources = HashSet::new();
    let mut quote_matched = false;
    for e in &p.evidence {
        if !seen.insert(*e) {
            return Err(invalid(ctx, "The same evidence is cited twice."));
        }
        let (kind, words, check, source) = accepted_evidence(ctx, *e)?;
        if p.kind.needs_source() && kind == EvidenceKind::Observation {
            return Err(invalid(
                ctx,
                &format!(
                    "A {} rests on a source; an observation of yours is not one.",
                    word(p.kind)
                ),
            ));
        }
        if let Some(s) = source {
            sources.insert(s);
        }
        // A figure backs a statistic only through a number the student confirmed as visibly in
        // it; a model's reading of a figure never does (ADR-0028).
        if p.kind == ClaimKind::Statistic && kind == EvidenceKind::Figure {
            if let Err(why) =
                crate::vision::statistic_check(ctx.tx(), *e, &text).map_err(|er| storage(ctx, er))?
            {
                return Err(invalid(ctx, why));
            }
        }
        if p.kind == ClaimKind::Quotation
            && check == Some(QuoteCheck::Found)
            && crate::research::quote_found(&words, &text)
        {
            quote_matched = true;
        }
    }
    // Integrity rules that hold at the moment of writing (everything else is a gap, shown).
    if p.kind.needs_source() && p.evidence.is_empty() {
        return Err(invalid(
            ctx,
            &format!("A {} must cite the evidence it comes from.", word(p.kind)),
        ));
    }
    if p.kind == ClaimKind::Quotation && !quote_matched {
        return Err(invalid(
            ctx,
            "A quotation must appear word for word in the evidence it cites. Quote the source exactly, or call it a paraphrase.",
        ));
    }
    if p.kind == ClaimKind::Synthesis && sources.len() < 2 {
        return Err(invalid(
            ctx,
            "A synthesis combines evidence from at least two sources.",
        ));
    }
    let id: Id<kinds::Claim> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO claims (id, text, kind, kind_basis, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'declared', 1, ?4, ?4)",
            params![id.to_string(), text, p.kind.as_str(), now],
        )
        .map_err(|e| storage(ctx, e))?;
    let relation = if p.kind == ClaimKind::Inference {
        ClaimRelation::RestsOn
    } else {
        ClaimRelation::Supports
    };
    for e in &p.evidence {
        insert_link(ctx, id, relation, &LinkTarget::Evidence { id: *e }, None, None)?;
    }
    emit(ctx, "claim.created", id)
}

fn set_kind(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetKind = decode(ctx, payload)?;
    let c = current(ctx, true)?;
    if p.kind == ClaimKind::Quotation && c.standing.found_word_for_word == 0 {
        return Err(invalid(
            ctx,
            "Only a claim matched word for word to its source can be called a quotation.",
        ));
    }
    bump(
        ctx,
        &c,
        "kind = ?4, kind_basis = 'declared'",
        Some(p.kind.as_str()),
    )?;
    emit(ctx, "claim.kind_set", c.id)
}

fn suggest_kind(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SuggestKind = decode(ctx, payload)?;
    let c = current(ctx, false)?;
    bump(ctx, &c, "suggested_kind = ?4", Some(p.kind.as_str()))?;
    emit(ctx, "claim.kind_suggested", c.id)
}

fn link(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: LinkClaim = decode(ctx, payload)?;
    let c = current(ctx, false)?;
    let reason = reason_ok(ctx, &p.reason)?;
    figure_guard(ctx, c.kind, &c.text, p.relation, &p.to)?;
    insert_link(ctx, c.id, p.relation, &p.to, None, reason)?;
    bump(ctx, &c, "text = text", None)?;
    emit(ctx, "claim.linked", c.id)
}

fn propose_link(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: LinkClaim = decode(ctx, payload)?;
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(ErrorCode::AuthDenied, "Only the assistant proposes links."));
    };
    let c = current(ctx, false)?;
    let reason = reason_ok(ctx, &p.reason)?
        .ok_or_else(|| invalid(ctx, "The assistant must say why it proposes this link."))?;
    insert_link(ctx, c.id, p.relation, &p.to, Some(session_id), Some(reason))?;
    bump(ctx, &c, "text = text", None)?;
    emit(ctx, "claim.link_proposed", c.id)
}

fn decide_link(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DecideLink = decode(ctx, payload)?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which link this is for."))?;
    let link_id: Id<kinds::Relationship> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a link."))?;
    let row: Option<(String, String)> = ctx
        .tx()
        .query_row(
            "SELECT claim_id, CASE WHEN withdrawn_at IS NULL THEN state ELSE 'withdrawn' END FROM claim_links WHERE id = ?1",
            [link_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let (claim, state) = row.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That link does not exist. Nothing was changed.",
        )
    })?;
    if state != "proposed" {
        return Err(invalid(ctx, "This link has already been decided."));
    }
    let reason = reason_ok(ctx, &p.reason)?;
    if !p.accept && reason.is_none() {
        return Err(invalid(ctx, "Say briefly why you are rejecting it."));
    }
    if p.accept {
        let facts: Option<(String, String, String, String, String)> = ctx
            .tx()
            .query_row(
                "SELECT c.kind, c.text, l.relation, l.target_type, l.target_id
                 FROM claim_links l JOIN claims c ON c.id = l.claim_id WHERE l.id = ?1",
                [link_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|e| storage(ctx, e))?;
        if let Some((kind, text, relation, ty, target)) = facts {
            if let (Some(kind), Some(relation), "evidence", Ok(id)) = (
                ClaimKind::parse(&kind),
                ClaimRelation::parse(&relation),
                ty.as_str(),
                target.parse(),
            ) {
                figure_guard(ctx, kind, &text, relation, &LinkTarget::Evidence { id })?;
            }
        }
    }
    // Accepting makes it the student's (declared); who first suggested it is kept.
    let (to, basis) = if p.accept {
        ("accepted", "declared")
    } else {
        ("rejected", "suggested")
    };
    ctx.tx()
        .execute(
            "UPDATE claim_links SET state = ?2, basis = ?3, reason = COALESCE(?4, reason), updated_at = ?5 WHERE id = ?1",
            params![link_id.to_string(), to, basis, reason, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let claim_id: Id<kinds::Claim> = claim
        .parse()
        .map_err(|_| ctx.error(ErrorCode::StorageCorrupt, "claim id"))?;
    ctx.tx()
        .execute(
            "UPDATE claims SET revision = revision + 1, updated_at = ?2 WHERE id = ?1",
            params![claim, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    emit(
        ctx,
        if p.accept {
            "claim.link_accepted"
        } else {
            "claim.link_rejected"
        },
        claim_id,
    )
}

fn withdraw(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let c = current(ctx, true)?;
    bump(ctx, &c, "withdrawn = 1", None)?;
    emit(ctx, "claim.withdrawn", c.id)
}

/// `claim.withdraw_link` (student; target: the link): take one link back with a reason. The link
/// stays in the claim's history, marked withdrawn; it no longer counts for the claim's standing.
/// With `replace_with`, a new link to the same thing with that relation is made in the same
/// step and named as the replacement.
fn withdraw_link(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: WithdrawLink = decode(ctx, payload)?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which link this is for."))?;
    let link_id: Id<kinds::Relationship> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a link."))?;
    let reason = reason_ok(ctx, &Some(p.reason.clone()))?
        .ok_or_else(|| invalid(ctx, "Say briefly why you are withdrawing this link."))?;
    let row: Option<(String, String, String, String, String, Option<i64>)> = ctx
        .tx()
        .query_row(
            "SELECT claim_id, state, relation, target_type, target_id, withdrawn_at FROM claim_links WHERE id = ?1",
            [link_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let (claim, state, relation, ty, target, withdrawn) = row.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That link does not exist. Nothing was changed.",
        )
    })?;
    if withdrawn.is_some() {
        return Err(invalid(ctx, "This link was already withdrawn."));
    }
    if state != "accepted" {
        return Err(invalid(
            ctx,
            "Only a link you made or accepted can be withdrawn; decide a suggested link instead.",
        ));
    }
    let claim_id: Id<kinds::Claim> = claim
        .parse()
        .map_err(|_| ctx.error(ErrorCode::StorageCorrupt, "claim id"))?;
    let live: Option<i64> = ctx
        .tx()
        .query_row("SELECT withdrawn FROM claims WHERE id = ?1", [&claim], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|e| storage(ctx, e))?;
    if live != Some(0) {
        return Err(invalid(
            ctx,
            "This claim was withdrawn; its links are kept as they were.",
        ));
    }
    let now = csm::now_ms();
    // The replacement (a different relation to the same thing) is made first, then the old link
    // is withdrawn naming it, in one write: a withdrawn link never changes again.
    let mut replaced: Option<Id<kinds::Relationship>> = None;
    if let Some(rel) = p.replace_with {
        if rel.as_str() == relation {
            return Err(invalid(
                ctx,
                "That is how it bears already; choose a different relation.",
            ));
        }
        let to = if ty == "evidence" {
            LinkTarget::Evidence {
                id: target
                    .parse()
                    .map_err(|_| ctx.error(ErrorCode::StorageCorrupt, "target"))?,
            }
        } else {
            LinkTarget::Claim {
                id: target
                    .parse()
                    .map_err(|_| ctx.error(ErrorCode::StorageCorrupt, "target"))?,
            }
        };
        let (kind, text): (String, String) = ctx
            .tx()
            .query_row("SELECT kind, text FROM claims WHERE id = ?1", [&claim], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(|e| storage(ctx, e))?;
        if let Some(k) = ClaimKind::parse(&kind) {
            figure_guard(ctx, k, &text, rel, &to)?;
        }
        replaced = Some(insert_link(ctx, claim_id, rel, &to, None, Some(reason.clone()))?);
    }
    ctx.tx()
        .execute(
            "UPDATE claim_links SET withdrawn_at = ?2, withdraw_reason = ?3, replaced_by = ?4, updated_at = ?2 WHERE id = ?1",
            params![link_id.to_string(), now, reason, replaced.map(|r| r.to_string())],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.tx()
        .execute(
            "UPDATE claims SET revision = revision + 1, updated_at = ?2 WHERE id = ?1",
            params![claim, now],
        )
        .map_err(|e| storage(ctx, e))?;
    emit(ctx, "claim.link_withdrawn", claim_id)
}
