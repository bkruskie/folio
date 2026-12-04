//! The Source Manager, the citation-style change preview and reading records on the host
//! (ADR-0067): read-only queries for the window, and reference files written where the student
//! chose in the save dialog (the window never names a path).

use std::path::Path;

use serde_json::{json, Value};

use csm::{kinds, DocumentStyle, ErrorCode, ErrorEnvelope, Id, SourceExportFormat};
use domain::{research, sourcemgr, stylechange};

use super::{encode, internal, no_project, stopped, style_arg, CoreHost};

fn bad(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "query")
}

fn id_arg<K: csm::RecordKind>(args: &Value, key: &str, what: &str) -> Result<Id<K>, ErrorEnvelope> {
    args[key]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| bad(what))
}

/// The sources to write, in the registry's order: all of them, or the ones named.
fn chosen(conn: &rusqlite::Connection, ids: Option<&Vec<Value>>) -> Result<Vec<cite::Source>, ErrorEnvelope> {
    let all = research::sources(conn).map_err(|_| internal("Could not read the sources."))?;
    let want: Option<Vec<&str>> = ids.map(|a| a.iter().filter_map(Value::as_str).collect());
    Ok(all
        .into_iter()
        .filter(|s| {
            want.as_ref()
                .is_none_or(|w| w.contains(&s.id.to_string().as_str()))
        })
        .map(|s| cite::Source {
            key: s.id.to_string(),
            kind: s.kind,
            fields: s.fields,
        })
        .collect())
}

/// A reference file's text, its file extension and what the format cannot hold, per source.
pub(super) fn export_text(
    conn: &rusqlite::Connection,
    format: SourceExportFormat,
    style: csm::CitationStyle,
    ids: Option<&Vec<Value>>,
) -> Result<(String, &'static str, Value), ErrorEnvelope> {
    let sources = chosen(conn, ids)?;
    if sources.is_empty() {
        return Err(bad("There are no sources to export."));
    }
    let (text, ext, code) = match format {
        SourceExportFormat::Bibtex => (cite::exchange::bibtex(&sources), "bib", "bibtex"),
        SourceExportFormat::Ris => (cite::exchange::ris(&sources), "ris", "ris"),
        SourceExportFormat::CslJson => (cite::exchange::csl_json(&sources), "json", "csl_json"),
        SourceExportFormat::ReferenceList => (cite::exchange::reference_list(style, &sources), "txt", "list"),
    };
    let lost: Vec<Value> = sources
        .iter()
        .filter_map(|s| {
            let l = cite::exchange::lost_in(code, s);
            (!l.is_empty()).then(|| json!({ "source_id": s.key, "lost": l }))
        })
        .collect();
    Ok((text, ext, Value::Array(lost)))
}

impl CoreHost {
    pub(super) fn sources_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        if !matches!(
            name,
            "sources.manager"
                | "sources.export"
                | "highlight.meanings"
                | "source.reading"
                | "research.timeline"
                | "citations.style_preview"
                | "document.style_changes"
        ) {
            return None;
        }
        Some(self.sources_query_in(name, args))
    }

    fn sources_query_in(&self, name: &str, args: &Value) -> Result<Value, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let conn = db.conn();
        match name {
            // Every source with its six steps, uses, evidence and last reading; duplicates offered.
            "sources.manager" => encode(
                sourcemgr::manager(conn, style_arg(args)?)
                    .map_err(|_| internal("Could not read the sources."))?,
            ),
            // A reference file's text (shown before saving) and what the format cannot hold.
            "sources.export" => {
                let format: SourceExportFormat =
                    serde_json::from_value(args["format"].clone()).map_err(|_| bad("Which format?"))?;
                let (text, ext, lost) = export_text(conn, format, style_arg(args)?, args["ids"].as_array())?;
                Ok(json!({ "text": text, "extension": ext, "lost": lost }))
            }
            "highlight.meanings" => encode(
                sourcemgr::meanings(conn).map_err(|_| internal("Could not read the highlight meanings."))?,
            ),
            "source.reading" => {
                let id: Id<kinds::Source> = id_arg(args, "source_id", "Which source?")?;
                encode(
                    sourcemgr::reading(conn, id)
                        .map_err(|_| internal("Could not read the reading record."))?
                        .ok_or_else(|| {
                            ErrorEnvelope::new(
                                ErrorCode::NotFoundRecord,
                                "That source is not in this project.",
                                "query",
                            )
                        })?,
                )
            }
            "research.timeline" => {
                let only = match args["source_id"].as_str() {
                    None => None,
                    Some(s) => Some(s.parse().map_err(|_| bad("Which source?"))?),
                };
                encode(
                    sourcemgr::timeline(conn, only)
                        .map_err(|_| internal("Could not read the research timeline."))?,
                )
            }
            "citations.style_preview" => {
                let id: Id<kinds::Document> = id_arg(args, "document_id", "Which paper?")?;
                let to: DocumentStyle =
                    serde_json::from_value(args["style"].clone()).map_err(|_| bad("Which style?"))?;
                encode(
                    stylechange::preview(conn, id, to)
                        .map_err(|_| internal("Could not prepare the preview."))?
                        .ok_or_else(|| {
                            ErrorEnvelope::new(
                                ErrorCode::NotFoundRecord,
                                "That paper does not exist.",
                                "query",
                            )
                        })?,
                )
            }
            "document.style_changes" => {
                let id: Id<kinds::Document> = id_arg(args, "document_id", "Which paper?")?;
                encode(
                    stylechange::style_changes(conn, id)
                        .map_err(|_| internal("Could not read the style changes."))?,
                )
            }
            _ => Err(bad("Unknown query.")),
        }
    }

    /// Write the sources as a reference file at `path` (chosen in the save dialog). Returns the
    /// number of bytes written.
    pub fn export_sources(
        &self,
        format: SourceExportFormat,
        style: Option<&str>,
        ids: Option<&Vec<Value>>,
        path: &Path,
    ) -> Result<u64, ErrorEnvelope> {
        let text = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let style = style_arg(&json!({ "style": style }))?;
            export_text(db.conn(), format, style, ids)?.0
        };
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("part{}", std::process::id()));
        std::fs::write(&part, text.as_bytes()).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        Ok(text.len() as u64)
    }
}
