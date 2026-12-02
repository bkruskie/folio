//! `citecheck` domain module: the six-step citation integrity check, the student's relevance
//! decisions, and reference lists.
//!
//! A citation is never "verified" just because a reference exists. Each citation (a claim
//! resting on a piece of evidence from a source, or a citation placed in a paper) goes through
//! six steps, and each step says plainly whether it is done:
//!
//! 1. **Source identified**: the evidence belongs to a source in the registry.
//! 2. **Metadata verified**: every field the style needs is there and the student has checked it.
//! 3. **Evidence extracted**: the words were taken from the original (quotations found word for
//!    word, with their page).
//! 4. **Evidence associated with a claim**: the student linked it to the claim it supports.
//! 5. **Relevance reviewed**: the student, and only the student, has said it really supports the
//!    claim. The assistant may suggest; a suggestion never completes the step.
//! 6. **Formatting validated**: the reference formats completely in the chosen style.
//!
//! Folio's automated checks decide steps 1–4 and 6; step 5 is the student's alone. The check is
//! read-only and computed each time; only relevance decisions and suggestions are stored.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use cite::{Bibliography, Locator, Source};
use csm::{
    kinds, CheckFinding, CheckStep, CitationCheck, CitationStyle, CitationUnit, ClaimKind, ClaimRelation,
    DecideRelevance, ErrorCode, ErrorEnvelope, EvidenceKind, EvidenceState, EvidenceView, FindingSeverity,
    Id, LinkTarget, QuoteCheck, ReferenceEntry, Relevance, SourceView, StepStatus,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const RELEVANCE_DECIDE: &str = "citation.relevance.decide";
pub const RELEVANCE_SUGGEST: &str = "citation.relevance.suggest";

const MAX_NOTE: usize = 2_000;

/// Project-database migration: relevance decisions and suggestions.
pub const CITECHECK_V1: Migration = Migration {
    version: 13,
    name: "citation_relevance",
    sql: "
        CREATE TABLE citation_relevance (
            claim_id     TEXT NOT NULL REFERENCES claims (id),
            evidence_id  TEXT NOT NULL REFERENCES evidence (id),
            decided      TEXT CHECK (decided IN ('supports','does_not_support')),
            note         TEXT,
            decided_at   INTEGER,
            suggested    TEXT CHECK (suggested IN ('supports','does_not_support')),
            suggested_by TEXT,
            suggested_at INTEGER,
            PRIMARY KEY (claim_id, evidence_id)
        );
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(RELEVANCE_DECIDE, &[ActorClass::User]);
    policy.grant(RELEVANCE_SUGGEST, &[ActorClass::Assistant]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: RELEVANCE_DECIDE,
        scope: Scope::Project,
        handler: decide,
    });
    core.register(CommandSpec {
        command_type: RELEVANCE_SUGGEST,
        scope: Scope::Project,
        handler: suggest,
    });
}

// ---------------------------------------------------------------------------------------------
// Commands

fn rel_str(r: Relevance) -> &'static str {
    match r {
        Relevance::Supports => "supports",
        Relevance::DoesNotSupport => "does_not_support",
    }
}
fn rel_parse(s: &str) -> Option<Relevance> {
    match s {
        "supports" => Some(Relevance::Supports),
        "does_not_support" => Some(Relevance::DoesNotSupport),
        _ => None,
    }
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "citecheck write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}

/// The claim must link to the evidence (accepted link), so a decision is always about a real
/// citation.
fn linked(ctx: &HandlerCtx<'_>, p: &DecideRelevance) -> Result<(), ErrorEnvelope> {
    let n: i64 = ctx
        .tx()
        .query_row(
            "SELECT COUNT(*) FROM claim_links WHERE claim_id = ?1 AND target_type = 'evidence'
               AND target_id = ?2 AND state = 'accepted' AND withdrawn_at IS NULL",
            params![p.claim_id.to_string(), p.evidence_id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if n == 0 {
        return Err(invalid(
            ctx,
            "That evidence is not linked to that claim. Link it first.",
        ));
    }
    Ok(())
}

fn decode(ctx: &HandlerCtx<'_>, v: &Value) -> Result<DecideRelevance, ErrorEnvelope> {
    let p: DecideRelevance =
        serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))?;
    if p.note.as_deref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(invalid(
            ctx,
            &format!("Keep the note under {MAX_NOTE} characters."),
        ));
    }
    Ok(p)
}

/// `citation.relevance.decide` (student only).
fn decide(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p = decode(ctx, payload)?;
    linked(ctx, &p)?;
    let note = p
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if p.relevance == Relevance::DoesNotSupport && note.is_none() {
        return Err(invalid(ctx, "Say briefly why it does not support the claim."));
    }
    ctx.tx()
        .execute(
            "INSERT INTO citation_relevance (claim_id, evidence_id, decided, note, decided_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (claim_id, evidence_id) DO UPDATE SET decided = ?3, note = ?4, decided_at = ?5",
            params![
                p.claim_id.to_string(),
                p.evidence_id.to_string(),
                rel_str(p.relevance),
                note,
                csm::now_ms()
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({
        "claim_id": p.claim_id, "evidence_id": p.evidence_id,
        "relevance": rel_str(p.relevance), "note": note,
    });
    ctx.emit(
        "citation.relevance_decided",
        Some(p.claim_id.to_string()),
        None,
        body.clone(),
    );
    Ok(body)
}

/// `citation.relevance.suggest` (assistant only): stored as a suggestion; never completes step 5.
fn suggest(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p = decode(ctx, payload)?;
    linked(ctx, &p)?;
    let by = match ctx.actor() {
        csm::Actor::Assistant { session_id } => session_id.to_string(),
        _ => return Err(invalid(ctx, "Only the assistant suggests.")),
    };
    ctx.tx()
        .execute(
            "INSERT INTO citation_relevance (claim_id, evidence_id, suggested, suggested_by, suggested_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (claim_id, evidence_id) DO UPDATE SET suggested = ?3, suggested_by = ?4, suggested_at = ?5",
            params![p.claim_id.to_string(), p.evidence_id.to_string(), rel_str(p.relevance), by, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({
        "claim_id": p.claim_id, "evidence_id": p.evidence_id,
        "relevance": rel_str(p.relevance), "note": p.note, "suggested_by": by,
    });
    ctx.emit(
        "citation.relevance_suggested",
        Some(p.claim_id.to_string()),
        None,
        body.clone(),
    );
    Ok(body)
}

// ---------------------------------------------------------------------------------------------
// Reading

/// A citation placed in a paper (a `citation` node of a document body).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocCitation {
    pub document_id: String,
    pub document_name: String,
    pub claim_id: Option<String>,
    pub evidence_ids: Vec<String>,
    pub source_ids: Vec<String>,
    pub locator: Option<String>,
}

/// Every `citation` node in a ProseMirror body, in document order.
pub fn citations_in_body(document_id: &str, document_name: &str, body: &Value) -> Vec<DocCitation> {
    fn strs(v: Option<&Value>) -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }
    fn walk(v: &Value, out: &mut Vec<DocCitation>, id: &str, name: &str) {
        if v.get("type").and_then(Value::as_str) == Some("citation") {
            let a = v.get("attrs").cloned().unwrap_or(Value::Null);
            out.push(DocCitation {
                document_id: id.to_string(),
                document_name: name.to_string(),
                claim_id: a.get("claimId").and_then(Value::as_str).map(str::to_string),
                evidence_ids: strs(a.get("evidenceIds")),
                source_ids: strs(a.get("sourceIds")),
                locator: a
                    .get("locator")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|s| !s.trim().is_empty()),
            });
        }
        if let Some(c) = v.get("content").and_then(Value::as_array) {
            for x in c {
                walk(x, out, id, name);
            }
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out, document_id, document_name);
    out
}

/// A document's name, style and citations.
#[derive(Debug, Clone)]
pub struct DocInfo {
    pub id: String,
    pub name: String,
    pub style: Option<String>,
    pub citations: Vec<DocCitation>,
    /// Sources credited by figures placed in the paper (an image's `sourceId`), in order.
    pub figure_sources: Vec<String>,
    /// Every source the paper cites or credits, in the order it first appears.
    pub source_order: Vec<String>,
}

/// Sources credited by figures (`image` nodes naming a `sourceId`), in document order.
pub fn figure_sources_in_body(body: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        if v.get("type").and_then(Value::as_str) == Some("image") {
            if let Some(s) = v.pointer("/attrs/sourceId").and_then(Value::as_str) {
                out.push(s.to_string());
            }
        }
        for x in v.get("content").and_then(Value::as_array).into_iter().flatten() {
            walk(x, out);
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}

/// Sources cited (citation nodes) or credited (figures), in the order they appear.
fn source_order_in_body(body: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v.get("type").and_then(Value::as_str) {
            Some("citation") => {
                for s in v
                    .pointer("/attrs/sourceIds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(s) = s.as_str() {
                        out.push(s.to_string());
                    }
                }
            }
            Some("image") => {
                if let Some(s) = v.pointer("/attrs/sourceId").and_then(Value::as_str) {
                    out.push(s.to_string());
                }
            }
            _ => {}
        }
        for x in v.get("content").and_then(Value::as_array).into_iter().flatten() {
            walk(x, out);
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}

fn has_documents(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'documents')",
        [],
        |r| r.get(0),
    )
}

/// Active documents, when the documents table exists (it belongs to the editor module).
pub fn documents(conn: &Connection) -> rusqlite::Result<Vec<DocInfo>> {
    if !has_documents(conn)? {
        return Ok(Vec::new());
    }
    let mut st = conn.prepare(
        "SELECT id, name, settings, body FROM documents WHERE status = 'active' ORDER BY created_at",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, settings, body) = row?;
        let settings: Value = serde_json::from_str(&settings).unwrap_or(Value::Null);
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        out.push(DocInfo {
            citations: citations_in_body(&id, &name, &body),
            figure_sources: figure_sources_in_body(&body),
            source_order: source_order_in_body(&body),
            style: settings.get("style").and_then(Value::as_str).map(str::to_string),
            id,
            name,
        });
    }
    Ok(out)
}

/// The paper as it should be exported: a citation that cites evidence and gives no locator of
/// its own takes the evidence's page, and one with no source takes the evidence's source, as the
/// check does (`in_text`). Without this, a quotation the check passed (its evidence carries the
/// page) was exported without its page number.
pub fn with_evidence_places(conn: &Connection, body: &Value) -> rusqlite::Result<Value> {
    let ev: HashMap<String, EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .map(|e| (e.id.to_string(), e))
        .collect();
    let mut out = body.clone();
    fill_places(&mut out, &ev);
    Ok(out)
}

fn fill_places(node: &mut Value, ev: &HashMap<String, EvidenceView>) {
    if node["type"] == json!("citation") {
        let cited: Vec<&EvidenceView> = node["attrs"]["evidenceIds"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(|i| i.as_str().and_then(|i| ev.get(i)))
                    .collect()
            })
            .unwrap_or_default();
        let attrs = &mut node["attrs"];
        let no_locator = attrs["locator"].as_str().is_none_or(|l| l.trim().is_empty());
        if no_locator {
            if let Some(page) = cited.iter().find_map(|e| e.locator.and_then(|l| l.page)) {
                attrs["locator"] = json!(page.to_string());
            }
        }
        let no_sources = attrs["sourceIds"].as_array().is_none_or(|a| a.is_empty());
        if no_sources {
            let mut ids: Vec<String> = Vec::new();
            for s in cited.iter().filter_map(|e| e.source_id) {
                let s = s.to_string();
                if !ids.contains(&s) {
                    ids.push(s);
                }
            }
            if !ids.is_empty() {
                attrs["sourceIds"] = json!(ids);
            }
        }
        return;
    }
    // `get_mut`, not indexing: indexing a node without content would add `"content": null`.
    if let Some(children) = node.get_mut("content").and_then(Value::as_array_mut) {
        for c in children {
            fill_places(c, ev);
        }
    }
}

/// One document's body and settings, if the table and the document exist.
pub fn document_body(conn: &Connection, id: &str) -> rusqlite::Result<Option<(String, Value, Value)>> {
    if !has_documents(conn)? {
        return Ok(None);
    }
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT name, settings, body FROM documents WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row.map(|(name, s, b)| {
        (
            name,
            serde_json::from_str(&s).unwrap_or(Value::Null),
            serde_json::from_str(&b).unwrap_or(Value::Null),
        )
    }))
}

struct RelRow {
    decided: Option<Relevance>,
    suggested: Option<Relevance>,
}

fn relevance_rows(conn: &Connection) -> rusqlite::Result<HashMap<(String, String), RelRow>> {
    let mut st = conn.prepare("SELECT claim_id, evidence_id, decided, suggested FROM citation_relevance")?;
    let rows = st.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            RelRow {
                decided: r.get::<_, Option<String>>(2)?.as_deref().and_then(rel_parse),
                suggested: r.get::<_, Option<String>>(3)?.as_deref().and_then(rel_parse),
            },
        ))
    })?;
    rows.collect()
}

fn to_cite(s: &SourceView) -> Source {
    Source {
        key: s.id.to_string(),
        kind: s.kind,
        fields: s.fields.clone(),
    }
}

/// "12" → Page, "para. 4" → Paragraph, anything else → Section.
pub fn parse_locator(s: &str) -> Locator {
    let t = s.trim();
    let strip = |p: &str| t.strip_prefix(p).map(|r| r.trim().to_string());
    if let Some(r) = strip("pp.").or_else(|| strip("p.")) {
        return Locator::Page(r);
    }
    if let Some(r) = strip("para.").or_else(|| strip("par.")).or_else(|| strip("¶")) {
        return Locator::Paragraph(r);
    }
    if t.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Locator::Page(t.to_string());
    }
    Locator::Section(t.to_string())
}

/// Is this a well-formed DOI (`10.<registrant>/<suffix>`)?
pub fn doi_ok(d: &str) -> bool {
    let Some(rest) = d.strip_prefix("10.") else {
        return false;
    };
    let Some((reg, suffix)) = rest.split_once('/') else {
        return false;
    };
    let reg_ok = reg.len() >= 4
        && reg
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    reg_ok && !suffix.is_empty() && !suffix.chars().any(char::is_whitespace)
}

/// Field names a style needs for a kind (internal names), from the style definition.
fn style_required(style: CitationStyle, kind: csm::SourceKind) -> &'static [&'static str] {
    (cite::StyleDef::of(style).required)(kind)
}

/// Sources in first-citation order: paper citations first, then claims, then the rest.
fn citation_order(sources: &[SourceView], docs: &[DocInfo], claim_sources: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let known: BTreeSet<String> = sources.iter().map(|s| s.id.to_string()).collect();
    let mut add = |id: &str| {
        if known.contains(id) && seen.insert(id.to_string()) {
            out.push(id.to_string());
        }
    };
    for d in docs {
        for s in &d.source_order {
            add(s);
        }
    }
    for s in claim_sources {
        add(s);
    }
    for s in sources {
        add(&s.id.to_string());
    }
    out
}

struct Ctx {
    style: CitationStyle,
    sources: BTreeMap<String, SourceView>,
    evidence: BTreeMap<String, EvidenceView>,
    bib: Bibliography,
}

impl Ctx {
    fn load(
        conn: &Connection,
        style: CitationStyle,
    ) -> rusqlite::Result<(Self, Vec<DocInfo>, Vec<csm::ClaimView>)> {
        let sources = crate::research::sources(conn)?;
        let evidence = crate::research::evidence(conn, None)?;
        let claims: Vec<csm::ClaimView> = crate::claims::list(conn)?
            .into_iter()
            .filter(|c| !c.withdrawn)
            .collect();
        let docs = documents(conn)?;
        let ev: BTreeMap<String, EvidenceView> =
            evidence.into_iter().map(|e| (e.id.to_string(), e)).collect();
        let mut claim_sources = Vec::new();
        for c in &claims {
            for l in &c.links {
                if let LinkTarget::Evidence { id } = &l.target {
                    if let Some(s) = ev.get(&id.to_string()).and_then(|e| e.source_id) {
                        claim_sources.push(s.to_string());
                    }
                }
            }
        }
        let order = citation_order(&sources, &docs, &claim_sources);
        let by_id: BTreeMap<String, SourceView> =
            sources.into_iter().map(|s| (s.id.to_string(), s)).collect();
        let list: Vec<Source> = order.iter().filter_map(|k| by_id.get(k)).map(to_cite).collect();
        let bib = Bibliography::new(style, &list);
        Ok((
            Ctx {
                style,
                sources: by_id,
                evidence: ev,
                bib,
            },
            docs,
            claims,
        ))
    }

    fn step1(&self, ev: Option<&EvidenceView>) -> CheckStep {
        let (status, detail) = match ev {
            Some(e) if e.kind == EvidenceKind::Observation && e.source_id.is_none() => (
                StepStatus::Done,
                "Your own observation; it needs no outside source.".to_string(),
            ),
            Some(e) => match e.source_id.and_then(|s| self.sources.get(&s.to_string())) {
                Some(s) => (
                    StepStatus::Done,
                    format!(
                        "From \u{201C}{}\u{201D}.",
                        s.fields.title.as_deref().unwrap_or("[no title]")
                    ),
                ),
                None => (
                    StepStatus::Problem,
                    "This evidence is not tied to a source in the registry.".into(),
                ),
            },
            None => (StepStatus::Waiting, "No evidence yet, so no source.".into()),
        };
        step(1, "Source identified", status, false, detail)
    }

    fn step2(&self, src: Option<&SourceView>, observation: bool) -> CheckStep {
        let Some(s) = src else {
            let (st, d) = if observation {
                (
                    StepStatus::Done,
                    "Nothing to verify for your own observation.".to_string(),
                )
            } else {
                (StepStatus::Waiting, "Waiting for a source.".to_string())
            };
            return step(2, "Metadata verified", st, false, d);
        };
        let need = style_required(self.style, s.kind);
        let has = |n: &str| s.field_states.iter().any(|f| f.field == n);
        let missing: Vec<&str> = need
            .iter()
            .copied()
            .filter(|n| !has(n) && !(*n == "url" && has("doi")))
            .collect();
        let unverified: Vec<&str> = need
            .iter()
            .copied()
            .filter(|n| s.field_states.iter().any(|f| f.field == *n && !f.verified))
            .collect();
        let words = |v: &[&str]| v.iter().map(|n| cite::label(n)).collect::<Vec<_>>().join(", ");
        let (st, d) = if !missing.is_empty() {
            (
                StepStatus::Problem,
                format!("Missing for {}: {}.", self.style.label(), words(&missing)),
            )
        } else if !unverified.is_empty() {
            (
                StepStatus::Attention,
                format!("Not checked by you yet: {}.", words(&unverified)),
            )
        } else {
            (
                StepStatus::Done,
                format!(
                    "Every field {} needs is there and checked by you.",
                    self.style.label()
                ),
            )
        };
        step(2, "Metadata verified", st, false, d)
    }

    fn step3(&self, ev: Option<&EvidenceView>) -> CheckStep {
        let Some(e) = ev else {
            return step(
                3,
                "Evidence extracted",
                StepStatus::Waiting,
                false,
                "No evidence yet.".into(),
            );
        };
        let (st, d) = if e.state != EvidenceState::Accepted {
            (
                StepStatus::Problem,
                "This evidence has not been accepted.".to_string(),
            )
        } else if e.kind == EvidenceKind::Quote && e.quote_check != Some(QuoteCheck::Found) {
            (
                StepStatus::Problem,
                "The quotation was not found word for word in the original.".to_string(),
            )
        } else if e.kind == EvidenceKind::Quote && e.ocr == Some(csm::OcrCheck::Differs) {
            (
                StepStatus::Problem,
                "You compared this quotation with the picture and OCR misread it: correct the words from the picture.".to_string(),
            )
        } else if e.kind == EvidenceKind::Quote && e.ocr == Some(csm::OcrCheck::Unconfirmed) {
            (
                StepStatus::Attention,
                "Found in the OCR text, not yet checked against the picture: compare it before quoting it word for word.".to_string(),
            )
        } else if e.kind == EvidenceKind::Quote && e.locator.and_then(|l| l.page).is_none() {
            (
                StepStatus::Attention,
                "Found word for word, but the page is not known.".to_string(),
            )
        } else if e.kind == EvidenceKind::Observation {
            (StepStatus::Done, "Your own observation, recorded.".to_string())
        } else {
            let page = e
                .locator
                .and_then(|l| l.page)
                .map(|p| format!(" on page {p}"))
                .unwrap_or_default();
            (StepStatus::Done, format!("Taken from the original{page}."))
        };
        step(3, "Evidence extracted", st, false, d)
    }

    fn in_text(
        &self,
        src: Option<&SourceView>,
        ev: Option<&EvidenceView>,
        locator: Option<&str>,
    ) -> Option<String> {
        let s = src?;
        let loc = locator.map(parse_locator).or_else(|| {
            ev.and_then(|e| e.locator)
                .and_then(|l| l.page)
                .map(|p| Locator::Page(p.to_string()))
        });
        self.bib.in_text(&s.id.to_string(), loc.as_ref(), false)
    }

    fn step6(&self, src: Option<&SourceView>, observation: bool) -> CheckStep {
        let Some(s) = src else {
            let (st, d) = if observation {
                (
                    StepStatus::Done,
                    "Cited as your own observation; no reference entry.".to_string(),
                )
            } else {
                (StepStatus::Waiting, "Waiting for a source.".to_string())
            };
            return step(6, "Formatting validated", st, false, d);
        };
        let Some(e) = self.bib.entry(&s.id.to_string()) else {
            return step(
                6,
                "Formatting validated",
                StepStatus::Problem,
                false,
                "Not in the reference list.".into(),
            );
        };
        let (st, d) = if s.fields.doi.as_deref().is_some_and(|d| !doi_ok(d)) {
            (
                StepStatus::Problem,
                "The DOI is not in the 10.xxxx/… form.".to_string(),
            )
        } else if !e.formatted.complete() {
            (
                StepStatus::Problem,
                format!(
                    "Incomplete in {}: missing {}.",
                    self.style.label(),
                    e.formatted.missing.join(", ")
                ),
            )
        } else {
            (
                StepStatus::Done,
                format!("Formats completely in {}.", self.style.label()),
            )
        };
        step(6, "Formatting validated", st, false, d)
    }
}

fn step(n: u8, name: &str, status: StepStatus, yours: bool, detail: String) -> CheckStep {
    CheckStep {
        step: n,
        name: name.into(),
        status,
        yours,
        detail,
    }
}

fn step5(rel: Option<&RelRow>) -> CheckStep {
    let (st, d) = match rel.and_then(|r| r.decided) {
        Some(Relevance::Supports) => (
            StepStatus::Done,
            "You confirmed it supports the claim.".to_string(),
        ),
        Some(Relevance::DoesNotSupport) => (
            StepStatus::Problem,
            "You decided it does not support the claim. Find other evidence or change the claim.".to_string(),
        ),
        None => match rel.and_then(|r| r.suggested) {
            Some(Relevance::Supports) => (
                StepStatus::Waiting,
                "The assistant suggests it supports the claim. Only you can decide.".to_string(),
            ),
            Some(Relevance::DoesNotSupport) => (
                StepStatus::Waiting,
                "The assistant suggests it may not support the claim. Only you can decide.".to_string(),
            ),
            None => (
                StepStatus::Waiting,
                "Read the evidence and decide whether it supports the claim.".to_string(),
            ),
        },
    };
    step(5, "Relevance reviewed", st, true, d)
}

/// Claim kinds that report what a source says and so must rest on evidence.
fn needs_evidence(k: ClaimKind) -> bool {
    matches!(
        k,
        ClaimKind::Quotation
            | ClaimKind::Paraphrase
            | ClaimKind::Summary
            | ClaimKind::Statistic
            | ClaimKind::Synthesis
    )
}

fn finding(kind: &str, sev: FindingSeverity, message: String, fix: &str, id: Option<String>) -> CheckFinding {
    CheckFinding {
        kind: kind.into(),
        severity: sev,
        message,
        fix: fix.into(),
        record_id: id,
    }
}

/// `citations.check {style}`.
pub fn check(conn: &Connection, style: CitationStyle) -> rusqlite::Result<CitationCheck> {
    let (cx, docs, claims) = Ctx::load(conn, style)?;
    let rel = relevance_rows(conn)?;
    let mut units = Vec::new();
    let mut findings = Vec::new();
    let mut cited: BTreeSet<String> = BTreeSet::new();
    let mut quote_page_flagged: BTreeSet<String> = BTreeSet::new();

    for c in &claims {
        let ev_links: Vec<_> = c
            .links
            .iter()
            .filter(|l| l.state == EvidenceState::Accepted && l.relation != ClaimRelation::Challenges)
            .filter_map(|l| match &l.target {
                LinkTarget::Evidence { id } => Some(*id),
                LinkTarget::Claim { .. } => None,
            })
            .collect();
        if ev_links.is_empty() {
            if needs_evidence(c.kind) {
                findings.push(finding(
                    "claim_without_evidence",
                    FindingSeverity::Problem,
                    format!(
                        "\u{201C}{}\u{201D} reports what a source says but rests on no evidence.",
                        short(&c.text)
                    ),
                    "Link the evidence it comes from, or change the claim's kind if it is your own.",
                    Some(c.id.to_string()),
                ));
                units.push(CitationUnit {
                    claim_id: Some(c.id),
                    claim_text: Some(c.text.clone()),
                    evidence_id: None,
                    evidence_text: None,
                    source_id: None,
                    in_text: None,
                    origin: "claim".into(),
                    steps: vec![
                        cx.step1(None),
                        cx.step2(None, false),
                        cx.step3(None),
                        step(
                            4,
                            "Evidence associated with a claim",
                            StepStatus::Problem,
                            false,
                            "No evidence is linked to this claim.".into(),
                        ),
                        step(
                            5,
                            "Relevance reviewed",
                            StepStatus::Waiting,
                            true,
                            "Waiting for evidence.".into(),
                        ),
                        cx.step6(None, false),
                    ],
                    relevance: None,
                    relevance_suggested: None,
                });
            }
            continue;
        }
        for eid in ev_links {
            let e = cx.evidence.get(&eid.to_string());
            let src = e
                .and_then(|e| e.source_id)
                .and_then(|s| cx.sources.get(&s.to_string()));
            let obs = e.is_some_and(|e| e.kind == EvidenceKind::Observation);
            if let Some(s) = src {
                cited.insert(s.id.to_string());
            }
            if let Some(e) = e {
                if e.kind == EvidenceKind::Quote
                    && e.locator.and_then(|l| l.page).is_none()
                    && quote_page_flagged.insert(e.id.to_string())
                {
                    findings.push(finding(
                        "missing_page",
                        FindingSeverity::Problem,
                        format!("The quotation \u{201C}{}\u{201D} has no page number.", short(&e.text)),
                        "A direct quotation needs its page (or paragraph). Capture it again from the page, or add the locator in the citation.",
                        Some(e.id.to_string()),
                    ));
                }
            }
            let r = rel.get(&(c.id.to_string(), eid.to_string()));
            units.push(CitationUnit {
                claim_id: Some(c.id),
                claim_text: Some(c.text.clone()),
                evidence_id: Some(eid),
                evidence_text: e.map(|e| e.text.clone()),
                source_id: src.map(|s| s.id),
                in_text: cx.in_text(src, e, None),
                origin: "claim".into(),
                steps: vec![
                    cx.step1(e),
                    cx.step2(src, obs),
                    cx.step3(e),
                    step(
                        4,
                        "Evidence associated with a claim",
                        StepStatus::Done,
                        false,
                        "You linked it to this claim.".into(),
                    ),
                    step5(r),
                    cx.step6(src, obs),
                ],
                relevance: r.and_then(|r| r.decided),
                relevance_suggested: r.and_then(|r| r.suggested),
            });
        }
    }

    // Citations placed in papers.
    let mut styles_seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in &docs {
        if let Some(s) = &d.style {
            styles_seen.entry(s.clone()).or_default().push(d.name.clone());
            if CitationStyle::parse(s).is_some_and(|p| p != style) {
                findings.push(finding(
                    "inconsistent_style",
                    FindingSeverity::Attention,
                    format!(
                        "\u{201C}{}\u{201D} is set to {}, but this check uses {}.",
                        d.name,
                        CitationStyle::parse(s)
                            .map(|x| x.label())
                            .unwrap_or("another style"),
                        style.label()
                    ),
                    "Use one style for the whole paper: change the document's style or check in its style.",
                    Some(d.id.clone()),
                ));
            }
        }
        for c in &d.citations {
            if c.source_ids.is_empty() && c.evidence_ids.is_empty() {
                findings.push(finding(
                    "cited_not_listed",
                    FindingSeverity::Problem,
                    format!("A citation in \u{201C}{}\u{201D} points at no source.", d.name),
                    "Choose the source for this citation, or remove it.",
                    Some(d.id.clone()),
                ));
            }
            for sid in &c.source_ids {
                match cx.sources.get(sid) {
                    None => findings.push(finding(
                        "cited_not_listed",
                        FindingSeverity::Problem,
                        format!("A citation in \u{201C}{}\u{201D} points at a source that is not in the registry, so it cannot be in the reference list.", d.name),
                        "Add the source to the registry, or point the citation at the right one.",
                        Some(sid.clone()),
                    )),
                    Some(s) => {
                        cited.insert(sid.clone());
                        let e = c.evidence_ids.iter().filter_map(|x| cx.evidence.get(x)).find(|e| e.source_id.map(|i| i.to_string()).as_deref() == Some(sid));
                        let quote = e.is_some_and(|e| e.kind == EvidenceKind::Quote);
                        let has_page = c.locator.is_some() || e.and_then(|e| e.locator).and_then(|l| l.page).is_some();
                        if quote && !has_page {
                            findings.push(finding(
                                "missing_page",
                                FindingSeverity::Problem,
                                format!("A direct quotation in \u{201C}{}\u{201D} is cited without a page.", d.name),
                                "Add the page (or paragraph) to the citation.",
                                Some(d.id.clone()),
                            ));
                        }
                        let r = c.claim_id.as_ref().zip(e).and_then(|(cl, e)| rel.get(&(cl.clone(), e.id.to_string())));
                        let s4 = if c.claim_id.is_some() {
                            step(4, "Evidence associated with a claim", StepStatus::Done, false, "This citation names its claim.".into())
                        } else {
                            step(4, "Evidence associated with a claim", StepStatus::Attention, false, "This citation is not tied to a claim yet.".into())
                        };
                        units.push(CitationUnit {
                            claim_id: c.claim_id.as_deref().and_then(|x| x.parse::<Id<kinds::Claim>>().ok()),
                            claim_text: None,
                            evidence_id: e.map(|e| e.id),
                            evidence_text: e.map(|e| e.text.clone()),
                            source_id: Some(s.id),
                            in_text: cx.in_text(Some(s), e, c.locator.as_deref()),
                            origin: "document".into(),
                            steps: vec![
                                step(1, "Source identified", StepStatus::Done, false, format!("From \u{201C}{}\u{201D}.", s.fields.title.as_deref().unwrap_or("[no title]"))),
                                cx.step2(Some(s), false),
                                match e {
                                    Some(e) => cx.step3(Some(e)),
                                    None => step(3, "Evidence extracted", StepStatus::Attention, false, "The citation names a source but no captured evidence.".into()),
                                },
                                s4,
                                step5(r),
                                cx.step6(Some(s), false),
                            ],
                            relevance: r.and_then(|r| r.decided),
                            relevance_suggested: r.and_then(|r| r.suggested),
                        });
                    }
                }
            }
        }
    }
    // A figure placed in a paper credits its source: that source is cited (and listed).
    for d in &docs {
        for sid in &d.figure_sources {
            if cx.sources.contains_key(sid) {
                cited.insert(sid.clone());
            }
        }
    }
    if styles_seen.len() > 1 {
        let list = styles_seen.keys().cloned().collect::<Vec<_>>().join(", ");
        findings.push(finding(
            "inconsistent_style",
            FindingSeverity::Attention,
            format!("The project's documents use different styles ({list})."),
            "Use one citation style throughout a paper.",
            None,
        ));
    }

    // Per-source findings.
    for s in cx.sources.values() {
        let id = s.id.to_string();
        let title = s.fields.title.clone().unwrap_or_else(|| "[no title]".into());
        if let Some(d) = &s.fields.doi {
            if !doi_ok(d) {
                findings.push(finding(
                    "doi_format",
                    FindingSeverity::Problem,
                    format!("The DOI of \u{201C}{title}\u{201D} is not in the 10.xxxx/… form: {d}"),
                    "Copy the DOI exactly from the article's first page or the publisher's page.",
                    Some(id.clone()),
                ));
            }
        }
        if cited.contains(&id) && !s.marks.is_empty() {
            let words = crate::research::marks_words(&s.marks);
            findings.push(finding(
                "marked_source",
                FindingSeverity::Attention,
                format!("\u{201C}{title}\u{201D} is marked {words}."),
                if s.marks.contains(&csm::SourceMark::UserGenerated) {
                    "Cite it as evidence of what people write or say, not as an authority on the facts. Say in your text who wrote it and where."
                } else {
                    "Present it as one side of a dispute, and cite the other side too."
                },
                Some(id.clone()),
            ));
        }
        if !cited.contains(&id) {
            findings.push(finding(
                "never_cited",
                FindingSeverity::Attention,
                format!("\u{201C}{title}\u{201D} is in the registry but never cited."),
                "Cite it where you use it, or leave it out of the reference list.",
                Some(id.clone()),
            ));
        } else if let Some(e) = cx.bib.entry(&id) {
            if !e.formatted.complete() && e.formatted.listed {
                findings.push(finding(
                    "incomplete_reference",
                    FindingSeverity::Problem,
                    format!(
                        "The reference for \u{201C}{title}\u{201D} is missing: {}.",
                        e.formatted.missing.join(", ")
                    ),
                    "Fill in the missing fields from the source itself. Folio never guesses them.",
                    Some(id.clone()),
                ));
            }
        }
    }

    // Quotations in the papers that are not word for word in the source they cite (ADR-0044).
    findings.extend(crate::originality::quotation_findings(conn)?);

    let fully_checked = units
        .iter()
        .filter(|u| u.steps.iter().all(|s| s.status == StepStatus::Done))
        .count() as u32;
    let waiting_for_you = units
        .iter()
        .filter(|u| u.steps.iter().any(|s| s.yours && s.status == StepStatus::Waiting))
        .count() as u32;
    Ok(CitationCheck {
        style,
        units,
        findings,
        fully_checked,
        waiting_for_you,
    })
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(80).collect();
    if s.chars().count() > 80 {
        format!("{t}…")
    } else {
        t
    }
}

/// `references.list {style, cited_only}`: the reference list in a style. IEEE numbers follow the
/// order of first citation (papers, then claims); with `cited_only` sources never cited are left out.
pub fn references(
    conn: &Connection,
    style: CitationStyle,
    cited_only: bool,
) -> rusqlite::Result<Vec<ReferenceEntry>> {
    let (cx, docs, claims) = Ctx::load(conn, style)?;
    let mut cited: BTreeSet<String> = BTreeSet::new();
    for d in &docs {
        for c in &d.citations {
            cited.extend(c.source_ids.iter().cloned());
        }
        cited.extend(d.figure_sources.iter().cloned());
    }
    for c in &claims {
        for l in &c.links {
            if let LinkTarget::Evidence { id } = &l.target {
                if let Some(s) = cx.evidence.get(&id.to_string()).and_then(|e| e.source_id) {
                    cited.insert(s.to_string());
                }
            }
        }
    }
    let list: Vec<Source> = if cited_only {
        let order: Vec<&cite::Entry> = cx
            .bib
            .entries()
            .iter()
            .filter(|e| cited.contains(&e.key))
            .collect();
        order
            .iter()
            .filter_map(|e| cx.sources.get(&e.key))
            .map(to_cite)
            .collect()
    } else {
        cx.bib
            .entries()
            .iter()
            .filter_map(|e| cx.sources.get(&e.key))
            .map(to_cite)
            .collect()
    };
    let bib = Bibliography::new(style, &list);
    Ok(bib
        .entries()
        .iter()
        .filter_map(|e| {
            let s = cx.sources.get(&e.key)?;
            Some(ReferenceEntry {
                source_id: s.id,
                number: e.number,
                runs: e.formatted.runs.clone(),
                text: e.formatted.text(),
                in_text: bib.in_text(&e.key, None, false).unwrap_or_default(),
                missing: e.formatted.missing.clone(),
                listed: e.formatted.listed,
                marks: s.marks.clone(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doi_forms() {
        assert!(doi_ok("10.1234/abc.def"));
        assert!(doi_ok("10.1000.10/xyz(2)"));
        assert!(!doi_ok("10.12/x"));
        assert!(!doi_ok("https://doi.org/10.1234/x"));
        assert!(!doi_ok("10.1234/"));
        assert!(!doi_ok("10.1234/a b"));
    }

    #[test]
    fn locators() {
        assert_eq!(parse_locator("12"), Locator::Page("12".into()));
        assert_eq!(parse_locator("pp. 3-4"), Locator::Page("3-4".into()));
        assert_eq!(parse_locator("para. 4"), Locator::Paragraph("4".into()));
        assert_eq!(parse_locator("Discussion"), Locator::Section("Discussion".into()));
    }

    #[test]
    fn finds_citation_nodes_in_order() {
        let body = json!({"type":"doc","content":[
            {"type":"paragraph","attrs":{"segmentId":"a"},"content":[
                {"type":"text","text":"Reefs bleach "},
                {"type":"citation","attrs":{"citationId":"c1","claimId":null,"evidenceIds":[],"sourceIds":["s1"],"locator":"7"}}]},
            {"type":"blockquote","content":[{"type":"paragraph","content":[
                {"type":"citation","attrs":{"citationId":"c2","claimId":"k","evidenceIds":["e"],"sourceIds":["s2"],"locator":null}}]}]}
        ]});
        let c = citations_in_body("d", "Paper", &body);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].source_ids, vec!["s1"]);
        assert_eq!(c[0].locator.as_deref(), Some("7"));
        assert_eq!(c[1].claim_id.as_deref(), Some("k"));
        assert_eq!(c[1].locator, None);
    }
}
