//! `stylechange` domain module (ADR-0067): what changing a paper's citation style would change,
//! the change itself (recorded with the style it replaced, so it can be switched back), and
//! citations typed by hand turned into citations of a source when the student confirms.
//!
//! The preview reads the paper as the export does (a citation of evidence takes the evidence's
//! page and source) and formats every citation and reference in both styles with `crates/cite`.
//! What the new style needs and a source lacks is reported in the engine's words; nothing is
//! filled in. Hand-typed citations are found by stated patterns ("(Author, Year[, p. N])",
//! "Author (Year)", with "et al.", "and" and "&"), never guessed from anything else.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use cite::{Bibliography, Locator, Source};
use csm::{
    kinds, ChangeStyle, CitationChange, CitationStyle, DocumentStyle, ErrorCode, ErrorEnvelope, EvidenceKind,
    Id, LayoutChange, LinkTypedCitation, ReferenceChange, StyleNeed, StylePreview, TypedCitation,
};

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};
use crate::sourcemgr::{fold, snippet_of, uses_in_body};

pub const CHANGE_STYLE: &str = "document.change_style";
pub const LINK_TYPED: &str = "document.link_typed_citation";

/// Only the student changes the paper's style or links a citation.
pub fn grant(policy: &mut Policy) {
    policy.grant(CHANGE_STYLE, &[ActorClass::User]);
    policy.grant(LINK_TYPED, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 2] =
        [(CHANGE_STYLE, change_style), (LINK_TYPED, link_typed)];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

/// The citation style a paper style formats with (Chicago 17 papers are author-date).
pub fn citation_style(s: DocumentStyle) -> CitationStyle {
    match s {
        DocumentStyle::Apa7 => CitationStyle::Apa7,
        DocumentStyle::Mla9 => CitationStyle::Mla9,
        DocumentStyle::Chicago17 => CitationStyle::Chicago17AuthorDate,
        DocumentStyle::Ieee => CitationStyle::Ieee,
    }
}

pub fn style_code(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 => "apa7",
        DocumentStyle::Mla9 => "mla9",
        DocumentStyle::Chicago17 => "chicago17",
        DocumentStyle::Ieee => "ieee",
    }
}

// ---------------------------------------------------------------------------------------------
// Hand-typed citations

/// Words that look like a name before a year but are not authors ("(March 2020)").
const NOT_NAMES: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "Spring",
    "Summer",
    "Fall",
    "Autumn",
    "Winter",
    "Table",
    "Figure",
    "Fig",
    "Chapter",
    "Section",
    "Page",
    "Since",
    "Before",
    "After",
    "In",
    "From",
    "Until",
    "By",
    "Around",
    "About",
    "Circa",
    "Year",
    "Version",
];

fn starts(c: &[char], i: usize, s: &str) -> bool {
    let n = s.chars().count();
    i + n <= c.len() && c[i..i + n].iter().copied().eq(s.chars())
}

/// A capitalised name ("Lindqvist", "O'Neil", "García-López"); its end.
fn name(c: &[char], i: usize) -> Option<usize> {
    if !c.get(i)?.is_uppercase() {
        return None;
    }
    let mut j = i + 1;
    while j < c.len() && (c[j].is_alphabetic() || matches!(c[j], '\'' | '’' | '-')) {
        j += 1;
    }
    let word: String = c[i..j].iter().collect();
    (j - i >= 2 && !NOT_NAMES.contains(&word.as_str())).then_some(j)
}

/// One or more names: "A", "A et al.", "A and B", "A & B", "A, B, and C"; its end.
fn names(c: &[char], i: usize) -> Option<usize> {
    let mut j = name(c, i)?;
    'more: loop {
        if starts(c, j, " et al.") {
            return Some(j + 7);
        }
        for sep in [", and ", ", & ", " and ", " & ", ", "] {
            if starts(c, j, sep) {
                if let Some(e) = name(c, j + sep.chars().count()) {
                    j = e;
                    continue 'more;
                }
            }
        }
        return Some(j);
    }
}

/// A year (1500–2099, maybe with a letter: "2024a") or "n.d."; its end.
fn year(c: &[char], i: usize) -> Option<usize> {
    if starts(c, i, "n.d.") {
        return Some(i + 4);
    }
    let d: String = c.get(i..i + 4)?.iter().collect();
    let y: u32 = d.parse().ok()?;
    if !(1500..=2099).contains(&y) || !d.chars().all(|x| x.is_ascii_digit()) {
        return None;
    }
    let mut j = i + 4;
    if c.get(j).is_some_and(|x| x.is_ascii_lowercase()) && !c.get(j + 1).is_some_and(|x| x.is_alphanumeric())
    {
        j += 1;
    }
    (!c.get(j).is_some_and(|x| x.is_alphanumeric())).then_some(j)
}

/// ", p. 3" or ", pp. 3–4"; its end and the page.
fn page(c: &[char], i: usize) -> Option<(usize, String)> {
    let mut j = if starts(c, i, ", pp.") {
        i + 5
    } else if starts(c, i, ", p.") {
        i + 4
    } else {
        return None;
    };
    while c.get(j) == Some(&' ') {
        j += 1;
    }
    let s = j;
    while j < c.len() && (c[j].is_ascii_digit() || matches!(c[j], '-' | '–')) {
        j += 1;
    }
    (j > s && c[s].is_ascii_digit()).then(|| (j, c[s..j].iter().collect()))
}

/// One citation typed by hand in a run of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub narrative: bool,
    pub names: String,
    pub year: String,
    pub page: Option<String>,
}

/// Citations typed by hand in `text`, by the stated patterns, in order.
pub fn typed_in(text: &str) -> Vec<Typed> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let word_start = i == 0 || !c[i - 1].is_alphanumeric();
        let found = if c[i] == '(' {
            // (Names, Year[, p. N])  or  (Names Year[, p. N])
            names(&c, i + 1).and_then(|ne| {
                let mut j = ne;
                if c.get(j) == Some(&',') {
                    j += 1;
                }
                if c.get(j) != Some(&' ') {
                    return None;
                }
                let ye = year(&c, j + 1)?;
                let (e, pg) = match page(&c, ye) {
                    Some((e, p)) => (e, Some(p)),
                    None => (ye, None),
                };
                (c.get(e) == Some(&')')).then(|| Typed {
                    start: i,
                    end: e + 1,
                    text: c[i..=e].iter().collect(),
                    narrative: false,
                    names: c[i + 1..ne].iter().collect(),
                    year: c[j + 1..ye].iter().collect(),
                    page: pg,
                })
            })
        } else if word_start && c[i].is_uppercase() {
            // Names (Year[, p. N])
            names(&c, i).and_then(|ne| {
                if !starts(&c, ne, " (") {
                    return None;
                }
                let ye = year(&c, ne + 2)?;
                let (e, pg) = match page(&c, ye) {
                    Some((e, p)) => (e, Some(p)),
                    None => (ye, None),
                };
                (c.get(e) == Some(&')')).then(|| Typed {
                    start: i,
                    end: e + 1,
                    text: c[i..=e].iter().collect(),
                    narrative: true,
                    names: c[i..ne].iter().collect(),
                    year: c[ne + 2..ye].iter().collect(),
                    page: pg,
                })
            })
        } else {
            None
        };
        match found {
            Some(t) => {
                i = t.end;
                out.push(t);
            }
            None => i += 1,
        }
    }
    out
}

/// The text nodes of a block, in order (their positions in the block's content tree).
fn text_nodes(block: &Value) -> Vec<(Vec<usize>, String)> {
    fn go(v: &Value, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, String)>) {
        if v.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(t) = v.get("text").and_then(Value::as_str) {
                out.push((path.clone(), t.to_string()));
            }
            return;
        }
        for (k, c) in v
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            path.push(k);
            go(c, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    go(block, &mut Vec::new(), &mut out);
    out
}

/// Blocks that carry a segment id and hold text directly (paragraphs, headings, captions…).
fn text_blocks(body: &Value) -> Vec<(String, Vec<usize>)> {
    fn go(v: &Value, path: &mut Vec<usize>, out: &mut Vec<(String, Vec<usize>)>) {
        let kids = v.get("content").and_then(Value::as_array);
        if let Some(seg) = v.pointer("/attrs/segmentId").and_then(Value::as_str) {
            if kids.is_some_and(|k| {
                k.iter()
                    .any(|x| x.get("type").and_then(Value::as_str) == Some("text"))
            }) {
                out.push((seg.to_string(), path.clone()));
                return;
            }
        }
        for (k, c) in kids.into_iter().flatten().enumerate() {
            path.push(k);
            go(c, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    go(body, &mut Vec::new(), &mut out);
    out
}

fn at<'a>(v: &'a Value, path: &[usize]) -> Option<&'a Value> {
    path.iter().try_fold(v, |n, k| n.get("content")?.get(*k))
}
fn at_mut<'a>(v: &'a mut Value, path: &[usize]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |n, k| n.get_mut("content")?.get_mut(*k))
}

/// Every hand-typed citation in a body: (segment, typed, occurrence of its words in the block).
fn typed_in_body(body: &Value) -> Vec<(String, Typed, u32, String)> {
    let mut out = Vec::new();
    for (seg, path) in text_blocks(body) {
        let Some(block) = at(body, &path) else { continue };
        let snippet = snippet_of(block);
        let mut seen: HashMap<String, u32> = HashMap::new();
        for (_, t) in text_nodes(block) {
            for found in typed_in(&t) {
                let n = seen.entry(found.text.clone()).or_insert(0);
                out.push((seg.clone(), found, *n, snippet.clone()));
                *n += 1;
            }
        }
    }
    out
}

/// Sources whose first author's family name matches the first typed name and whose year matches
/// (accents and case ignored); by name alone when no year matches.
fn candidates(sources: &[csm::SourceView], t: &Typed) -> Vec<String> {
    let first: String = fold(
        t.names
            .split([',', ' ', '&'])
            .find(|w| !w.is_empty())
            .unwrap_or(""),
    );
    let by_name: Vec<&csm::SourceView> = sources
        .iter()
        .filter(|s| {
            s.fields
                .authors
                .first()
                .is_some_and(|a| fold(a.family.trim()) == first)
        })
        .collect();
    let y = t.year.get(..4).unwrap_or("");
    let by_year: Vec<String> = by_name
        .iter()
        .filter(|s| s.fields.issued.as_deref().and_then(|d| d.get(..4)) == Some(y))
        .map(|s| s.id.to_string())
        .collect();
    if by_year.is_empty() {
        by_name.iter().map(|s| s.id.to_string()).collect()
    } else {
        by_year
    }
}

// ---------------------------------------------------------------------------------------------
// The preview

fn parse_locator(s: &str) -> Locator {
    crate::citecheck::parse_locator(s)
}

/// A citation's words in a style, as the export writes them.
fn cite_text(bib: &Bibliography, known: &HashSet<String>, ids: &[String], locator: Option<&str>) -> String {
    let ieee = bib.style() == CitationStyle::Ieee;
    if ids.is_empty() || ids.iter().any(|i| !known.contains(i)) {
        return if ieee {
            "[missing source]"
        } else {
            "(missing source)"
        }
        .to_string();
    }
    let loc = if ids.len() == 1 {
        locator.map(parse_locator)
    } else {
        None
    };
    let each: Vec<String> = ids
        .iter()
        .filter_map(|id| bib.in_text(id, loc.as_ref(), false))
        .collect();
    if each.len() == 1 {
        each[0].clone()
    } else if ieee {
        each.join(", ")
    } else {
        let inner: Vec<&str> = each
            .iter()
            .map(|s| s.trim_start_matches('(').trim_end_matches(')'))
            .collect();
        format!("({})", inner.join("; "))
    }
}

fn runs_of(bib: &Bibliography, key: &str) -> Vec<csm::TextRun> {
    let Some(e) = bib.entry(key) else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    if let Some(n) = e.number {
        runs.push(csm::TextRun {
            text: format!("[{n}] "),
            italic: false,
        });
    }
    runs.extend(e.formatted.runs.iter().cloned());
    runs
}

fn heading(s: DocumentStyle) -> &'static str {
    if s == DocumentStyle::Mla9 {
        "Works Cited"
    } else {
        "References"
    }
}
fn title_page(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 => "apa_title_page",
        DocumentStyle::Mla9 => "mla_heading",
        DocumentStyle::Chicago17 => "chicago_title_page",
        DocumentStyle::Ieee => "ieee_title_block",
    }
}
fn form(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 | DocumentStyle::Chicago17 => "author_date",
        DocumentStyle::Mla9 => "author_page",
        DocumentStyle::Ieee => "numbered",
    }
}
fn header(s: DocumentStyle) -> &'static str {
    if s == DocumentStyle::Mla9 {
        "surname_page"
    } else {
        "page_number"
    }
}
fn short(s: DocumentStyle) -> &'static str {
    match s {
        DocumentStyle::Apa7 => "apa",
        DocumentStyle::Mla9 => "mla",
        DocumentStyle::Chicago17 => "chicago",
        DocumentStyle::Ieee => "ieee",
    }
}

/// The layout changes between two paper styles, by key.
pub fn layout_changes(from: DocumentStyle, to: DocumentStyle) -> Vec<LayoutChange> {
    let mut out = Vec::new();
    let mut add = |key: &str, b: &str, a: &str| {
        if b != a {
            out.push(LayoutChange {
                key: key.into(),
                before: b.into(),
                after: a.into(),
            });
        }
    };
    add("reference_heading", heading(from), heading(to));
    add("title_page", title_page(from), title_page(to));
    add("citation_form", form(from), form(to));
    add("headings", short(from), short(to));
    add("running_head", header(from), header(to));
    out
}

/// What changing paper `id` to style `to` would change. `None` when there is no such paper.
pub fn preview(
    conn: &Connection,
    id: Id<kinds::Document>,
    to: DocumentStyle,
) -> rusqlite::Result<Option<StylePreview>> {
    let Some(d) = crate::documents::get(conn, id)? else {
        return Ok(None);
    };
    let from = d.settings.style;
    let body = crate::citecheck::with_evidence_places(conn, &d.body)?;
    let sources = crate::research::sources(conn)?;
    let by_id: HashMap<String, &csm::SourceView> = sources.iter().map(|s| (s.id.to_string(), s)).collect();
    let uses = uses_in_body(&id.to_string(), &d.summary.name, &body);
    // Cited sources in the order they first appear (IEEE numbers them so).
    let mut order: Vec<String> = Vec::new();
    for u in &uses {
        for s in &u.source_ids {
            if by_id.contains_key(s) && !order.contains(s) {
                order.push(s.clone());
            }
        }
    }
    let cited: Vec<Source> = order
        .iter()
        .map(|k| Source {
            key: k.clone(),
            kind: by_id[k].kind,
            fields: by_id[k].fields.clone(),
        })
        .collect();
    let known: HashSet<String> = order.iter().cloned().collect();
    let (cf, ct) = (citation_style(from), citation_style(to));
    let (bf, bt) = (Bibliography::new(cf, &cited), Bibliography::new(ct, &cited));
    let quotes: HashSet<String> = crate::research::evidence(conn, None)?
        .into_iter()
        .filter(|e| e.kind == EvidenceKind::Quote)
        .map(|e| e.id.to_string())
        .collect();
    let mut citations = Vec::new();
    let mut needs = Vec::new();
    for u in uses.iter().filter(|u| u.kind == "citation") {
        let before = cite_text(&bf, &known, &u.source_ids, u.locator.as_deref());
        let after = cite_text(&bt, &known, &u.source_ids, u.locator.as_deref());
        if u.locator.is_none() && u.evidence_ids.iter().any(|e| quotes.contains(e)) {
            let s = u.source_ids.first();
            needs.push(StyleNeed {
                kind: "page".into(),
                source_id: s.cloned(),
                title: s
                    .and_then(|s| by_id.get(s))
                    .and_then(|v| v.fields.title.clone())
                    .unwrap_or_else(|| "[no title]".into()),
                what: "page number".into(),
                segment_id: u.segment_id.clone(),
            });
        }
        citations.push(CitationChange {
            citation_id: u.citation_id.clone(),
            segment_id: u.segment_id.clone(),
            changed: before != after,
            before,
            after,
            snippet: u.snippet.clone(),
        });
    }
    let mut references = Vec::new();
    for s in &cited {
        let (b, a) = (runs_of(&bf, &s.key), runs_of(&bt, &s.key));
        let listed = bt.entry(&s.key).is_some_and(|e| e.formatted.listed);
        let changed = cite::plain(&b) != cite::plain(&a);
        references.push(ReferenceChange {
            source_id: s.key.clone(),
            before: b,
            after: a,
            changed,
        });
        if listed {
            for what in cite::format(ct, s).missing {
                needs.push(StyleNeed {
                    kind: "field".into(),
                    source_id: Some(s.key.clone()),
                    title: s.fields.title.clone().unwrap_or_else(|| "[no title]".into()),
                    what,
                    segment_id: None,
                });
            }
        }
    }
    let typed = typed_in_body(&d.body)
        .into_iter()
        .map(|(seg, t, occurrence, snippet)| TypedCitation {
            candidates: candidates(&sources, &t),
            segment_id: seg,
            text: t.text,
            occurrence,
            narrative: t.narrative,
            names: t.names,
            year: t.year,
            page: t.page,
            snippet,
        })
        .collect();
    let changed = (citations.iter().filter(|c| c.changed).count()
        + references.iter().filter(|r| r.changed).count()) as u32;
    Ok(Some(StylePreview {
        document_id: id.to_string(),
        revision: d.summary.revision,
        from,
        to,
        citations,
        references,
        changed,
        needs,
        typed,
        layout: layout_changes(from, to),
        notes_on_export: to == DocumentStyle::Chicago17,
    }))
}

/// The paper's style changes, newest first: (from, to, places changed, when).
pub fn style_changes(conn: &Connection, id: Id<kinds::Document>) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT from_style, to_style, changed, at FROM style_changes WHERE document_id = ?1 ORDER BY seq DESC LIMIT 20",
    )?;
    let rows = st.query_map([id.to_string()], |r| {
        Ok(json!({ "from": r.get::<_, String>(0)?, "to": r.get::<_, String>(1)?, "changed": r.get::<_, i64>(2)?, "at": r.get::<_, i64>(3)? }))
    })?;
    rows.collect()
}

// ---------------------------------------------------------------------------------------------
// Commands

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "style change failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}

/// The paper the command targets, at the revision the student saw.
fn paper(ctx: &HandlerCtx<'_>) -> Result<csm::DocumentView, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which paper this is for."))?;
    let id: Id<kinds::Document> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a paper."))?;
    let d = crate::documents::get(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That paper does not exist. Nothing was changed.",
            )
        })?;
    if t.expected_revision != Some(d.summary.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This paper changed since the preview was made. Nothing was changed; look at the preview again.",
        ));
    }
    if d.summary.status == csm::DocumentStatus::Archived {
        return Err(invalid(
            ctx,
            "This paper is archived; restore it from the archive first.",
        ));
    }
    Ok(d)
}

fn change_style(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ChangeStyle = decode(ctx, payload)?;
    let d = paper(ctx)?;
    let from = d.settings.style;
    if from == p.style {
        return Err(invalid(ctx, "The paper already uses that style."));
    }
    let settings = csm::DocumentSettings {
        style: p.style,
        ..d.settings.clone()
    };
    let out = crate::documents::set_settings_for(ctx, &settings)?;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO style_changes (document_id, from_style, to_style, changed, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![d.summary.id.to_string(), style_code(from), style_code(p.style), p.changed, now],
        )
        .map_err(|e| storage(ctx, e))?;
    let revision = out
        .pointer("/summary/revision")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    ctx.emit(
        "citations.style_changed",
        Some(d.summary.id.to_string()),
        Some(csm::Revision(revision)),
        json!({ "document_id": d.summary.id, "from": style_code(from), "to": style_code(p.style),
                "changed": p.changed, "revision": revision }),
    );
    Ok(json!({ "document": out, "from": from, "to": p.style }))
}

fn link_typed(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: LinkTypedCitation = decode(ctx, payload)?;
    let d = paper(ctx)?;
    let source = crate::research::source(ctx.tx(), p.source_id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That source is not in this project. Nothing was changed.",
            )
        })?;
    let merged: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM source_merges WHERE merged_id = ?1)",
            [source.id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if merged {
        return Err(invalid(
            ctx,
            "That source was merged into another; cite the kept one.",
        ));
    }
    let locator = match p.locator.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        None => None,
        Some(l) if l.chars().count() <= 40 && !l.chars().any(char::is_control) => Some(l.to_string()),
        Some(_) => return Err(invalid(ctx, "That page is not one Folio can keep.")),
    };
    // It must be one Folio found, at that place: nothing else in the paper is changed.
    let found = typed_in_body(&d.body)
        .into_iter()
        .any(|(seg, t, n, _)| seg == p.segment_id && t.text == p.text && n == p.occurrence);
    if !found {
        return Err(invalid(
            ctx,
            "That citation is no longer in the paragraph as typed.",
        ));
    }
    let mut body = d.body.clone();
    let path = text_blocks(&body)
        .into_iter()
        .find(|(s, _)| *s == p.segment_id)
        .map(|(_, path)| path)
        .ok_or_else(|| invalid(ctx, "That paragraph is not in the paper."))?;
    let block = at_mut(&mut body, &path).ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "block"))?;
    // Find the text node holding that occurrence.
    let mut left = p.occurrence;
    let mut hit: Option<(Vec<usize>, usize, usize)> = None;
    for (np, t) in text_nodes(block) {
        for f in typed_in(&t) {
            if f.text == p.text {
                if left == 0 {
                    hit = Some((np.clone(), f.start, f.end));
                    break;
                }
                left -= 1;
            }
        }
        if hit.is_some() {
            break;
        }
    }
    let (np, start, end) =
        hit.ok_or_else(|| invalid(ctx, "That citation is no longer in the paragraph as typed."))?;
    let (parent_path, idx) = np.split_at(np.len() - 1);
    let parent =
        at_mut(block, parent_path).ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "parent"))?;
    let kids = parent
        .get_mut("content")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "content"))?;
    let node = kids[idx[0]].clone();
    let chars: Vec<char> = node["text"].as_str().unwrap_or("").chars().collect();
    let piece = |a: usize, b: usize| -> Option<Value> {
        (a < b).then(|| {
            let mut n = node.clone();
            n["text"] = json!(chars[a..b].iter().collect::<String>());
            n
        })
    };
    let citation_id: Id<kinds::Citation> = Id::new();
    let cite = json!({ "type": "citation", "attrs": {
        "citationId": citation_id, "claimId": null, "evidenceIds": [], "sourceIds": [source.id], "locator": locator,
    } });
    // A space typed before the parenthesis stays; the citation brings its own words.
    let mut with: Vec<Value> = Vec::new();
    with.extend(piece(0, start));
    with.push(cite);
    with.extend(piece(end, chars.len()));
    kids.splice(idx[0]..=idx[0], with);
    let revision = crate::documents::write_rewritten(ctx, d.summary.id, "citation_linked", &body)?;
    ctx.emit(
        "citation.typed_linked",
        Some(d.summary.id.to_string()),
        Some(csm::Revision(revision)),
        json!({ "document_id": d.summary.id, "segment_id": p.segment_id, "typed": p.text,
                "source_id": source.id, "citation_id": citation_id, "locator": locator, "revision": revision }),
    );
    Ok(json!({ "revision": revision, "citation_id": citation_id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &str) -> Vec<(String, bool, Option<String>)> {
        typed_in(s)
            .into_iter()
            .map(|t| (t.text, t.narrative, t.page))
            .collect()
    }

    #[test]
    fn finds_parenthetical_and_narrative_citations() {
        assert_eq!(
            texts("As shown (Lindqvist, 2024, p. 3), and Okafor and Lee (2021) agree."),
            vec![
                ("(Lindqvist, 2024, p. 3)".into(), false, Some("3".into())),
                ("Okafor and Lee (2021)".into(), true, None),
            ]
        );
        assert_eq!(texts("(Smith et al., 2019a)")[0].0, "(Smith et al., 2019a)");
        assert_eq!(
            texts("(García-López & O'Neil 2020, pp. 4–6)")[0].2.as_deref(),
            Some("4–6")
        );
        assert_eq!(texts("Brown (n.d.) disagrees")[0].0, "Brown (n.d.)");
    }

    #[test]
    fn dates_and_labels_are_not_citations() {
        assert!(texts("It began (March 2020) and Table (2021) lists it.").is_empty());
        assert!(texts("In 2020 (the year) and (Smith, 20202)").is_empty());
        assert!(texts("lowercase (smith, 2020)").is_empty());
    }

    #[test]
    fn layout_changes_say_what_moves() {
        let c = layout_changes(DocumentStyle::Apa7, DocumentStyle::Mla9);
        let keys: Vec<&str> = c.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "reference_heading",
                "title_page",
                "citation_form",
                "headings",
                "running_head"
            ]
        );
        assert_eq!(c[0].after, "Works Cited");
        assert!(layout_changes(DocumentStyle::Apa7, DocumentStyle::Apa7).is_empty());
    }
}
