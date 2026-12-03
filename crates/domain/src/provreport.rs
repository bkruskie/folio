//! Deterministic reports from the record: the AI usage statement and the project provenance
//! report. No model writes any of it. Every figure is counted from recorded events or records;
//! what was not recorded is said to be unknown or not reported, never estimated.
//!
//! Tables written by other modules (the assistant's `ai_sessions`, the editor's `documents` and
//! segment events) are read when they are present; the report says so plainly when they are not.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension};

use csm::{RenderedReport, ReportLang, TimestampMs};

use crate::provenance::{milestones, source_use, work_summary};

/// One block of a report, rendered to Markdown and to HTML from the same content.
#[derive(Debug, Clone)]
pub enum Block {
    H(u8, String),
    P(String),
    Bullets(Vec<String>),
    Table(Vec<String>, Vec<Vec<String>>),
}

/// Markdown of the blocks. Text is escaped so nothing in a record can add structure.
pub fn markdown(blocks: &[Block]) -> String {
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('*', "\\*")
            .replace('_', "\\_")
            .replace('`', "\\`")
            .replace('|', "\\|")
            .replace('<', "&lt;")
            .replace('\n', " ")
    };
    let mut out = String::new();
    for b in blocks {
        match b {
            Block::H(l, t) => out.push_str(&format!("{} {}\n\n", "#".repeat(*l as usize), esc(t))),
            Block::P(t) => out.push_str(&format!("{}\n\n", esc(t))),
            Block::Bullets(items) => {
                for i in items {
                    out.push_str(&format!("- {}\n", esc(i)));
                }
                out.push('\n');
            }
            Block::Table(h, rows) => {
                out.push_str(&format!(
                    "| {} |\n",
                    h.iter().map(|c| esc(c)).collect::<Vec<_>>().join(" | ")
                ));
                out.push_str(&format!("|{}\n", "---|".repeat(h.len())));
                for r in rows {
                    out.push_str(&format!(
                        "| {} |\n",
                        r.iter().map(|c| esc(c)).collect::<Vec<_>>().join(" | ")
                    ));
                }
                out.push('\n');
            }
        }
    }
    out
}

/// A complete HTML document of the blocks, every text escaped.
pub fn html(title: &str, blocks: &[Block]) -> String {
    html_in(ReportLang::En, title, blocks)
}

/// As `html`, with the document's language set (ADR-0063).
pub fn html_in(lang: ReportLang, title: &str, blocks: &[Block]) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut out = format!(
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{font:15px/1.6 Georgia,serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#24211e}}\
table{{border-collapse:collapse;font:13px/1.4 system-ui,sans-serif}}td,th{{border-bottom:1px solid #ddd;padding:4px 8px;text-align:left}}\
h1,h2,h3{{font-family:system-ui,sans-serif}}</style></head><body>\n",
        lang.tag(),
        esc(title)
    );
    for b in blocks {
        match b {
            Block::H(l, t) => out.push_str(&format!("<h{l}>{}</h{l}>\n", esc(t))),
            Block::P(t) => out.push_str(&format!("<p>{}</p>\n", esc(t))),
            Block::Bullets(items) => {
                out.push_str("<ul>");
                for i in items {
                    out.push_str(&format!("<li>{}</li>", esc(i)));
                }
                out.push_str("</ul>\n");
            }
            Block::Table(h, rows) => {
                out.push_str("<table><thead><tr>");
                for c in h {
                    out.push_str(&format!("<th>{}</th>", esc(c)));
                }
                out.push_str("</tr></thead><tbody>");
                for r in rows {
                    out.push_str("<tr>");
                    for c in r {
                        out.push_str(&format!("<td>{}</td>", esc(c)));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>\n");
            }
        }
    }
    out.push_str("</body></html>\n");
    out
}

/// "1 h 12 min", "4 min", "under 1 min".
pub fn duration(ms: i64) -> String {
    let min = ms / 60_000;
    if min < 1 {
        return "under 1 min".into();
    }
    let (h, m) = (min / 60, min % 60);
    match (h, m) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `YYYY-MM-DD HH:MM UTC` from milliseconds since the epoch.
pub fn when(ms: TimestampMs) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        (rem % 3600) / 60
    )
}

fn has_table(conn: &Connection, t: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [t],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn column(conn: &Connection, table: &str, names: &[&'static str]) -> Option<&'static str> {
    let mut st = conn.prepare(&format!("PRAGMA table_info(\"{table}\")")).ok()?;
    let cols: Vec<String> = st.query_map([], |r| r.get(1)).ok()?.flatten().collect();
    names.iter().copied().find(|n| cols.iter().any(|c| c == n))
}

fn count(conn: &Connection, sql: &str) -> rusqlite::Result<i64> {
    conn.query_row(sql, [], |r| r.get(0))
}

/// An assistant message that holds no answer: the request failed before the model wrote anything
/// (for example, the model was not running). It is not an exchange with a model.
const NO_ANSWER: &str = "(error IS NOT NULL AND COALESCE(raw, '') = '')";

/// What the record says about AI use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiFacts {
    pub sessions: i64,
    /// (model, version or "version not reported", backend or "backend not reported", sessions).
    pub models: Vec<(String, String, String, i64)>,
    /// Inference time Folio measured around every request (always known for recorded exchanges).
    pub inference_ms: Option<i64>,
    /// Exchanges with a model (one question and its answer, or one figure reading).
    pub exchanges: i64,
    /// Totals of what runtimes reported; `None` when no exchange reported that figure. Exchanges
    /// that did not report are not counted — see the `*_unreported` counts — so these are never
    /// estimates, and "not reported" never becomes 0.
    pub tokens_in: Option<i64>,
    pub tokens_out: Option<i64>,
    pub tokens_in_unreported: i64,
    pub tokens_out_unreported: i64,
    /// Sessions with at least one exchange that did not report its tokens.
    pub sessions_tokens_unreported: i64,
    /// Kind of help (session mode, or the kind of proposal) → count.
    pub help: BTreeMap<String, i64>,
    /// Suggestion steps as recorded in the audit log (`ai.suggestion.<step>` → events).
    pub suggestions: BTreeMap<String, i64>,
    /// What became of each suggestion, from the assistant's own table.
    pub outcomes: SuggestionOutcomes,
    /// Glass Screen: every model reading of a figure, oldest first.
    pub figure_readings: Vec<FigureReadingFact>,
    pub incorporated_segments: i64,
    pub revised_after_incorporation: i64,
    pub deleted_sessions: i64,
    /// Sessions (not deleted) in which no model ever answered, e.g. because the model was not
    /// running: counted as sessions, so the statement says how many of them got no answer.
    pub unanswered_sessions: i64,
    /// Requests to a model that got no answer at all (not counted as exchanges).
    pub unanswered_requests: i64,
    /// Whether the assistant's own session table exists in this project.
    pub session_table: bool,
}

/// What became of the assistant's suggestions (one suggestion may count in several rows: it can
/// be accepted, then modified, then incorporated).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuggestionOutcomes {
    pub made: i64,
    pub accepted: i64,
    pub partly_accepted: i64,
    pub modified: i64,
    pub rejected: i64,
    pub incorporated: i64,
    pub undecided: i64,
}

/// One Glass Screen reading of a figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureReadingFact {
    pub at: TimestampMs,
    pub model: String,
    /// The figure's label ("Figure from x.pdf, page 3") and evidence id.
    pub figure: String,
    pub evidence_id: String,
    pub session_id: String,
    pub tokens_in: Option<i64>,
    pub tokens_out: Option<i64>,
}

fn mode_word(m: &str) -> String {
    match m {
        "vision" => "Glass Screen figure reading".into(),
        m => m.to_string(),
    }
}

/// Count AI use from the assistant's tables when present and from the record otherwise.
pub fn ai_facts(conn: &Connection) -> rusqlite::Result<AiFacts> {
    let session_table = has_table(conn, "ai_sessions");
    let mut f = AiFacts {
        sessions: count(
            conn,
            "SELECT COUNT(*) FROM audit WHERE event_type = 'ai.session.started'",
        )?,
        models: Vec::new(),
        inference_ms: None,
        exchanges: 0,
        tokens_in: None,
        tokens_out: None,
        tokens_in_unreported: 0,
        tokens_out_unreported: 0,
        sessions_tokens_unreported: 0,
        help: BTreeMap::new(),
        suggestions: BTreeMap::new(),
        outcomes: SuggestionOutcomes::default(),
        figure_readings: Vec::new(),
        incorporated_segments: 0,
        revised_after_incorporation: 0,
        deleted_sessions: count(
            conn,
            "SELECT COUNT(*) FROM audit WHERE event_type = 'ai.session.deleted'",
        )?,
        unanswered_sessions: 0,
        unanswered_requests: 0,
        session_table,
    };
    if session_table {
        f.sessions = f.sessions.max(count(conn, "SELECT COUNT(*) FROM ai_sessions")?);
        let model = column(conn, "ai_sessions", &["model_name", "model"]);
        let version = column(conn, "ai_sessions", &["model_version", "version"]);
        let backend = column(conn, "ai_sessions", &["backend", "runtime", "provider"]);
        if let Some(m) = model {
            let v = version.unwrap_or("NULL");
            let b = backend.unwrap_or("NULL");
            let mut st = conn.prepare(&format!(
                "SELECT {m}, {v}, {b}, COUNT(*) FROM ai_sessions GROUP BY {m}, {v}, {b} ORDER BY COUNT(*) DESC, {m}"
            ))?;
            f.models = st
                .query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "model not reported".into()),
                        r.get::<_, Option<String>>(1)?
                            .unwrap_or_else(|| "version not reported".into()),
                        r.get::<_, Option<String>>(2)?
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "backend not reported".into()),
                        r.get(3)?,
                    ))
                })?
                .collect::<Result<_, _>>()?;
        }
        if let Some(mode) = column(conn, "ai_sessions", &["mode", "purpose"]) {
            let mut st = conn.prepare(&format!(
                "SELECT {mode}, COUNT(*) FROM ai_sessions GROUP BY {mode}"
            ))?;
            for row in st.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?)))? {
                let (m, n) = row?;
                *f.help
                    .entry(m.map(|m| mode_word(&m)).unwrap_or_else(|| "unspecified".into()))
                    .or_default() += n;
            }
        }
    }
    // Exchanges, time and tokens, per exchange: a total is only ever a sum of reported figures,
    // and the exchanges that reported nothing are counted and named, never taken as zero.
    if has_table(conn, "ai_messages") {
        let (ex, ms, tin, tout, uin, uout, us): (i64, Option<i64>, Option<i64>, Option<i64>, i64, i64, i64) =
            conn.query_row(
                &format!(
                    "SELECT COUNT(*), SUM(elapsed_ms), SUM(prompt_tokens), SUM(completion_tokens),
                        COUNT(*) - COUNT(prompt_tokens), COUNT(*) - COUNT(completion_tokens),
                        COUNT(DISTINCT CASE WHEN prompt_tokens IS NULL OR completion_tokens IS NULL THEN session_id END)
                 FROM ai_messages WHERE role = 'assistant' AND NOT {NO_ANSWER}"
                ),
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )?;
        f.exchanges = ex;
        f.inference_ms = ms;
        f.tokens_in = tin;
        f.tokens_out = tout;
        f.tokens_in_unreported = uin;
        f.tokens_out_unreported = uout;
        f.sessions_tokens_unreported = us;
        f.unanswered_requests = count(
            conn,
            &format!("SELECT COUNT(*) FROM ai_messages WHERE role = 'assistant' AND {NO_ANSWER}"),
        )?;
        if session_table {
            f.unanswered_sessions = count(
                conn,
                &format!(
                    "SELECT COUNT(*) FROM ai_sessions s WHERE s.deleted_at IS NULL AND NOT EXISTS
                         (SELECT 1 FROM ai_messages m WHERE m.session_id = s.id AND m.role = 'assistant' AND NOT {NO_ANSWER})"
                ),
            )?;
        }
    }
    if has_table(conn, "ai_suggestions") {
        f.outcomes = conn.query_row(
            "SELECT COUNT(*),
                    COUNT(CASE WHEN span_start IS NULL AND state IN ('accepted','modified','incorporated') THEN 1 END),
                    COUNT(span_start),
                    COUNT(CASE WHEN EXISTS (SELECT 1 FROM audit a WHERE a.record_id = s.id
                                            AND a.event_type = 'ai.suggestion.modified') THEN 1 END),
                    COUNT(CASE WHEN state = 'rejected' THEN 1 END),
                    COUNT(CASE WHEN state = 'incorporated' THEN 1 END),
                    COUNT(CASE WHEN state IN ('generated','viewed') THEN 1 END)
             FROM ai_suggestions s",
            [],
            |r| {
                Ok(SuggestionOutcomes {
                    made: r.get(0)?,
                    accepted: r.get(1)?,
                    partly_accepted: r.get(2)?,
                    modified: r.get(3)?,
                    rejected: r.get(4)?,
                    incorporated: r.get(5)?,
                    undecided: r.get(6)?,
                })
            },
        )?;
    }
    if has_table(conn, "figure_readings") {
        let tokens = has_table(conn, "ai_messages");
        let mut st = conn.prepare(&format!(
            "SELECT r.at, r.model, COALESCE(e.text, 'figure'), r.evidence_id, r.session_id, {}
             FROM figure_readings r LEFT JOIN evidence e ON e.id = r.evidence_id ORDER BY r.seq",
            if tokens {
                "(SELECT prompt_tokens FROM ai_messages m WHERE m.session_id = r.session_id AND m.role = 'assistant' ORDER BY seq DESC LIMIT 1),
                 (SELECT completion_tokens FROM ai_messages m WHERE m.session_id = r.session_id AND m.role = 'assistant' ORDER BY seq DESC LIMIT 1)"
            } else {
                "NULL, NULL"
            }
        ))?;
        f.figure_readings = st
            .query_map([], |r| {
                Ok(FigureReadingFact {
                    at: r.get(0)?,
                    model: r.get(1)?,
                    figure: r.get(2)?,
                    evidence_id: r.get(3)?,
                    session_id: r.get(4)?,
                    tokens_in: r.get(5)?,
                    tokens_out: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
    }
    // What the assistant proposed, from the record (actor = assistant).
    let mut st = conn.prepare(
        "SELECT event_type, COUNT(*) FROM audit WHERE actor LIKE '%\"assistant\"%' GROUP BY event_type",
    )?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (t, n) = row?;
        let label = match t.as_str() {
            "evidence.proposed" => "proposed evidence",
            "claim.kind_suggested" => "suggested what kind of statement a claim is",
            "claim.link_proposed" => "proposed links between claims and evidence",
            "learning.position_change_suggested" => "noticed a possible change of position",
            "learning.connection_suggested" => "suggested connections between sources",
            _ => continue,
        };
        *f.help.entry(label.into()).or_default() += n;
    }
    let mut st = conn.prepare(
        "SELECT event_type, COUNT(*) FROM audit WHERE event_type LIKE 'ai.suggestion.%' GROUP BY event_type",
    )?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (t, n) = row?;
        f.suggestions
            .insert(t.trim_start_matches("ai.suggestion.").to_string(), n);
    }
    // Passages that took in an AI suggestion, and how many the student revised afterwards.
    let mut st = conn.prepare(
        "SELECT json_extract(payload, '$.segment_id'), MIN(seq) FROM audit
         WHERE event_type = 'ai.suggestion.incorporated' AND json_valid(payload) GROUP BY 1",
    )?;
    let inc: Vec<(Option<String>, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (seg, seq) in inc.into_iter().filter_map(|(s, q)| s.map(|s| (s, q))) {
        f.incorporated_segments += 1;
        let revised: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM audit WHERE seq > ?2 AND record_id = ?1 AND event_type = 'segment.edited' AND actor LIKE '%\"user\"%')",
            rusqlite::params![seg, seq],
            |r| r.get(0),
        )?;
        if revised {
            f.revised_after_incorporation += 1;
        }
    }
    Ok(f)
}

/// The token lines of the statement: totals of what was reported, and plainly how much was not.
fn token_lines(f: &AiFacts) -> Vec<String> {
    let line = |what: &str, total: Option<i64>, missing: i64| match total {
        None => format!("{what}: not reported"),
        Some(t) if missing == 0 => format!("{what}: {t} (reported for every exchange)"),
        Some(t) => format!(
            "{what}: {t} reported by {} of {} exchange(s); the other {missing} did not report it",
            f.exchanges - missing,
            f.exchanges
        ),
    };
    let mut out = vec![
        line("Tokens in", f.tokens_in, f.tokens_in_unreported),
        line("Tokens out", f.tokens_out, f.tokens_out_unreported),
    ];
    if f.sessions_tokens_unreported > 0 {
        out.push(format!(
            "{} session(s) include exchanges whose runtime reported no token counts. Those tokens are not reported, not zero: the totals above count only what was reported and are not estimates.",
            f.sessions_tokens_unreported
        ));
    }
    out
}

pub(crate) fn record_footer(conn: &Connection) -> rusqlite::Result<(Block, String, bool)> {
    let c = crate::audit::verify_chain(conn)?;
    // The chain covers the record's own rows; the project's tables are compared with it too, so
    // an edit made outside Folio to what this report reads is named (audit 2026-12).
    let data = crate::integrity::check(conn, crate::migrations::PROJECT)?;
    let intact = c.broken_at.is_none() && data.agrees();
    let text = if intact {
        format!(
            "Record: {} events, intact. Fingerprint {}. {} This report was written by Folio from recorded events only; it is not a certification of authorship.",
            c.rows,
            c.head,
            data.sentence()
        )
    } else if c.broken_at.is_none() {
        format!(
            "Record: {} events; its chain is intact, but {} Fingerprint {}.",
            c.rows,
            lower_first(&data.sentence()),
            c.head
        )
    } else {
        format!(
            "Record: altered at event {}. Figures after that point cannot be relied on. Fingerprint {}.",
            c.broken_at.unwrap_or(0),
            c.head
        )
    };
    Ok((Block::P(text), c.head, intact))
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

fn limits(conn: &Connection, now: TimestampMs) -> rusqlite::Result<Vec<String>> {
    let w = work_summary(conn, now)?;
    let mut out = vec![
        "Folio records activity inside Folio only. Work done in other programs is not seen.".to_string(),
    ];
    if w.pauses.is_empty() {
        out.push("Recording was never paused.".into());
    } else {
        out.push(format!(
            "Recording was paused {} time(s), {} in total; activity during pauses was not recorded.",
            w.pauses.len(),
            duration(w.paused_ms)
        ));
        for p in &w.pauses {
            out.push(format!(
                "Paused {} for {}{}.",
                when(p.started_at),
                duration(p.ended_at.unwrap_or(now) - p.started_at),
                p.reason
                    .as_deref()
                    .map(|r| format!(" (reason given: {r})"))
                    .unwrap_or_default()
            ));
        }
    }
    let ext = count(
        conn,
        "SELECT COUNT(*) FROM audit WHERE payload LIKE '%pasted_external%'",
    )?;
    if ext > 0 {
        out.push(format!("{ext} recorded change(s) contain text pasted from outside Folio; its origin is what the student declared or unknown."));
    }
    let unc = count(
        conn,
        "SELECT COUNT(*) FROM audit WHERE payload LIKE '%\"unclassified\"%'",
    )?;
    if unc > 0 {
        out.push(format!("{unc} recorded change(s) have an unclassified origin."));
    }
    let deleted = count(
        conn,
        "SELECT COUNT(*) FROM audit WHERE event_type = 'ai.session.deleted'",
    )?;
    if deleted > 0 {
        out.push(format!(
            "The student deleted {deleted} AI session(s); their content is gone, the fact is kept."
        ));
    }
    Ok(out)
}

/// A report's content before it is written as Markdown, HTML or PDF.
#[derive(Debug, Clone)]
pub struct Parts {
    pub title: String,
    pub blocks: Vec<Block>,
    /// The record's fingerprint (last hash of the chain) when the report was made.
    pub fingerprint: String,
    pub record_intact: bool,
}

impl Parts {
    fn render(self) -> RenderedReport {
        self.render_in(ReportLang::En)
    }

    fn render_in(self, lang: ReportLang) -> RenderedReport {
        RenderedReport {
            markdown: markdown(&self.blocks),
            html: html_in(lang, &self.title, &self.blocks),
            title: self.title,
            fingerprint: self.fingerprint,
            record_intact: self.record_intact,
        }
    }
}

/// A report in another language (ADR-0063): Folio's headings, table headers and fixed sentences
/// are translated; the student's and the sources' words (titles, notes, names, quotations) are
/// values and stay as they are. A sentence with no translation stays in English.
pub fn localize(parts: Parts, lang: ReportLang) -> Parts {
    if lang == ReportLang::En {
        return parts;
    }
    let tr = |s: &String| lang.translate(s);
    Parts {
        title: lang.translate(&parts.title),
        blocks: parts
            .blocks
            .iter()
            .map(|b| match b {
                Block::H(l, t) => Block::H(*l, tr(t)),
                Block::P(t) => Block::P(tr(t)),
                Block::Bullets(items) => Block::Bullets(items.iter().map(tr).collect()),
                // Header cells are Folio's words; body cells are recorded values.
                Block::Table(h, rows) => Block::Table(h.iter().map(tr).collect(), rows.clone()),
            })
            .collect(),
        fingerprint: parts.fingerprint,
        record_intact: parts.record_intact,
    }
}

/// The AI usage statement in a language.
pub fn ai_statement_in(
    conn: &Connection,
    project: &str,
    now: TimestampMs,
    lang: ReportLang,
) -> rusqlite::Result<RenderedReport> {
    ai_statement_parts(conn, project, now).map(|p| localize(p, lang).render_in(lang))
}

/// The project report in a language.
pub fn project_report_in(
    conn: &Connection,
    project: &str,
    now: TimestampMs,
    lang: ReportLang,
) -> rusqlite::Result<RenderedReport> {
    project_report_parts(conn, project, now).map(|p| localize(p, lang).render_in(lang))
}

/// The AI usage statement.
pub fn ai_statement(conn: &Connection, project: &str, now: TimestampMs) -> rusqlite::Result<RenderedReport> {
    ai_statement_parts(conn, project, now).map(Parts::render)
}

/// The AI usage statement's content (for the instructor PDF).
pub fn ai_statement_parts(conn: &Connection, project: &str, now: TimestampMs) -> rusqlite::Result<Parts> {
    let f = ai_facts(conn)?;
    let title = format!("Statement of AI use — {project}");
    let mut b = vec![Block::H(1, title.clone())];
    if f.sessions == 0 && f.help.is_empty() && f.suggestions.is_empty() {
        b.push(Block::P(
            "No AI sessions recorded. Folio recorded no use of its assistant in this project.".into(),
        ));
    } else {
        b.push(Block::H(2, "Models".into()));
        if f.models.is_empty() {
            b.push(Block::P(format!(
                "{} AI session(s) recorded; the model details were not recorded{}.",
                f.sessions,
                if f.session_table { "" } else { " in this project" }
            )));
        } else {
            b.push(Block::Table(
                vec![
                    "Model".into(),
                    "Version".into(),
                    "Runtime".into(),
                    "Sessions".into(),
                ],
                f.models
                    .iter()
                    .map(|(m, v, r, n)| vec![m.clone(), v.clone(), r.clone(), n.to_string()])
                    .collect(),
            ));
        }
        let mut usage = vec![
            if f.unanswered_sessions > 0 {
                format!(
                    "Sessions: {} ({} in which no model answered, for example because it was not running)",
                    f.sessions, f.unanswered_sessions
                )
            } else {
                format!("Sessions: {}", f.sessions)
            },
            if f.unanswered_requests > 0 {
                format!(
                    "Exchanges with a model: {} ({} more request(s) got no answer: the model could not be reached)",
                    f.exchanges, f.unanswered_requests
                )
            } else {
                format!("Exchanges with a model: {}", f.exchanges)
            },
            format!(
                "Inference time (measured by Folio around each request): {}",
                f.inference_ms
                    .map(duration)
                    .unwrap_or_else(|| "not reported".into())
            ),
        ];
        usage.extend(token_lines(&f));
        b.push(Block::Bullets(usage));
        b.push(Block::H(2, "Kinds of help".into()));
        b.push(if f.help.is_empty() {
            Block::P("Not recorded.".into())
        } else {
            Block::Bullets(f.help.iter().map(|(k, n)| format!("{k}: {n}")).collect())
        });
        b.push(Block::H(2, "Glass Screen: model readings of figures".into()));
        if f.figure_readings.is_empty() {
            b.push(Block::P("No figure was read by a vision model.".into()));
        } else {
            b.push(Block::Table(
                vec![
                    "When".into(),
                    "Figure".into(),
                    "Model".into(),
                    "Tokens in / out".into(),
                ],
                f.figure_readings
                    .iter()
                    .map(|r| {
                        let t = |v: Option<i64>| {
                            v.map(|n| n.to_string()).unwrap_or_else(|| "not reported".into())
                        };
                        vec![
                            when(r.at),
                            format!("{} ({})", r.figure, r.evidence_id),
                            r.model.clone(),
                            format!("{} / {}", t(r.tokens_in), t(r.tokens_out)),
                        ]
                    })
                    .collect(),
            ));
            b.push(Block::P("A model's reading of a figure is kept as a suggestion beside what Folio read in the figure and the student's own description. It is never used as a fact, and it can never become a statistic.".into()));
        }
        b.push(Block::H(
            2,
            "Suggestions and what the student did with them".into(),
        ));
        let o = &f.outcomes;
        b.push(if o.made == 0 {
            Block::P("No text suggestions recorded.".into())
        } else {
            Block::Bullets(vec![
                format!("Suggestions made by the assistant: {}", o.made),
                format!("Accepted in full: {}", o.accepted),
                format!("Partly accepted (the student kept part): {}", o.partly_accepted),
                format!("Changed by the student after accepting: {}", o.modified),
                format!("Rejected: {}", o.rejected),
                format!("Put into the paper: {}", o.incorporated),
                format!("No decision recorded: {}", o.undecided),
            ])
        });
        b.push(Block::P(if f.incorporated_segments == 0 {
            "No AI-suggested text was recorded as incorporated into the paper.".into()
        } else {
            format!(
                "AI-suggested text was incorporated into {} passage(s); the student later revised {} of them.",
                f.incorporated_segments, f.revised_after_incorporation
            )
        }));
    }
    // Code runs and Lean checks, with where each block's code came from (ADR-0049).
    b.extend(crate::compute::report_blocks(conn, false)?);
    // In a group project: AI use per person, from the record (ADR-0059).
    b.extend(crate::people::report_blocks(conn, true)?);
    b.push(Block::H(2, "Limits of this record".into()));
    b.push(Block::Bullets(limits(conn, now)?));
    let (footer, fingerprint, intact) = record_footer(conn)?;
    b.push(footer);
    Ok(Parts {
        title,
        blocks: b,
        fingerprint,
        record_intact: intact,
    })
}

fn milestone_word(k: csm::MilestoneKind) -> String {
    k.as_str().replace('_', " ")
}

/// The project provenance report: how the work was done, from the record.
pub fn project_report(
    conn: &Connection,
    project: &str,
    now: TimestampMs,
) -> rusqlite::Result<RenderedReport> {
    project_report_parts(conn, project, now).map(Parts::render)
}

/// The project provenance report's content (for the instructor PDF).
pub fn project_report_parts(conn: &Connection, project: &str, now: TimestampMs) -> rusqlite::Result<Parts> {
    let title = format!("How this project was made — {project}");
    let mut b = vec![Block::H(1, title.clone())];

    // 1. Approach: milestones in order.
    b.push(Block::H(2, "How the work proceeded".into()));
    let ms = milestones(conn)?;
    b.push(if ms.is_empty() {
        Block::P("No milestones recorded yet.".into())
    } else {
        Block::Bullets(
            ms.iter()
                .map(|m| {
                    format!(
                        "{} — {} ({}){}",
                        when(m.at),
                        milestone_word(m.kind),
                        if m.basis == csm::Basis::Observed {
                            "found in the record"
                        } else {
                            "marked by the student"
                        },
                        m.note.as_deref().map(|n| format!(": {n}")).unwrap_or_default()
                    )
                })
                .collect(),
        )
    });

    // 2. Research.
    b.push(Block::H(2, "Research".into()));
    let files = count(conn, "SELECT COUNT(*) FROM assets")?;
    let sources = count(conn, "SELECT COUNT(*) FROM sources")?;
    let mut ev_kinds = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT kind, COUNT(*) FROM evidence WHERE state = 'accepted' GROUP BY kind ORDER BY kind",
        )?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, n) = r?;
            ev_kinds.push(format!("{n} {k}"));
        }
    }
    let rejected = count(conn, "SELECT COUNT(*) FROM evidence WHERE state = 'rejected'")?;
    b.push(Block::Bullets(vec![
        format!("Files imported: {files}; sources registered: {sources}."),
        format!(
            "Evidence kept: {}.",
            if ev_kinds.is_empty() {
                "none".to_string()
            } else {
                ev_kinds.join(", ")
            }
        ),
        format!("Evidence rejected: {rejected} (kept with the reasons given)."),
    ]));
    let mut uses = source_use(conn)?;
    uses.sort_by_key(|u| std::cmp::Reverse((u.evidence + u.claims, u.opened)));
    if !uses.is_empty() {
        b.push(Block::H(3, "Sources by use".into()));
        b.push(Block::Table(
            vec![
                "File".into(),
                "Opened".into(),
                "Pages viewed".into(),
                "Evidence".into(),
                "Claims resting on it".into(),
                "Set aside".into(),
            ],
            uses.iter()
                .map(|u| {
                    vec![
                        u.name.clone(),
                        u.opened.to_string(),
                        u.pages_viewed.to_string(),
                        u.evidence.to_string(),
                        u.claims.to_string(),
                        u.set_aside.clone().unwrap_or_else(|| "—".into()),
                    ]
                })
                .collect(),
        ));
    }

    // 3. Argument: claims by kind, contested, gaps; positions over time.
    b.push(Block::H(2, "How the argument developed".into()));
    let claims = crate::claims::list(conn)?;
    let live: Vec<_> = claims.iter().filter(|c| !c.withdrawn).collect();
    let mut by_kind: BTreeMap<&str, i64> = BTreeMap::new();
    for c in &live {
        *by_kind.entry(c.kind.as_str()).or_default() += 1;
    }
    let supported = live
        .iter()
        .filter(|c| c.standing.evidence > 0 && c.standing.gaps.is_empty())
        .count();
    b.push(Block::Bullets(vec![
        format!(
            "Claims: {} ({}).",
            live.len(),
            if by_kind.is_empty() {
                "none".into()
            } else {
                by_kind
                    .iter()
                    .map(|(k, n)| format!("{n} {k}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ),
        format!("Claims resting on accepted evidence with nothing missing: {supported}."),
        format!(
            "Contested claims (an accepted challenge is listed): {}.",
            live.iter().filter(|c| c.standing.contested).count()
        ),
        format!(
            "Claims still showing gaps: {}.",
            live.iter().filter(|c| !c.standing.gaps.is_empty()).count()
        ),
        format!("Claims withdrawn by the student: {}.", claims.len() - live.len()),
    ]));
    let learning = crate::learning::view(conn)?;
    let positions: Vec<_> = learning
        .entries
        .iter()
        .filter(|e| e.kind == csm::LearningKind::Position)
        .collect();
    b.push(Block::H(3, "Positions recorded by the student".into()));
    b.push(if positions.is_empty() {
        Block::P("The student recorded no position snapshots.".into())
    } else {
        Block::Bullets(
            positions
                .iter()
                .map(|p| format!("{}: {}", when(p.created_at), p.text))
                .collect(),
        )
    });

    // 4. Writing.
    b.push(Block::H(2, "Writing".into()));
    let segment_events = count(
        conn,
        "SELECT COUNT(*) FROM audit WHERE event_type LIKE 'segment.%'",
    )?;
    let saves = count(
        conn,
        "SELECT COUNT(*) FROM audit WHERE event_type = 'document.saved'",
    )?;
    b.push(Block::P(if saves == 0 && segment_events == 0 {
        "No writing has been recorded in Folio's editor for this project.".into()
    } else {
        format!("{saves} save(s) of the paper and {segment_events} recorded passage change(s). The history of any passage can be traced from the paper.")
    }));

    // 5. AI.
    b.push(Block::H(2, "AI use".into()));
    let f = ai_facts(conn)?;
    b.push(Block::P(if f.sessions == 0 && f.help.is_empty() {
        "No AI sessions recorded.".into()
    } else {
        format!(
            "{} AI session(s). AI-suggested text incorporated into {} passage(s), {} later revised by the student. See the statement of AI use for detail.",
            f.sessions, f.incorporated_segments, f.revised_after_incorporation
        )
    }));

    // 6. Learning.
    b.push(Block::H(2, "What the student recorded learning".into()));
    let n = |k: csm::LearningKind| learning.entries.iter().filter(|e| e.kind == k).count();
    let open_q = learning
        .questions
        .iter()
        .filter(|q| q.status == csm::QuestionStatus::Open)
        .count();
    b.push(Block::Bullets(vec![
        format!(
            "Concepts in the student's own words: {}{}",
            learning.concepts.len(),
            if learning.concepts.is_empty() {
                String::new()
            } else {
                format!(
                    " ({})",
                    learning
                        .concepts
                        .iter()
                        .map(|c| c.term.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        ),
        format!(
            "Reflections: {}; misconceptions corrected: {}.",
            n(csm::LearningKind::Reflection),
            n(csm::LearningKind::Misconception)
        ),
        format!(
            "Self-checks written: {} (self-checks, not grades).",
            n(csm::LearningKind::SelfCheck)
        ),
        format!(
            "Questions: {} open, {} answered, {} dropped.",
            open_q,
            learning
                .questions
                .iter()
                .filter(|q| q.status == csm::QuestionStatus::Answered)
                .count(),
            learning
                .questions
                .iter()
                .filter(|q| q.status == csm::QuestionStatus::Dropped)
                .count()
        ),
    ]));

    // 7. Work.
    b.push(Block::H(2, "Recorded activity".into()));
    let w = work_summary(conn, now)?;
    let mut work = vec![format!(
        "Active time recorded: {} over {} session(s) (gaps longer than {} are not counted).",
        duration(w.active_ms),
        w.sessions.len(),
        duration(w.idle_threshold_ms)
    )];
    for k in &w.by_kind {
        work.push(format!("{}: {}", k.kind.as_str(), duration(k.active_ms)));
    }
    if let (Some(a), Some(z)) = (w.first_activity_at, w.last_activity_at) {
        work.push(format!(
            "First and last recorded activity: {} and {}.",
            when(a),
            when(z)
        ));
    }
    work.push("Time is a record of activity, not a measure of effort or ability.".into());
    b.push(Block::Bullets(work));

    // 8. Originality checks of the papers (stored reports; ADR-0044).
    b.extend(crate::originality::instructor_blocks(conn)?);

    // Code runs and Lean checks, with where each block's code came from (ADR-0049).
    b.extend(crate::compute::report_blocks(conn, false)?);
    // The learning review, only when the student chose to include it.
    b.extend(crate::knowledge::report_blocks(conn)?);
    // In a group project: contributions per person and the hand-offs (ADR-0059).
    b.extend(crate::people::report_blocks(conn, false)?);
    b.push(Block::H(2, "Limits of this record".into()));
    b.push(Block::Bullets(limits(conn, now)?));
    let (footer, fingerprint, intact) = record_footer(conn)?;
    b.push(footer);
    Ok(Parts {
        title,
        blocks: b,
        fingerprint,
        record_intact: intact,
    })
}

/// Hook for the export crate: a report's blocks as one value, so a PDF renderer can lay them
/// out without parsing Markdown.
pub fn blocks_json(blocks: &[Block]) -> serde_json::Value {
    serde_json::Value::Array(
        blocks
            .iter()
            .map(|b| match b {
                Block::H(l, t) => serde_json::json!({ "type": "heading", "level": l, "text": t }),
                Block::P(t) => serde_json::json!({ "type": "paragraph", "text": t }),
                Block::Bullets(i) => serde_json::json!({ "type": "bullets", "items": i }),
                Block::Table(h, r) => serde_json::json!({ "type": "table", "header": h, "rows": r }),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_dates_read_plainly() {
        assert_eq!(duration(20_000), "under 1 min");
        assert_eq!(duration(4 * 60_000), "4 min");
        assert_eq!(duration(72 * 60_000), "1 h 12 min");
        assert_eq!(duration(120 * 60_000), "2 h");
        assert_eq!(when(0), "1970-01-01 00:00 UTC");
        assert_eq!(when(1_796_150_400_000), "2026-12-01 18:40 UTC");
    }

    #[test]
    fn nothing_in_a_record_can_add_structure() {
        let b = vec![Block::P("<script>x</script> | *bold* _em_".into())];
        let md = markdown(&b);
        assert!(!md.contains("<script>") && md.contains("\\*bold\\*") && md.contains("\\|"));
        let h = html("t", &b);
        assert!(h.contains("&lt;script&gt;") && !h.contains("<script>"));
    }
}
