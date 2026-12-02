//! `originality`: the paper's words compared with the project's own files and the student's other
//! papers, offline, and each match judged from Folio's own record (ADR-0044).
//!
//! * **Matching** is [`engine`]: exact, near-exact (case, punctuation, accents, look-alike
//!   letters, typographic forms, PDF line-break hyphens), edited copy and patchwriting (stemmed
//!   content words, a stated measure). Pure and deterministic.
//! * **Judgement** comes from the record, never from guesses: quotation marks (or a block
//!   quotation) in the paper, the citations placed in it (directly, through evidence or through
//!   a claim), the passage's recorded origins (an accepted AI suggestion, a paste), the common
//!   phrase list, and whether the match is with the student's own other paper.
//! * **No single score.** Words are counted once each, under the most serious category that
//!   covers them, and shown as shares of the paper's words with caveats.
//! * **Incremental.** Matches are cached per passage (its text, the files' fingerprint and the
//!   other papers' fingerprint), and the files' index is kept in memory while they are unchanged,
//!   so a save re-matches only the passages that changed. The check runs as a background task
//!   (`originality.check`) queued on every save.
//! * **Also flagged:** a citation whose page does not hold the matched words, a quotation that is
//!   not word for word in the source it cites, and a figure placed without a credit.
//!
//! Reports and the per-passage cache are derived data, like the search index: recomputable at
//! any time, never evidence of anything, and not part of the audited record.

pub mod engine;
mod phrases;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use csm::{
    Arrival, CategoryCount, ChangeOrigin, CheckFinding, CorpusSummary, FindingSeverity, InternalPasteSource,
    MarkedPiece, MatchJudgement, MatchKind, MatchPlace, MeaningMatch, MeaningReport, OriginalityFlag,
    OriginalityMatch, OriginalityReport, Similarity, SourceTally, WordMark,
};
use storage::Migration;

use crate::provreport::Block;
use engine::{Index, Kind, Mark, RawMatch, Tok};

/// The background task (and the window's request to run it).
pub const TASK: &str = "originality.check";

/// Project-database migration: stored reports and the per-passage match cache.
pub const ORIGINALITY_V1: Migration = Migration {
    version: 22,
    name: "originality",
    sql: "
        CREATE TABLE originality_reports (
            document_id TEXT PRIMARY KEY,
            revision    INTEGER NOT NULL,
            report      TEXT NOT NULL,
            computed_at INTEGER NOT NULL
        );
        CREATE TABLE originality_cache (
            document_id TEXT NOT NULL,
            key         TEXT NOT NULL,
            matches     TEXT NOT NULL,
            created_at  INTEGER NOT NULL,
            PRIMARY KEY (document_id, key)
        );
    ",
};

/// Default cut-off for meaning-level matches (cosine similarity).
pub const MEANING_THRESHOLD: f64 = 0.85;

// ---------------------------------------------------------------------------------------------
// The corpus: project files and other papers

#[derive(Debug, Clone)]
struct Part {
    start: usize,
    end: usize,
    page: Option<u32>,
    line_start: u32,
    line_end: u32,
    char_start: u32,
    segment_id: Option<String>,
}

#[derive(Debug, Clone)]
struct DocMeta {
    /// `source` or `paper`.
    kind: &'static str,
    asset_id: Option<String>,
    document_id: Option<String>,
    name: String,
    parts: Vec<Part>,
}

struct Corpus {
    fp: String,
    meta: Vec<DocMeta>,
    index: Index,
}

static SOURCES: Mutex<Option<Arc<Corpus>>> = Mutex::new(None);
static PAPERS: Mutex<Option<Arc<Corpus>>> = Mutex::new(None);

fn sha(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0u8]);
    }
    hex::encode(h.finalize())
}

fn has_table(conn: &Connection, t: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [t],
        |r| r.get(0),
    )
}

/// Files with text, files without, and a fingerprint of what would be indexed.
/// (fingerprint, files with text as (id, name), names of files without text)
type SourceFiles = (String, Vec<(String, String)>, Vec<String>);

fn source_files(conn: &Connection) -> rusqlite::Result<SourceFiles> {
    let mut st = conn.prepare(
        "SELECT a.id, a.name, a.sha256, a.extraction, a.revision,
                (SELECT COUNT(*) FROM asset_segments s WHERE s.asset_id = a.id)
         FROM assets a ORDER BY a.created_at, a.id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    let mut fp = vec![engine::ENGINE_VERSION.to_string()];
    let (mut with, mut without) = (Vec::new(), Vec::new());
    for row in rows {
        let (id, name, sha256, extraction, revision, n) = row?;
        if extraction == "extracted" && n > 0 {
            fp.push(format!("{id}:{sha256}:{revision}:{n}"));
            with.push((id, name));
        } else {
            without.push(name);
        }
    }
    let refs: Vec<&str> = fp.iter().map(String::as_str).collect();
    Ok((sha(&refs), with, without))
}

fn build_sources(conn: &Connection, fp: &str, files: &[(String, String)]) -> rusqlite::Result<Corpus> {
    let mut st = conn.prepare(
        "SELECT text, line_start, line_end, char_start, page FROM asset_segments WHERE asset_id = ?1 ORDER BY seq",
    )?;
    let mut texts = Vec::with_capacity(files.len());
    let mut meta = Vec::with_capacity(files.len());
    for (id, name) in files {
        let mut text = String::new();
        let mut parts = Vec::new();
        let rows = st.query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?;
        for row in rows {
            let (t, ls, le, cs, page) = row?;
            if !text.is_empty() {
                text.push('\n');
            }
            let start = text.len();
            text.push_str(&t);
            parts.push(Part {
                start,
                end: text.len(),
                page: page.map(|p| p as u32),
                line_start: ls as u32,
                line_end: le as u32,
                char_start: cs as u32,
                segment_id: None,
            });
        }
        texts.push(text);
        meta.push(DocMeta {
            kind: "source",
            asset_id: Some(id.clone()),
            document_id: None,
            name: name.clone(),
            parts,
        });
    }
    Ok(Corpus {
        fp: fp.to_string(),
        meta,
        index: Index::build(texts),
    })
}

fn sources_corpus(conn: &Connection) -> rusqlite::Result<(Arc<Corpus>, Vec<String>)> {
    let (fp, with, without) = source_files(conn)?;
    if let Ok(g) = SOURCES.lock() {
        if let Some(c) = g.as_ref().filter(|c| c.fp == fp) {
            return Ok((c.clone(), without));
        }
    }
    let c = Arc::new(build_sources(conn, &fp, &with)?);
    if let Ok(mut g) = SOURCES.lock() {
        *g = Some(c.clone());
    }
    Ok((c, without))
}

fn papers_corpus(conn: &Connection, exclude: &str) -> rusqlite::Result<Arc<Corpus>> {
    let mut st =
        conn.prepare("SELECT id, name, revision FROM documents WHERE id <> ?1 ORDER BY created_at, id")?;
    let docs: Vec<(String, String, i64)> = st
        .query_map([exclude], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut fp = vec![engine::ENGINE_VERSION.to_string(), exclude.to_string()];
    fp.extend(docs.iter().map(|(id, _, rev)| format!("{id}:{rev}")));
    let refs: Vec<&str> = fp.iter().map(String::as_str).collect();
    let fp = sha(&refs);
    if let Ok(g) = PAPERS.lock() {
        if let Some(c) = g.as_ref().filter(|c| c.fp == fp) {
            return Ok(c.clone());
        }
    }
    let mut texts = Vec::new();
    let mut meta = Vec::new();
    for (id, name, _) in docs {
        let body: String = conn.query_row("SELECT body FROM documents WHERE id = ?1", [&id], |r| r.get(0))?;
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let mut text = String::new();
        let mut parts = Vec::new();
        for (seg, t) in crate::documents::text_segments(&body) {
            let t = t.replace("[citation]", " ").replace("[note]", " ");
            if !text.is_empty() {
                text.push('\n');
            }
            let start = text.len();
            text.push_str(&t);
            parts.push(Part {
                start,
                end: text.len(),
                page: None,
                line_start: 1,
                line_end: 1 + t.matches('\n').count() as u32,
                char_start: 0,
                segment_id: Some(seg),
            });
        }
        texts.push(text);
        meta.push(DocMeta {
            kind: "paper",
            asset_id: None,
            document_id: Some(id),
            name,
            parts,
        });
    }
    let c = Arc::new(Corpus {
        fp,
        meta,
        index: Index::build(texts),
    });
    if let Ok(mut g) = PAPERS.lock() {
        *g = Some(c.clone());
    }
    Ok(c)
}

/// Where bytes `[s, e)` of a corpus text are.
fn place(meta: &DocMeta, text: &str, s: usize, e: usize, source_ids: &[String]) -> MatchPlace {
    let find = |b: usize| -> &Part {
        let i = meta
            .parts
            .partition_point(|p| p.end < b)
            .min(meta.parts.len().saturating_sub(1));
        &meta.parts[i]
    };
    let at = |b: usize| -> (Option<u32>, u32, u32, Option<String>) {
        if meta.parts.is_empty() {
            return (None, 1, 0, None);
        }
        let p = find(b);
        let b = b.clamp(p.start, p.end);
        let before = &text[p.start..b];
        let line = (p.line_start + before.matches('\n').count() as u32).min(p.line_end.max(p.line_start));
        (
            p.page,
            line,
            p.char_start + before.chars().count() as u32,
            p.segment_id.clone(),
        )
    };
    let (page_start, line_start, char_start, segment_id) = at(s);
    let (page_end, line_end, char_end, _) = at(e);
    MatchPlace {
        kind: meta.kind.to_string(),
        asset_id: meta.asset_id.clone(),
        source_ids: source_ids.to_vec(),
        document_id: meta.document_id.clone(),
        segment_id,
        name: meta.name.clone(),
        page_start,
        page_end,
        line_start,
        line_end,
        char_start,
        char_end,
    }
}

// ---------------------------------------------------------------------------------------------
// The paper as Folio reads it

#[derive(Debug, Clone, Default)]
struct CiteAt {
    pos: usize,
    sources: Vec<String>,
    locator: Option<String>,
    evidence_pages: Vec<u32>,
}

#[derive(Debug, Clone, Default)]
struct PaperBlock {
    segment_id: String,
    text: String,
    block_quote: bool,
    cites: Vec<CiteAt>,
}

#[derive(Debug, Clone, Default)]
struct Image {
    asset_id: Option<String>,
    source_id: Option<String>,
    evidence_id: Option<String>,
    /// A citation in the caption right after it (older figures).
    caption_sources: Vec<String>,
}

/// What citations point at, resolved to sources.
struct Resolver {
    evidence: HashMap<String, (Option<String>, Option<u32>)>,
    claim_evidence: HashMap<String, Vec<String>>,
}

impl Resolver {
    fn load(conn: &Connection) -> rusqlite::Result<Resolver> {
        let mut evidence = HashMap::new();
        let mut st = conn.prepare("SELECT id, source_id, page FROM evidence")?;
        for r in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })? {
            let (id, s, p) = r?;
            evidence.insert(id, (s, p.map(|p| p as u32)));
        }
        let mut claim_evidence: HashMap<String, Vec<String>> = HashMap::new();
        if has_table(conn, "claim_links")? {
            let mut st = conn.prepare(
                "SELECT claim_id, target_id FROM claim_links WHERE target_type = 'evidence' AND state = 'accepted'",
            )?;
            for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (c, e) = r?;
                claim_evidence.entry(c).or_default().push(e);
            }
        }
        Ok(Resolver {
            evidence,
            claim_evidence,
        })
    }

    fn cite(&self, attrs: &Value, pos: usize) -> CiteAt {
        let strs = |k: &str| -> Vec<String> {
            attrs[k]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default()
        };
        let mut sources = strs("sourceIds");
        let mut ev = strs("evidenceIds");
        if let Some(c) = attrs["claimId"].as_str() {
            ev.extend(self.claim_evidence.get(c).cloned().unwrap_or_default());
        }
        let mut evidence_pages = Vec::new();
        for e in &ev {
            if let Some((s, p)) = self.evidence.get(e) {
                if let Some(s) = s {
                    if !sources.contains(s) {
                        sources.push(s.clone());
                    }
                }
                // Only the evidence the citation names directly gives a page to compare with.
                if strs("evidenceIds").contains(e) {
                    evidence_pages.extend(p);
                }
            }
        }
        CiteAt {
            pos,
            sources,
            locator: attrs["locator"]
                .as_str()
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty()),
            evidence_pages,
        }
    }
}

const TEXTBLOCKS: &[&str] = &["paragraph", "heading", "caption"];

fn flatten(body: &Value, r: &Resolver) -> (Vec<PaperBlock>, Vec<Image>) {
    fn inline(n: &Value, b: &mut PaperBlock, r: &Resolver) {
        match n["type"].as_str() {
            Some("text") => b.text.push_str(n["text"].as_str().unwrap_or("")),
            Some("hardBreak") => b.text.push('\n'),
            Some("citation") => {
                let c = r.cite(&n["attrs"], b.text.len());
                b.cites.push(c);
            }
            Some("footnote") => {}
            _ => {
                for k in n["content"].as_array().into_iter().flatten() {
                    inline(k, b, r);
                }
            }
        }
    }
    fn go(n: &Value, quoted: bool, r: &Resolver, blocks: &mut Vec<PaperBlock>, images: &mut Vec<Image>) {
        let ty = n["type"].as_str().unwrap_or("");
        if TEXTBLOCKS.contains(&ty) {
            let mut b = PaperBlock {
                segment_id: n["attrs"]["segmentId"].as_str().unwrap_or("").to_string(),
                block_quote: quoted,
                ..Default::default()
            };
            for k in n["content"].as_array().into_iter().flatten() {
                inline(k, &mut b, r);
            }
            if ty == "caption" {
                if let Some(img) = images.last_mut() {
                    if img.caption_sources.is_empty() {
                        img.caption_sources = b.cites.iter().flat_map(|c| c.sources.clone()).collect();
                    }
                }
            }
            blocks.push(b);
            return;
        }
        if ty == "image" {
            let a = &n["attrs"];
            let s = |k: &str| a[k].as_str().map(str::to_string).filter(|x| !x.is_empty());
            images.push(Image {
                asset_id: s("assetId"),
                source_id: s("sourceId"),
                evidence_id: s("evidenceId"),
                caption_sources: Vec::new(),
            });
        }
        let q = quoted || ty == "blockquote";
        for k in n["content"].as_array().into_iter().flatten() {
            go(k, q, r, blocks, images);
        }
    }
    let (mut blocks, mut images) = (Vec::new(), Vec::new());
    go(body, false, r, &mut blocks, &mut images);
    (blocks, images)
}

/// Byte ranges of the text inside quotation marks (curly pairs, or straight marks in turn).
fn quote_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match c {
            '\u{201C}' | '\u{201E}' | '\u{00AB}' => open = Some(i + c.len_utf8()),
            '\u{201D}' | '\u{00BB}' => {
                if let Some(s) = open.take() {
                    out.push((s, i));
                }
            }
            '"' => match open.take() {
                Some(s) => out.push((s, i)),
                None => open = Some(i + 1),
            },
            _ => {}
        }
    }
    out
}

/// Plain tokens of a paper passage (positions and words; ids do not matter here).
fn plain_toks(text: &str) -> Vec<Tok> {
    engine::words(text)
        .into_iter()
        .map(|w| Tok {
            norm: 0,
            stem: 0,
            content: w.content,
            start: w.start,
            end: w.end,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Matching with the cache

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Found {
    /// With another paper (else a project file).
    paper: bool,
    m: RawMatch,
}

fn cached_or_matched(
    conn: &Connection,
    document_id: &str,
    key: &str,
    text: &str,
    sources: &Corpus,
    papers: &Corpus,
) -> rusqlite::Result<(Vec<Found>, bool)> {
    let hit: Option<String> = conn
        .query_row(
            "SELECT matches FROM originality_cache WHERE document_id = ?1 AND key = ?2",
            params![document_id, key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(found) = hit.and_then(|h| serde_json::from_str::<Vec<Found>>(&h).ok()) {
        return Ok((found, true));
    }
    let mut found: Vec<Found> = Vec::new();
    let st = sources.index.toks(text);
    found.extend(
        engine::match_passage(&sources.index, text, &st)
            .into_iter()
            .map(|m| Found { paper: false, m }),
    );
    if !papers.index.texts.is_empty() {
        let pt = papers.index.toks(text);
        found.extend(
            engine::match_passage(&papers.index, text, &pt)
                .into_iter()
                .map(|m| Found { paper: true, m }),
        );
    }
    conn.execute(
        "INSERT OR REPLACE INTO originality_cache (document_id, key, matches, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![
            document_id,
            key,
            serde_json::to_string(&found).unwrap_or_else(|_| "[]".into()),
            csm::now_ms()
        ],
    )?;
    Ok((found, false))
}

// ---------------------------------------------------------------------------------------------
// Judgement

fn kind_of(k: Kind) -> MatchKind {
    match k {
        Kind::Exact => MatchKind::Exact,
        Kind::NearExact => MatchKind::NearExact,
        Kind::Edited => MatchKind::Edited,
        Kind::Patchwriting => MatchKind::Patchwriting,
    }
}

fn kind_words(k: Kind) -> &'static str {
    match k {
        Kind::Exact => "word for word",
        Kind::NearExact => "word for word apart from case, punctuation or the form of some characters",
        Kind::Edited => "closely, with a few words changed (lightly edited copy)",
        Kind::Patchwriting => {
            "closely, with words swapped or moved but much of the source's wording kept (patchwriting)"
        }
    }
}

fn mark_of(m: Mark) -> WordMark {
    match m {
        Mark::Same => WordMark::Same,
        Mark::Form => WordMark::Form,
        Mark::Different => WordMark::Different,
    }
}

/// The words `[a, b)` of `text` with their marks, and the text between them as plain pieces.
fn pieces(text: &str, toks: &[Tok], a: usize, b: usize, marks: &[Mark]) -> Vec<MarkedPiece> {
    let mut out: Vec<MarkedPiece> = Vec::new();
    let push = |t: &str, mark: WordMark, out: &mut Vec<MarkedPiece>| {
        if t.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(last) if last.mark == mark => last.text.push_str(t),
            _ => out.push(MarkedPiece {
                text: t.to_string(),
                mark,
            }),
        }
    };
    for k in a..b {
        if k > a {
            push(
                &text[toks[k - 1].end as usize..toks[k].start as usize],
                WordMark::Plain,
                &mut out,
            );
        }
        let m = marks.get(k - a).copied().map(mark_of).unwrap_or(WordMark::Plain);
        push(&text[toks[k].start as usize..toks[k].end as usize], m, &mut out);
    }
    out
}

fn norm_words(text: &str) -> Vec<String> {
    engine::words(text).into_iter().map(|w| w.norm).collect()
}

fn contains_seq(hay: &[String], needle: &[String]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Short, or mostly made of common academic phrases.
fn common_phrase(words: &[String]) -> Option<String> {
    if words.len() < engine::SHORT {
        return Some(format!(
            "A short match ({} words). Short runs of ordinary words turn up in many texts, so they are not counted as copying.",
            words.len()
        ));
    }
    let mut covered = vec![false; words.len()];
    let mut hit: Option<&str> = None;
    for p in phrases::COMMON_PHRASES {
        let pw = norm_words(p);
        if pw.is_empty() || pw.len() > words.len() {
            continue;
        }
        for i in 0..=words.len() - pw.len() {
            if words[i..i + pw.len()] == pw[..] {
                covered[i..i + pw.len()].iter_mut().for_each(|c| *c = true);
                hit.get_or_insert(p);
            }
        }
    }
    let n = covered.iter().filter(|c| **c).count();
    (n as f64 >= 0.6 * words.len() as f64).then(|| {
        format!(
            "Mostly a common academic phrase (“{}”), wording many writers share.",
            hit.unwrap_or("")
        )
    })
}

/// How serious a category is when counting words (higher wins).
fn severity(j: MatchJudgement) -> u8 {
    match j {
        MatchJudgement::NotCited => 6,
        MatchJudgement::AiOrPaste => 5,
        MatchJudgement::CitedNotQuoted => 4,
        MatchJudgement::QuotedNotCited => 3,
        MatchJudgement::OwnWriting => 2,
        MatchJudgement::CommonPhrase => 1,
        MatchJudgement::QuotedCited => 0,
    }
}

const ORDER: [MatchJudgement; 7] = [
    MatchJudgement::NotCited,
    MatchJudgement::AiOrPaste,
    MatchJudgement::CitedNotQuoted,
    MatchJudgement::QuotedNotCited,
    MatchJudgement::QuotedCited,
    MatchJudgement::OwnWriting,
    MatchJudgement::CommonPhrase,
];

/// A category's name, for reports.
pub fn judgement_label(j: MatchJudgement) -> &'static str {
    match j {
        MatchJudgement::QuotedCited => "Quoted and cited",
        MatchJudgement::QuotedNotCited => "Quoted, not cited",
        MatchJudgement::CitedNotQuoted => "Cited, but too close to the source",
        MatchJudgement::NotCited => "Not cited",
        MatchJudgement::CommonPhrase => "Common phrase or short match",
        MatchJudgement::OwnWriting => "Your own writing in this project",
        MatchJudgement::AiOrPaste => "Came in through an AI suggestion or a paste",
    }
}

struct Judged {
    judgement: MatchJudgement,
    explanation: String,
    fix: String,
}

#[allow(clippy::too_many_arguments)]
fn judge(
    f: &Found,
    name: &str,
    has_source_record: bool,
    quoted: bool,
    cited: bool,
    cited_elsewhere: bool,
    arrived: &[Arrival],
    common: Option<String>,
) -> Judged {
    let m = &f.m;
    let n = m.words();
    let how = kind_words(m.kind);
    let close = matches!(m.kind, Kind::Edited | Kind::Patchwriting);
    let measure = if close {
        format!(
            " It keeps {} of its {} content words from the source, {} of them in the source's order.",
            m.shared, m.content_words, m.in_order
        )
    } else {
        String::new()
    };
    let quote_or_paraphrase = if close {
        "Paraphrase further (see How to paraphrase), or quote the words you need exactly, in quotation marks."
    } else {
        "Put these words in quotation marks (with the page, if your style asks for it), or explain the idea in your own words and sentence structure."
    };
    if f.paper {
        return Judged {
            judgement: MatchJudgement::OwnWriting,
            explanation: format!("These {n} words match your paper “{name}” in this project {how}."),
            fix: "Reusing your own writing is usually fine within one project. If both papers will be handed in, check your course's rules on reusing your own work, and say so if they ask.".into(),
        };
    }
    if quoted && cited {
        return Judged {
            judgement: MatchJudgement::QuotedCited,
            explanation: format!(
                "In quotation marks and cited to {name}. This is how a quotation should look."
            ),
            fix: "Nothing to do. Keep quotations to what you need and discuss them in your own words.".into(),
        };
    }
    if let (Some(why), false) = (common, close) {
        return Judged {
            judgement: MatchJudgement::CommonPhrase,
            explanation: why,
            fix: "Nothing to do, unless the wording is distinctive to this source: then quote and cite it."
                .into(),
        };
    }
    let route = arrived
        .iter()
        .find(|a| a.words_in_it || a.kind == "pasted_external")
        .filter(|a| a.kind != "pasted_paper");
    if let Some(a) = route {
        let how_in = match a.kind.as_str() {
            "ai_suggestion" => "an AI suggestion you accepted",
            "pasted_evidence" => "a paste of evidence you saved",
            _ => "a paste from outside Folio (the pasted words themselves are not recorded, only that this passage received a paste)",
        };
        return Judged {
            judgement: MatchJudgement::AiOrPaste,
            explanation: format!(
                "These {n} words came into your paper through {how_in}, and they match {name} {how}.{measure} {}",
                if quoted {
                    "They are in quotation marks, but no citation to this source goes with them."
                } else if cited {
                    "You cite the source, but the words are not in quotation marks."
                } else {
                    "Nothing in the paper cites the source here."
                }
            ),
            fix: format!(
                "Whatever the route, words from a source need quotation marks and a citation. {}",
                if quoted {
                    "Add a citation to the source."
                } else {
                    quote_or_paraphrase
                }
            ),
        };
    }
    if quoted {
        return Judged {
            judgement: MatchJudgement::QuotedNotCited,
            explanation: format!("These words are in quotation marks, but no citation to {name} goes with them."),
            fix: format!("Add a citation to {name} right after the quotation (with the page, if your style asks for one)."),
        };
    }
    if cited {
        return Judged {
            judgement: MatchJudgement::CitedNotQuoted,
            explanation: format!(
                "You cite {name} here, but these {n} words follow it {how}.{measure} A citation alone does not make the source's wording a paraphrase."
            ),
            fix: quote_or_paraphrase.to_string(),
        };
    }
    let mut explanation = format!("These {n} words match {name} {how}.{measure} Nothing cites it here.");
    if !has_source_record {
        explanation.push_str(
            " This file has no source record yet, so it cannot be cited until you add its details.",
        );
    } else if cited_elsewhere {
        explanation.push_str(" You cite it elsewhere in the paper, but not for these words.");
    }
    Judged {
        judgement: MatchJudgement::NotCited,
        explanation,
        fix: format!("{quote_or_paraphrase} Either way, cite {name}."),
    }
}

// ---------------------------------------------------------------------------------------------
// Running the check

/// Why a check did not finish.
#[derive(Debug)]
pub enum CheckError {
    /// No such paper.
    NotFound,
    /// Asked to stop.
    Cancelled,
    Storage(rusqlite::Error),
}

impl From<rusqlite::Error> for CheckError {
    fn from(e: rusqlite::Error) -> Self {
        CheckError::Storage(e)
    }
}

/// Origins recorded for each passage of a paper (all of them, in order).
fn origins(conn: &Connection, document_id: &str) -> rusqlite::Result<HashMap<String, Vec<ChangeOrigin>>> {
    let mut out: HashMap<String, Vec<ChangeOrigin>> = HashMap::new();
    let mut st = conn.prepare(
        "SELECT segment_id, origins FROM segment_history WHERE document_id = ?1 ORDER BY revision, rowid",
    )?;
    for r in st.query_map([document_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (s, o) = r?;
        let o: Vec<ChangeOrigin> = serde_json::from_str(&o).unwrap_or_default();
        out.entry(s).or_default().extend(o);
    }
    Ok(out)
}

fn texts_by_id(conn: &Connection, sql: &str) -> rusqlite::Result<HashMap<String, String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    let mut out = HashMap::new();
    for r in rows {
        let (id, t) = r?;
        if let Some(t) = t {
            out.insert(id, t);
        }
    }
    Ok(out)
}

fn arrivals(
    origins: &[ChangeOrigin],
    matched: &[String],
    suggestions: &HashMap<String, String>,
    evidence: &HashMap<String, String>,
) -> Vec<Arrival> {
    let mut out: Vec<Arrival> = Vec::new();
    let inside = |t: Option<&String>| t.is_some_and(|t| contains_seq(&norm_words(t), matched));
    for o in origins {
        let a = match o {
            ChangeOrigin::AiInserted { suggestion_id } => Arrival {
                kind: "ai_suggestion".into(),
                reference: Some(suggestion_id.clone()),
                words_in_it: inside(suggestions.get(suggestion_id)),
            },
            ChangeOrigin::PastedExternal { url, .. } => Arrival {
                kind: "pasted_external".into(),
                reference: url.clone(),
                words_in_it: false,
            },
            ChangeOrigin::PastedInternal {
                from: InternalPasteSource::Evidence,
                ref_id,
            } => Arrival {
                kind: "pasted_evidence".into(),
                reference: ref_id.clone(),
                words_in_it: inside(ref_id.as_ref().and_then(|r| evidence.get(r))),
            },
            ChangeOrigin::PastedInternal {
                from: InternalPasteSource::Document,
                ref_id,
            } => Arrival {
                kind: "pasted_paper".into(),
                reference: ref_id.clone(),
                words_in_it: false,
            },
            _ => continue,
        };
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// Pages (of the file) a typed locator may mean: the number itself, and the number counted from
/// the source's first printed page when its page range is recorded ("245–260": printed 245 is
/// the file's page 1).
fn locator_pages(locator: &str, first_printed: Option<u32>) -> Vec<(u32, u32)> {
    let nums: Vec<u32> = locator
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .take(2)
        .collect();
    let Some(&a) = nums.first() else {
        return Vec::new();
    };
    let b = nums.get(1).copied().filter(|b| *b >= a).unwrap_or(a);
    let mut out = vec![(a, b)];
    if let Some(f) = first_printed.filter(|f| *f > 1 && a >= *f) {
        out.push((a - f + 1, b - f + 1));
    }
    out
}

fn first_printed_pages(conn: &Connection) -> rusqlite::Result<HashMap<String, u32>> {
    let mut out = HashMap::new();
    let mut st = conn.prepare("SELECT id, fields FROM sources")?;
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, f) = r?;
        let f: Value = serde_json::from_str(&f).unwrap_or(Value::Null);
        if let Some(p) = f["pages"]
            .as_str()
            .and_then(|p| p.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()))
            .and_then(|s| s.parse().ok())
        {
            out.insert(id, p);
        }
    }
    Ok(out)
}

/// Is the quotation in the source text, Folio's quotation rule (whitespace, typographic forms
/// and PDF line-break hyphens aside), allowing an ellipsis for left-out words and square
/// brackets for the writer's own insertions, as quotation conventions do?
pub fn quotation_in(source: &str, quote: &str) -> bool {
    let src = engine::faithful(source);
    let q = engine::faithful(quote);
    let q = q.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == '.');
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut depth = 0;
    let chars: Vec<char> = q.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '[' {
            depth += 1;
            parts.push(std::mem::take(&mut cur));
        } else if c == ']' && depth > 0 {
            depth -= 1;
        } else if depth == 0 {
            if c == '.' && chars.get(i + 1) == Some(&'.') && chars.get(i + 2) == Some(&'.') {
                parts.push(std::mem::take(&mut cur));
                i += 3;
                continue;
            }
            cur.push(c);
        }
        i += 1;
    }
    parts.push(cur);
    let parts: Vec<&str> = parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| p.chars().any(char::is_alphanumeric))
        .collect();
    if parts.is_empty() {
        return false;
    }
    let mut from = 0;
    for p in parts {
        match src[from..].find(p) {
            Some(k) => from += k + p.len(),
            None => return false,
        }
    }
    true
}

/// Run the check for one paper and store the report. `progress(done, total)` returning false
/// stops it.
pub fn check(
    conn: &Connection,
    document_id: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<OriginalityReport, CheckError> {
    let started = Instant::now();
    let Some((name, _settings, body)) = crate::citecheck::document_body(conn, document_id)? else {
        return Err(CheckError::NotFound);
    };
    let revision: i64 = conn.query_row(
        "SELECT revision FROM documents WHERE id = ?1",
        [document_id],
        |r| r.get(0),
    )?;
    let (sources, without_text) = sources_corpus(conn)?;
    let papers = papers_corpus(conn, document_id)?;
    let resolver = Resolver::load(conn)?;
    let (blocks, images) = flatten(&body, &resolver);
    let origins = origins(conn, document_id)?;
    let suggestions = if has_table(conn, "ai_suggestions")? {
        texts_by_id(
            conn,
            "SELECT id, COALESCE(modified_text, text) FROM ai_suggestions",
        )?
    } else {
        HashMap::new()
    };
    let evidence_text = texts_by_id(conn, "SELECT id, text FROM evidence")?;
    let first_printed = first_printed_pages(conn)?;
    let mut asset_sources: HashMap<String, Vec<String>> = HashMap::new();
    {
        let mut st = conn
            .prepare("SELECT id, asset_id FROM sources WHERE asset_id IS NOT NULL ORDER BY created_at, id")?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (s, a) = r?;
            asset_sources.entry(a).or_default().push(s);
        }
    }
    let cited_anywhere: HashSet<String> = blocks
        .iter()
        .flat_map(|b| b.cites.iter().flat_map(|c| c.sources.clone()))
        .chain(images.iter().filter_map(|i| i.source_id.clone()))
        .collect();

    let total = blocks.len() as u64;
    let mut matches: Vec<OriginalityMatch> = Vec::new();
    let mut flags: Vec<OriginalityFlag> = Vec::new();
    let mut counts: BTreeMap<MatchJudgement, (u32, u32)> = BTreeMap::new();
    let mut tallies: BTreeMap<String, SourceTally> = BTreeMap::new();
    let (mut reused, mut checked, mut paper_words, mut matched_words) = (0u32, 0u32, 0u32, 0u32);
    let mut used_keys: Vec<String> = Vec::new();

    for (bi, b) in blocks.iter().enumerate() {
        if !progress(bi as u64, total) {
            return Err(CheckError::Cancelled);
        }
        let toks = plain_toks(&b.text);
        paper_words += toks.len() as u32;
        if toks.is_empty() {
            continue;
        }
        let key = sha(&[engine::ENGINE_VERSION, &sources.fp, &papers.fp, &b.text]);
        let (found, hit) = cached_or_matched(conn, document_id, &key, &b.text, &sources, &papers)?;
        used_keys.push(key);
        if hit {
            reused += 1;
        } else {
            checked += 1;
        }
        let sents = engine::sentences(&b.text, &toks);
        let regions: Vec<(usize, usize)> = sents
            .iter()
            .enumerate()
            .map(|(i, &(a, _))| {
                let s = if i == 0 { 0 } else { toks[a].start as usize };
                let e = sents
                    .get(i + 1)
                    .map(|&(n, _)| toks[n].start as usize)
                    .unwrap_or(b.text.len() + 1);
                (s, e)
            })
            .collect();
        let quotes = quote_spans(&b.text);
        let mut cover: Vec<Option<MatchJudgement>> = vec![None; toks.len()];
        let seg_origins = origins.get(&b.segment_id).cloned().unwrap_or_default();

        for (k, f) in found.iter().enumerate() {
            let m = &f.m;
            let (p0, p1) = (m.p0 as usize, m.p1 as usize);
            if p1 > toks.len() || p0 >= p1 {
                continue;
            }
            let corpus = if f.paper { &papers } else { &sources };
            let Some(meta) = corpus.meta.get(m.text as usize) else {
                continue;
            };
            let src = &corpus.index.texts[m.text as usize];
            if m.s1 as usize > src.toks.len() {
                continue;
            }
            let source_ids = meta
                .asset_id
                .as_ref()
                .and_then(|a| asset_sources.get(a))
                .cloned()
                .unwrap_or_default();
            let (ps, pe) = (toks[p0].start as usize, toks[p1 - 1].end as usize);
            let inside = toks[p0..p1]
                .iter()
                .filter(|t| {
                    quotes
                        .iter()
                        .any(|&(s, e)| t.start as usize >= s && t.end as usize <= e)
                })
                .count();
            let quoted = b.block_quote || inside as f64 >= 0.8 * (p1 - p0) as f64;
            // Citations that cover the words: in the sentences they touch, or the next one after.
            let first = sents.iter().position(|&(a, e)| p0 >= a && p0 < e).unwrap_or(0);
            let last = sents
                .iter()
                .position(|&(a, e)| p1 > a && p1 - 1 < e)
                .unwrap_or(first);
            let (rs, re) = (regions[first].0, regions[last].1);
            let mut covering: Vec<&CiteAt> = b.cites.iter().filter(|c| c.pos >= rs && c.pos < re).collect();
            if let Some(next) = b.cites.iter().find(|c| c.pos >= pe) {
                covering.push(next);
            }
            let naming: Vec<&CiteAt> = covering
                .into_iter()
                .filter(|c| c.sources.iter().any(|s| source_ids.contains(s)))
                .collect();
            let cited = !naming.is_empty();
            let cited_elsewhere = !cited && source_ids.iter().any(|s| cited_anywhere.contains(s));
            let matched_norms = norm_words(&b.text[ps..pe]);
            let arrived = arrivals(&seg_origins, &matched_norms, &suggestions, &evidence_text);
            let common = matches!(m.kind, Kind::Exact | Kind::NearExact)
                .then(|| common_phrase(&matched_norms))
                .flatten();
            let j = judge(
                f,
                &meta.name,
                f.paper || !source_ids.is_empty(),
                quoted,
                cited,
                cited_elsewhere,
                &arrived,
                common,
            );
            let (ss, se) = (
                src.toks[m.s0 as usize].start as usize,
                src.toks[m.s1 as usize - 1].end as usize,
            );
            let pl = place(meta, &src.text, ss, se, &source_ids);

            // A citation's page that does not hold the words.
            if cited && !f.paper && pl.page_start.is_some() {
                let (a, z) = (pl.page_start.unwrap_or(0), pl.page_end.unwrap_or(0));
                let holds = |(x, y): (u32, u32)| x <= z && a <= y;
                for c in &naming {
                    let mut wrong: Option<String> = None;
                    if !c.evidence_pages.is_empty() && !c.evidence_pages.iter().any(|p| holds((*p, *p))) {
                        wrong = Some(format!(
                            "the evidence it cites is on page {} of the file",
                            c.evidence_pages
                                .iter()
                                .map(u32::to_string)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    } else if c.evidence_pages.is_empty() {
                        if let Some(loc) = &c.locator {
                            let first = c.sources.iter().find_map(|s| first_printed.get(s).copied());
                            let cands = locator_pages(loc, first);
                            if !cands.is_empty() && !cands.iter().any(|r| holds(*r)) {
                                wrong = Some(format!("the citation gives “{loc}”"));
                            }
                        }
                    }
                    if let Some(w) = wrong {
                        let pages = if a == z {
                            format!("page {a}")
                        } else {
                            format!("pages {a}–{z}")
                        };
                        flags.push(OriginalityFlag {
                            kind: "cited_page_mismatch".into(),
                            message: format!(
                                "These words are on {pages} of {}, but {w}.",
                                meta.name
                            ),
                            fix: "Check the page in the original and correct the citation. Folio counts pages of the file; if the printed page numbers differ, use the printed one your style asks for.".into(),
                            segment_id: Some(b.segment_id.clone()),
                            record_id: source_ids.first().cloned(),
                            paper: pieces(&b.text, &toks, p0, p1, &m.paper_marks),
                            source: Vec::new(),
                        });
                        break;
                    }
                }
            }

            for c in cover.iter_mut().take(p1).skip(p0) {
                if c.is_none_or(|x| severity(j.judgement) > severity(x)) {
                    *c = Some(j.judgement);
                }
            }
            let e = counts.entry(j.judgement).or_insert((0, 0));
            e.1 += 1;
            let tkey = format!(
                "{}:{}",
                meta.kind,
                meta.asset_id
                    .clone()
                    .or(meta.document_id.clone())
                    .unwrap_or_default()
            );
            let t = tallies.entry(tkey).or_insert_with(|| SourceTally {
                place_kind: meta.kind.to_string(),
                asset_id: meta.asset_id.clone(),
                document_id: meta.document_id.clone(),
                source_ids: source_ids.clone(),
                name: meta.name.clone(),
                words: 0,
                matches: 0,
                to_review: 0,
                marks: Vec::new(),
            });
            t.words += m.words();
            t.matches += 1;
            if !matches!(
                j.judgement,
                MatchJudgement::QuotedCited | MatchJudgement::CommonPhrase | MatchJudgement::OwnWriting
            ) {
                t.to_review += 1;
            }
            let id = sha(&[
                &b.segment_id,
                &k.to_string(),
                &m.p0.to_string(),
                &pl.name,
                &m.s0.to_string(),
            ]);
            matches.push(OriginalityMatch {
                id: format!("om_{}", &id[..16]),
                segment_id: b.segment_id.clone(),
                paper_start: b.text[..ps].chars().count() as u32,
                paper_end: b.text[..pe].chars().count() as u32,
                kind: kind_of(m.kind),
                words: m.words(),
                paper: pieces(&b.text, &toks, p0, p1, &m.paper_marks),
                source: pieces(&src.text, &src.toks, m.s0 as usize, m.s1 as usize, &m.source_marks),
                place: pl,
                similarity: matches!(m.kind, Kind::Edited | Kind::Patchwriting).then(|| Similarity {
                    content_words: m.content_words,
                    shared: m.shared,
                    in_order: m.in_order,
                    description: format!(
                        "{} of the sentence's {} content words (stop words left out, endings set aside) are also in the source passage; {} of those keep the source's order.",
                        m.shared, m.content_words, m.in_order
                    ),
                }),
                quoted,
                cited,
                cited_elsewhere,
                arrived,
                judgement: j.judgement,
                explanation: j.explanation,
                fix: j.fix,
            });
        }
        for j in cover.iter().flatten() {
            counts.entry(*j).or_insert((0, 0)).0 += 1;
            matched_words += 1;
        }

        // Quotations against the sources they cite.
        for &(qs, qe) in &quotes {
            quotation_flag(
                b,
                &toks,
                (qs, qe),
                &regions,
                &sents,
                &sources,
                &asset_sources,
                &found,
                &mut flags,
            );
        }
        if b.block_quote && !b.text.trim().is_empty() {
            quotation_flag(
                b,
                &toks,
                (0, b.text.len()),
                &regions,
                &sents,
                &sources,
                &asset_sources,
                &found,
                &mut flags,
            );
        }
    }
    let _ = progress(total, total);

    // Figures placed without a credit.
    let asset_names: HashMap<String, String> = texts_by_id(conn, "SELECT id, name FROM assets")?;
    let mut figure_no = 0;
    for img in &images {
        figure_no += 1;
        if img.source_id.is_some() || !img.caption_sources.is_empty() {
            continue;
        }
        let from_evidence = img
            .evidence_id
            .as_ref()
            .and_then(|e| resolver.evidence.get(e))
            .and_then(|(s, _)| s.clone());
        let from_asset = img
            .asset_id
            .as_ref()
            .and_then(|a| asset_sources.get(a))
            .and_then(|v| v.first().cloned());
        let file = img
            .asset_id
            .as_ref()
            .and_then(|a| asset_names.get(a))
            .cloned()
            .unwrap_or_else(|| "a picture".into());
        match from_evidence.or(from_asset) {
            Some(s) => flags.push(OriginalityFlag {
                kind: "figure_without_credit".into(),
                message: format!("Picture {figure_no} in the paper ({file}) comes from a source in your project, but the paper does not credit it."),
                fix: "Place it as a figure from Glass Screen or the source, so Folio writes the credit in your style, or add a citation to its caption.".into(),
                segment_id: None,
                record_id: Some(s),
                paper: Vec::new(),
                source: Vec::new(),
            }),
            None if img.asset_id.is_some() || img.evidence_id.is_some() => flags.push(OriginalityFlag {
                kind: "figure_without_source".into(),
                message: format!("Picture {figure_no} in the paper ({file}) has no credit, and Folio has no source record for it."),
                fix: "If you made it yourself, nothing is needed. If not, add where it came from as a source and credit it.".into(),
                segment_id: None,
                record_id: img.asset_id.clone(),
                paper: Vec::new(),
                source: Vec::new(),
            }),
            None => {}
        }
    }

    let share = |w: u32| {
        if paper_words == 0 {
            0.0
        } else {
            (w as f64 * 1000.0 / paper_words as f64).round() / 10.0
        }
    };
    let categories: Vec<CategoryCount> = ORDER
        .iter()
        .map(|j| {
            let (w, n) = counts.get(j).copied().unwrap_or((0, 0));
            CategoryCount {
                judgement: *j,
                words: w,
                matches: n,
                share_percent: share(w),
            }
        })
        .collect();
    flags.extend(ocr_quotation_flags(conn, &body)?);
    let mut sources_list: Vec<SourceTally> = tallies.into_values().collect();
    // A user-generated or contested source says so wherever it is listed.
    let marks = crate::research::marks_by_source(conn)?;
    for t in &mut sources_list {
        for id in &t.source_ids {
            for m in marks.get(id).into_iter().flatten() {
                if !t.marks.contains(m) {
                    t.marks.push(*m);
                }
            }
        }
    }
    sources_list.sort_by(|a, b| b.words.cmp(&a.words).then(a.name.cmp(&b.name)));
    let mut caveats = vec![
        "Folio compared the paper only with the files in this project and your other papers here. Words from anything else are not found.".to_string(),
        format!(
            "Shares are of the paper's {paper_words} words, counted by what Folio's record shows about each match: quotation marks, citations and how the words came in. Each word is counted once, under the most serious category that covers it. They are not a measure of honesty or of how much of the paper is your own work."
        ),
        "Folio does not judge writing style and does not detect AI-written text. “AI suggestion” means the record shows the words arrived through a suggestion you accepted.".to_string(),
        "A citation counts for a match when it names the source in the same sentence, or is the next citation in that paragraph.".to_string(),
        "Pages are pages of the file; printed page numbers can differ.".to_string(),
        "Word matching does not recognise synonyms: a paraphrase that changes nearly every word is not found here. Meaning-level matching, when run, is shown separately.".to_string(),
    ];
    if !without_text.is_empty() {
        caveats.push(format!(
            "Not compared, because Folio has no text for them yet: {}.",
            without_text.join(", ")
        ));
    }
    let report = OriginalityReport {
        document_id: document_id.to_string(),
        document_name: name,
        revision: revision as u64,
        stale: false,
        computed_at: csm::now_ms(),
        duration_ms: started.elapsed().as_millis() as u64,
        paper_words,
        matched_words,
        categories,
        sources: sources_list,
        matches,
        flags,
        corpus: CorpusSummary {
            files: sources.meta.len() as u32,
            files_without_text: without_text,
            other_papers: papers.meta.len() as u32,
        },
        passages_reused: reused,
        passages_checked: checked,
        measure: measures(),
        caveats,
        paraphrase_note: paraphrase_note(),
    };
    store(conn, &report, &used_keys)?;
    Ok(report)
}

/// Quotations cited from evidence that OCR read: found in the OCR text is not the same as word for
/// word in the original, until the student has compared them with the picture (ADR-0053).
fn ocr_quotation_flags(conn: &Connection, body: &Value) -> rusqlite::Result<Vec<OriginalityFlag>> {
    fn walk(v: &Value, seg: Option<&str>, out: &mut Vec<(String, String)>) {
        let seg = v.pointer("/attrs/segmentId").and_then(Value::as_str).or(seg);
        if v["type"] == "citation" {
            for e in v
                .pointer("/attrs/evidenceIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let (Some(e), Some(s)) = (e.as_str(), seg) {
                    out.push((s.to_string(), e.to_string()));
                }
            }
        }
        for c in v["content"].as_array().into_iter().flatten() {
            walk(c, seg, out);
        }
    }
    let mut cited = Vec::new();
    walk(body, None, &mut cited);
    let mut flags = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (seg, eid) in cited {
        if !seen.insert(eid.clone()) {
            continue;
        }
        let Ok(id) = eid.parse() else { continue };
        let Some(e) = crate::research::evidence_item(conn, id)? else {
            continue;
        };
        if e.kind != csm::EvidenceKind::Quote {
            continue;
        }
        let (kind, message, fix) = match e.ocr {
            Some(csm::OcrCheck::Unconfirmed) => (
                "quotation_ocr_unconfirmed",
                "This quotation was found in text that OCR read off a picture, and nobody has compared it with the picture yet.",
                "Open the evidence and compare the words with the picture. OCR can misread letters, so it is not yet known to be word for word.",
            ),
            Some(csm::OcrCheck::Differs) => (
                "quotation_ocr_differs",
                "You compared this quotation with the picture and found that OCR misread it.",
                "Correct the quotation from the picture.",
            ),
            _ => continue,
        };
        flags.push(OriginalityFlag {
            kind: kind.into(),
            message: message.into(),
            fix: fix.into(),
            segment_id: Some(seg),
            record_id: Some(eid),
            paper: vec![MarkedPiece {
                text: e.text.clone(),
                mark: WordMark::Different,
            }],
            source: Vec::new(),
        });
    }
    Ok(flags)
}

#[allow(clippy::too_many_arguments)]
fn quotation_flag(
    b: &PaperBlock,
    toks: &[Tok],
    (qs, qe): (usize, usize),
    regions: &[(usize, usize)],
    sents: &[(usize, usize)],
    sources: &Corpus,
    asset_sources: &HashMap<String, Vec<String>>,
    found: &[Found],
    flags: &mut Vec<OriginalityFlag>,
) {
    let quote = &b.text[qs..qe];
    let q0 = toks.partition_point(|t| (t.start as usize) < qs);
    let q1 = toks.partition_point(|t| (t.end as usize) <= qe);
    if q1 <= q0 || q1 - q0 < 4 {
        return;
    }
    let first = sents.iter().position(|&(a, e)| q0 >= a && q0 < e).unwrap_or(0);
    let last = sents
        .iter()
        .position(|&(a, e)| q1 > a && q1 - 1 < e)
        .unwrap_or(first);
    let (rs, re) = (regions[first].0, regions[last].1);
    let mut cited: Vec<String> = b
        .cites
        .iter()
        .filter(|c| c.pos >= rs && c.pos < re)
        .flat_map(|c| c.sources.clone())
        .collect();
    if let Some(next) = b.cites.iter().find(|c| c.pos >= qe) {
        cited.extend(next.sources.clone());
    }
    if cited.is_empty() {
        return;
    }
    // The cited sources' files that Folio has text for.
    let files: Vec<usize> = sources
        .meta
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            m.asset_id
                .as_ref()
                .and_then(|a| asset_sources.get(a))
                .is_some_and(|ss| ss.iter().any(|s| cited.contains(s)))
        })
        .map(|(i, _)| i)
        .collect();
    if files.is_empty() {
        return;
    }
    if files
        .iter()
        .any(|&i| quotation_in(&sources.index.texts[i].text, quote))
    {
        return;
    }
    let near = found.iter().find(|f| {
        !f.paper && files.contains(&(f.m.text as usize)) && (f.m.p0 as usize) < q1 && (f.m.p1 as usize) > q0
    });
    let name = &sources.meta[files[0]].name;
    match near {
        Some(f) => {
            let src = &sources.index.texts[f.m.text as usize];
            flags.push(OriginalityFlag {
                kind: "quotation_differs".into(),
                message: format!(
                    "This quotation is not word for word what {} says. The differing words are marked.",
                    sources.meta[f.m.text as usize].name
                ),
                fix: "Copy the words exactly as the source has them. Mark words you leave out with an ellipsis (…) and words you add with square brackets.".into(),
                segment_id: Some(b.segment_id.clone()),
                record_id: asset_sources.get(sources.meta[f.m.text as usize].asset_id.as_deref().unwrap_or("")).and_then(|v| v.first().cloned()),
                paper: pieces(&b.text, toks, f.m.p0 as usize, f.m.p1 as usize, &f.m.paper_marks),
                source: pieces(&src.text, &src.toks, f.m.s0 as usize, f.m.s1 as usize, &f.m.source_marks),
            });
        }
        None => flags.push(OriginalityFlag {
            kind: "quotation_not_found".into(),
            message: format!("Folio could not find these quoted words in {name}, the source cited for them."),
            fix: "Check the quotation against the original. If it comes from a page that is not in the file, or from another source, cite that instead.".into(),
            segment_id: Some(b.segment_id.clone()),
            record_id: cited.first().cloned(),
            paper: vec![MarkedPiece {
                text: quote.to_string(),
                mark: WordMark::Different,
            }],
            source: Vec::new(),
        }),
    }
}

fn store(conn: &Connection, r: &OriginalityReport, used: &[String]) -> rusqlite::Result<()> {
    let json = serde_json::to_string(r).unwrap_or_else(|_| "{}".into());
    if !store_row(conn, &r.document_id, r.revision, &json, r.computed_at)? {
        // A check of a later version finished first: keep its report (and its cache rows).
        return Ok(());
    }
    // Keep only this paper's cache rows that the check just used.
    let keep = serde_json::to_string(used).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "DELETE FROM originality_cache WHERE document_id = ?1 AND key NOT IN (SELECT value FROM json_each(?2))",
        params![r.document_id, keep],
    )?;
    Ok(())
}

/// Store a paper's report unless the stored one is for a later version. Two checks of one paper
/// can run at once (one per save); the older one may finish last, and must not leave the paper
/// with an out-of-date report (found by the use-case scenarios: a 30,000-word thesis saved twice
/// while the first check ran stayed "out of date" until the next save). Returns whether it was
/// stored.
fn store_row(
    conn: &Connection,
    document_id: &str,
    revision: u64,
    json: &str,
    computed_at: i64,
) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "INSERT INTO originality_reports (document_id, revision, report, computed_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(document_id) DO UPDATE SET revision = excluded.revision, report = excluded.report,
             computed_at = excluded.computed_at
         WHERE excluded.revision >= originality_reports.revision",
        params![document_id, revision as i64, json, computed_at],
    )?;
    Ok(n > 0)
}

/// The stored report for a paper, marked stale when the paper has been saved since.
pub fn report(conn: &Connection, document_id: &str) -> rusqlite::Result<Option<OriginalityReport>> {
    let row: Option<String> = conn
        .query_row(
            "SELECT report FROM originality_reports WHERE document_id = ?1",
            [document_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(mut r) = row.and_then(|s| serde_json::from_str::<OriginalityReport>(&s).ok()) else {
        return Ok(None);
    };
    let now: Option<i64> = conn
        .query_row(
            "SELECT revision FROM documents WHERE id = ?1",
            [document_id],
            |r| r.get(0),
        )
        .optional()?;
    r.stale = now.is_none_or(|n| n as u64 != r.revision);
    Ok(Some(r))
}

/// The similarity measures, in words.
pub fn measures() -> Vec<String> {
    vec![
        format!(
            "Exact: at least {} words in a row the same as the file, character for character once spacing, typographic forms (curly quotes, ligatures) and a PDF's line-break hyphens are set aside.",
            engine::SEED
        ),
        "Near-exact: the same words in the same order, but case, punctuation, accents or look-alike letters from another alphabet differ.".into(),
        format!(
            "Edited copy: in a sentence with at least {} content words, at least {:.0} % of them (compared by stem, so “studies” meets “study”) are in one stretch of the file, and at least {:.0} % of those keep the file's order.",
            engine::MIN_CONTENT,
            engine::EDIT_OVERLAP * 100.0,
            engine::EDIT_ORDER * 100.0
        ),
        format!(
            "Patchwriting: at least {:.0} % of the sentence's content words (and at least {}) are in one stretch of the file, in any order.",
            engine::PATCH_OVERLAP * 100.0,
            engine::MIN_SHARED
        ),
        format!(
            "Short: an exact or near-exact run under {} words, counted with common phrases.",
            engine::SHORT
        ),
    ]
}

/// How to paraphrase: a learning note, not a rewrite.
pub fn paraphrase_note() -> Vec<String> {
    vec![
        "Read the passage until you can explain it without looking. Then put it out of sight.".into(),
        "Write the idea as you would explain it to a classmate: your own sentence structure, not the source's sentence with words swapped.".into(),
        "Look back at the source. Any run of its distinctive words that you kept should be changed or put in quotation marks.".into(),
        "Technical terms with no other name can stay as they are; they do not need quotation marks.".into(),
        "Cite the source after a paraphrase too: the words are yours, the idea is not.".into(),
        "If the exact wording matters to your point, quote it instead of paraphrasing.".into(),
    ]
}

// ---------------------------------------------------------------------------------------------
// The citation check's quotation findings (citecheck)

/// Quotations in the project's papers that are not word for word in the source their citation
/// names (ellipses and square brackets allowed). For the citation check; cheap (no index).
pub fn quotation_findings(conn: &Connection) -> rusqlite::Result<Vec<CheckFinding>> {
    if !has_table(conn, "documents")? {
        return Ok(Vec::new());
    }
    let resolver = Resolver::load(conn)?;
    let mut asset_of: HashMap<String, String> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT id, asset_id FROM sources WHERE asset_id IS NOT NULL")?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (s, a) = r?;
            asset_of.insert(s, a);
        }
    }
    let mut texts: HashMap<String, Option<String>> = HashMap::new();
    let mut out = Vec::new();
    for d in crate::citecheck::documents(conn)? {
        let Some((_, _, body)) = crate::citecheck::document_body(conn, &d.id)? else {
            continue;
        };
        let (blocks, _) = flatten(&body, &resolver);
        for b in &blocks {
            let toks = plain_toks(&b.text);
            let sents = engine::sentences(&b.text, &toks);
            let mut spans = quote_spans(&b.text);
            if b.block_quote {
                spans.push((0, b.text.len()));
            }
            for (qs, qe) in spans {
                let quote = &b.text[qs..qe];
                if engine::words(quote).len() < 4 {
                    continue;
                }
                let q0 = toks.partition_point(|t| (t.start as usize) < qs);
                let first = sents.iter().position(|&(a, e)| q0 >= a && q0 < e).unwrap_or(0);
                let rs = if first == 0 {
                    0
                } else {
                    toks[sents[first].0].start as usize
                };
                let mut cited: Vec<String> = b
                    .cites
                    .iter()
                    .filter(|c| c.pos >= rs && c.pos <= qe + 40)
                    .flat_map(|c| c.sources.clone())
                    .collect();
                cited.dedup();
                let mut any_text = false;
                let mut found = false;
                for s in &cited {
                    let Some(a) = asset_of.get(s) else { continue };
                    let t = texts
                        .entry(a.clone())
                        .or_insert_with(|| asset_text(conn, a).ok().flatten());
                    if let Some(t) = t {
                        any_text = true;
                        if quotation_in(t, quote) {
                            found = true;
                        }
                    }
                }
                if any_text && !found {
                    let short: String = quote.chars().take(60).collect();
                    out.push(CheckFinding {
                        kind: "quotation_not_word_for_word".into(),
                        severity: FindingSeverity::Problem,
                        message: format!(
                            "In “{}”, the quotation “{}{}” is not word for word in the source it cites.",
                            d.name,
                            short,
                            if quote.chars().count() > 60 { "…" } else { "" }
                        ),
                        fix: "Copy the words exactly as the source has them (an ellipsis for words left out, square brackets for words added). The originality check marks the differing words.".into(),
                        record_id: Some(d.id.clone()),
                    });
                }
            }
        }
    }
    Ok(out)
}

fn asset_text(conn: &Connection, asset: &str) -> rusqlite::Result<Option<String>> {
    let mut st = conn.prepare("SELECT text FROM asset_segments WHERE asset_id = ?1 ORDER BY seq")?;
    let parts: Vec<String> = st.query_map([asset], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok((!parts.is_empty()).then(|| parts.join("\n")))
}

// ---------------------------------------------------------------------------------------------
// Meaning-level matching (an embedding model's judgement, shown apart)

/// Sentences of a paper worth comparing by meaning (eight words or more): (segment, sentence).
pub fn meaning_sentences(
    conn: &Connection,
    document_id: &str,
) -> rusqlite::Result<Option<Vec<(String, String)>>> {
    let Some((_, _, body)) = crate::citecheck::document_body(conn, document_id)? else {
        return Ok(None);
    };
    let resolver = Resolver::load(conn)?;
    let (blocks, _) = flatten(&body, &resolver);
    let mut out = Vec::new();
    for b in blocks {
        let toks = plain_toks(&b.text);
        for (a, z) in engine::sentences(&b.text, &toks) {
            if z - a >= 8 {
                let s = b.text[toks[a].start as usize..toks[z - 1].end as usize].to_string();
                out.push((b.segment_id.clone(), s));
            }
        }
    }
    Ok(Some(out))
}

/// Pair each sentence with its closest source passage by the model's vectors.
pub fn meaning_report(
    document_id: &str,
    model: &str,
    sentences: &[(String, String)],
    sentence_vectors: &[Vec<f32>],
    passages: &[crate::retrieval::Candidate],
    passage_vectors: &HashMap<String, Vec<f32>>,
    threshold: f64,
) -> MeaningReport {
    let usable: Vec<(usize, &Vec<f32>)> = passages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| passage_vectors.get(&p.digest).map(|v| (i, v)))
        .collect();
    let vecs: Vec<Vec<f32>> = usable.iter().map(|(_, v)| (*v).clone()).collect();
    let pairs = engine::meaning_pairs(sentence_vectors, &vecs, threshold as f32);
    let matches = pairs
        .into_iter()
        .filter_map(|(si, pj, c)| {
            let (seg, sentence) = sentences.get(si)?;
            let p = &passages[usable[pj].0];
            Some(MeaningMatch {
                segment_id: seg.clone(),
                sentence: sentence.clone(),
                passage: p.text.clone(),
                place: MatchPlace {
                    kind: "source".into(),
                    asset_id: Some(p.asset_id.to_string()),
                    source_ids: Vec::new(),
                    document_id: None,
                    segment_id: None,
                    name: p.asset_name.clone(),
                    page_start: p.locator.page,
                    page_end: p.locator.page,
                    line_start: p.locator.line_start,
                    line_end: p.locator.line_end,
                    char_start: p.locator.char_start,
                    char_end: p.locator.char_end,
                },
                similarity: ((c as f64) * 100.0).round() / 100.0,
            })
        })
        .collect();
    MeaningReport {
        document_id: document_id.to_string(),
        model: Some(model.to_string()),
        note: (usable.len() < passages.len()).then(|| {
            format!(
                "{} of {} source passages have no vector from this model yet and were not compared.",
                passages.len() - usable.len(),
                passages.len()
            )
        }),
        threshold,
        matches,
    }
}

// ---------------------------------------------------------------------------------------------
// Reports for the instructor

/// The report as blocks: summary by category, per source, other things to check, the measures
/// and the caveats.
pub fn report_blocks(r: &OriginalityReport) -> Vec<Block> {
    let mut b = vec![Block::H(2, format!("Originality check — {}", r.document_name))];
    b.push(Block::P(format!(
        "Checked {} (revision {}{}) against {} project file(s) and {} other paper(s), offline. {} of the paper's {} words are in a match.",
        crate::provreport::when(r.computed_at),
        r.revision,
        if r.stale { "; the paper has been saved since" } else { "" },
        r.corpus.files,
        r.corpus.other_papers,
        r.matched_words,
        r.paper_words
    )));
    b.push(Block::Table(
        vec![
            "What the record shows".into(),
            "Words".into(),
            "Share of the paper".into(),
            "Matches".into(),
        ],
        r.categories
            .iter()
            .map(|c| {
                vec![
                    judgement_label(c.judgement).into(),
                    c.words.to_string(),
                    format!("{:.1} %", c.share_percent),
                    c.matches.to_string(),
                ]
            })
            .collect(),
    ));
    if !r.sources.is_empty() {
        b.push(Block::H(3, "By source".into()));
        b.push(Block::Table(
            vec![
                "File or paper".into(),
                "Words matched".into(),
                "Matches".into(),
                "To review".into(),
            ],
            r.sources
                .iter()
                .map(|s| {
                    vec![
                        if s.marks.is_empty() {
                            s.name.clone()
                        } else {
                            format!("{} ({})", s.name, crate::research::marks_words(&s.marks))
                        },
                        s.words.to_string(),
                        s.matches.to_string(),
                        s.to_review.to_string(),
                    ]
                })
                .collect(),
        ));
    }
    if !r.flags.is_empty() {
        b.push(Block::H(3, "Also to check".into()));
        b.push(Block::Bullets(
            r.flags.iter().map(|f| f.message.clone()).collect(),
        ));
    }
    b.push(Block::H(3, "How matches are found".into()));
    b.push(Block::Bullets(r.measure.clone()));
    b.push(Block::H(3, "What these numbers are not".into()));
    b.push(Block::Bullets(r.caveats.clone()));
    b
}

/// The originality sections for the project report: every paper's stored report.
pub fn instructor_blocks(conn: &Connection) -> rusqlite::Result<Vec<Block>> {
    if !has_table(conn, "originality_reports")? {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT o.document_id FROM originality_reports o JOIN documents d ON d.id = o.document_id
             WHERE d.status = 'active' ORDER BY d.created_at",
        )?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(r) = report(conn, &id)? {
            out.extend(report_blocks(&r));
        }
    }
    Ok(out)
}

/// One paper's originality report as Markdown and HTML, with the record's fingerprint.
pub fn rendered(conn: &Connection, document_id: &str) -> rusqlite::Result<Option<csm::RenderedReport>> {
    let Some(r) = report(conn, document_id)? else {
        return Ok(None);
    };
    let mut blocks = report_blocks(&r);
    let (footer, fingerprint, intact) = crate::provreport::record_footer(conn)?;
    blocks.push(footer);
    let title = format!("Originality check — {}", r.document_name);
    Ok(Some(csm::RenderedReport {
        markdown: crate::provreport::markdown(&blocks),
        html: crate::provreport::html(&title, &blocks),
        title,
        fingerprint,
        record_intact: intact,
    }))
}

// ---------------------------------------------------------------------------------------------
// The background task

/// The scheduler job: input `{ project_id, document_id }`.
pub fn jobs() -> Vec<(&'static str, crate::scheduler::Job)> {
    vec![(TASK, Arc::new(job) as crate::scheduler::Job)]
}

fn job(ctx: &crate::scheduler::JobCtx<'_>, input: &Value) -> Result<Value, crate::scheduler::JobFailure> {
    use crate::scheduler::JobFailure;
    let fail = |m: &str| JobFailure::Failed(m.to_string());
    let project: csm::Id<csm::kinds::Project> = input["project_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("The check request was incomplete."))?;
    let doc = input["document_id"]
        .as_str()
        .ok_or_else(|| fail("The check request was incomplete."))?;
    let conn =
        crate::project::connect(ctx.data_root(), project).map_err(|_| fail("Could not open the project."))?;
    let mut progress = |d: u64, t: u64| ctx.progress(d, Some(t)).is_ok();
    match check(&conn, doc, &mut progress) {
        Ok(r) => {
            ctx.changed();
            Ok(json!({
                "document_id": r.document_id, "revision": r.revision, "matches": r.matches.len(),
                "passages_checked": r.passages_checked, "passages_reused": r.passages_reused,
                "duration_ms": r.duration_ms,
            }))
        }
        Err(CheckError::Cancelled) => Err(JobFailure::Cancelled),
        Err(CheckError::NotFound) => Err(fail("That paper is not in this project.")),
        Err(CheckError::Storage(e)) => {
            tracing::error!(error = %e, "originality check failed");
            Err(fail("Folio could not read or save the check."))
        }
    }
}

/// Queue a check of a paper, unless one is already waiting for it.
pub fn enqueue(
    app: &Connection,
    project: csm::Id<csm::kinds::Project>,
    document_id: &str,
    correlation: &str,
) -> rusqlite::Result<Option<csm::TaskSummary>> {
    let waiting: i64 = app.query_row(
        "SELECT COUNT(*) FROM tasks WHERE kind = ?1 AND state = 'queued' AND project_id = ?2
           AND json_extract(input, '$.document_id') = ?3",
        params![TASK, project.to_string(), document_id],
        |r| r.get(0),
    )?;
    if waiting > 0 {
        return Ok(None);
    }
    crate::tasks::enqueue(
        app,
        &csm::Actor::System,
        correlation,
        crate::tasks::NewTask {
            project_id: Some(project),
            kind: TASK,
            class: csm::ResourceClass::Io,
            label: "Originality check",
            input: json!({ "project_id": project.to_string(), "document_id": document_id }),
        },
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotations_allow_ellipses_brackets_and_pdf_artefacts_but_not_changed_words() {
        let src = "The results were, in most cases, consis-\ntent with the “first” model of change.";
        assert!(quotation_in(
            src,
            "The results were, in most cases, consistent with the \"first\" model"
        ));
        assert!(quotation_in(
            src,
            "The results were … consistent with the “first” model"
        ));
        assert!(quotation_in(src, "[t]he results were, in most cases, consistent"));
        assert!(!quotation_in(src, "The results were, in all cases, consistent"));
        assert!(!quotation_in(src, "the results were, in most cases, consistent"));
    }

    #[test]
    fn locators_are_read_as_file_pages_or_counted_from_the_first_printed_page() {
        assert_eq!(locator_pages("p. 12", None), vec![(12, 12)]);
        assert_eq!(locator_pages("pp. 247–249", Some(245)), vec![(247, 249), (3, 5)]);
        assert!(locator_pages("chap. one", None).is_empty());
    }

    #[test]
    fn an_older_check_finishing_last_never_replaces_the_newer_report() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(
            "CREATE TABLE originality_reports (document_id TEXT PRIMARY KEY, revision INTEGER NOT NULL,
                 report TEXT NOT NULL, computed_at INTEGER NOT NULL);",
        )
        .expect("table");
        let stored = |conn: &Connection| -> (i64, String) {
            conn.query_row(
                "SELECT revision, report FROM originality_reports WHERE document_id = 'd'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("row")
        };
        assert!(store_row(&conn, "d", 2, "two", 1).expect("store"));
        assert!(store_row(&conn, "d", 3, "three", 2).expect("store"));
        // The check of version 2 finishes after the check of version 3.
        assert!(!store_row(&conn, "d", 2, "two again", 3).expect("store"));
        assert_eq!(stored(&conn), (3, "three".to_string()));
        // The same version checked again (e.g. asked for by the student) replaces it.
        assert!(store_row(&conn, "d", 3, "three again", 4).expect("store"));
        assert_eq!(stored(&conn), (3, "three again".to_string()));
    }

    #[test]
    fn quote_spans_pair_curly_and_straight_marks() {
        let t = "He said “one two” and \"three\".";
        let s = quote_spans(t);
        assert_eq!(s.len(), 2);
        assert_eq!(&t[s[0].0..s[0].1], "one two");
        assert_eq!(&t[s[1].0..s[1].1], "three");
    }

    #[test]
    fn short_and_boilerplate_runs_are_common_phrases() {
        let w = norm_words("in the context of the");
        assert!(common_phrase(&w).is_some());
        let w = norm_words("it is important to note that the results of this study");
        assert!(common_phrase(&w).is_some());
        let w = norm_words("glacial meltwater pulses reorganised the deep Atlantic overturning circulation");
        assert!(common_phrase(&w).is_none());
    }
}
