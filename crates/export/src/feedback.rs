//! The feedback PDF (ADR-0070): for the instructor's grade book. A cover, the paper with the
//! instructor's comments and highlights as balloons in the margin (as the PDF with comments,
//! ADR-0066), then the instructor's sections (rubric with levels, points and fields; questions
//! for the student; an overview of the record and the document's health), with the submission's
//! record fingerprint at the foot of every page. Every number in it is the instructor's choice or
//! a count Folio recorded; nothing is a verdict on authorship.

use csm::ReportLang;
use serde_json::Value;

use crate::instructor::{front, layout};
use crate::model::{self, Block, CommentNote, Run};
use crate::{pdf, Assets, ExportError, ReportBlock, Settings, Source};

/// What the feedback is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackFacts {
    pub paper: String,
    pub project: String,
    pub instructor: String,
    /// The instructor's key fingerprint (short form).
    pub instructor_key: String,
    /// When it was made, as written for people.
    pub made: String,
    /// The submission's record fingerprint (when it was reviewed).
    pub fingerprint: String,
}

const ES: &[(&str, &str)] = &[
    ("Feedback", "Comentarios del profesor"),
    ("Instructor: {} (key {})", "Profesor: {} (clave {})"),
    ("Made by Folio on {}", "Generado por Folio el {}"),
    (
        "Record fingerprint of the submission: {}",
        "Huella del registro de la entrega: {}",
    ),
    ("Folio record fingerprint: {}", "Huella del registro de Folio: {}"),
    ("Feedback: {}", "Comentarios: {}"),
];

fn tr(l: ReportLang, en: &'static str) -> &'static str {
    match l {
        ReportLang::Es => ES.iter().find(|(k, _)| *k == en).map(|(_, v)| *v).unwrap_or(en),
        ReportLang::En => en,
    }
}

fn fill(l: ReportLang, en: &'static str, values: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = tr(l, en);
    let mut i = 0;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        out.push_str(values.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// Write the feedback PDF. `body` carries `folioComment` marks with the comments' numbers;
/// `sections` are given already in `l` (the paper and the instructor's words are never
/// translated).
#[allow(clippy::too_many_arguments)]
pub fn feedback_pdf(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
    facts: &FeedbackFacts,
    comments: &[CommentNote],
    sections: &[Vec<ReportBlock>],
    l: ReportLang,
) -> Result<Vec<u8>, ExportError> {
    let mut doc = model::build(body, settings, sources)?;
    let paper_blocks = std::mem::take(&mut doc.blocks);
    let mut blocks = vec![
        front(tr(l, "Feedback"), true),
        front(&facts.paper, false),
        front(&facts.project, false),
        front(
            &fill(
                l,
                "Instructor: {} (key {})",
                &[&facts.instructor, &facts.instructor_key],
            ),
            false,
        ),
        front(&fill(l, "Made by Folio on {}", &[&facts.made]), false),
        front(
            &fill(
                l,
                "Record fingerprint of the submission: {}",
                &[&facts.fingerprint],
            ),
            false,
        ),
    ];
    let cover_end = blocks.len();
    blocks.push(Block::PageBreak);
    blocks.extend(paper_blocks);
    let single_from = blocks.len();
    let restart = (doc.sections.len() > 1).then(|| {
        let mut first = doc.sections[0].clone();
        first.start = model::Start::NextPage;
        doc.sections.push(first);
        doc.sections.len() - 1
    });
    let mut list = 20_000;
    for (i, s) in sections.iter().enumerate() {
        match restart {
            Some(n) if i == 0 => blocks.push(Block::SectionBreak(n)),
            _ => blocks.push(Block::PageBreak),
        }
        layout(s, &mut list, &mut blocks);
    }
    let end = blocks.len();
    doc.blocks = blocks;
    doc.title = fill(l, "Feedback: {}", &[&facts.paper]);
    doc.title_page = false;
    doc.header = None;
    doc.footer = Some(fill(l, "Folio record fingerprint: {}", &[&facts.fingerprint]));
    doc.single_spaced = vec![0..cover_end, single_from..end];
    // Only open comments are drawn in the margin; marks of others are dropped.
    doc.comments = comments.iter().filter(|c| !c.resolved).cloned().collect();
    let keep: Vec<u32> = doc.comments.iter().map(|c| c.number).collect();
    let tidy = |runs: &mut Vec<Run>| {
        for r in runs.iter_mut() {
            r.comments.retain(|n| keep.contains(n));
        }
    };
    for b in &mut doc.blocks {
        match b {
            Block::P(p) => tidy(&mut p.runs),
            Block::Table(t) => {
                for c in t.rows.iter_mut().flatten() {
                    tidy(&mut c.runs);
                }
            }
            _ => {}
        }
    }
    for n in &mut doc.notes {
        tidy(n);
    }
    if doc.needs_pages() {
        for _ in 0..3 {
            let pages = pdf::page_map(&doc, assets);
            if !doc.fill_pages(&pages) {
                break;
            }
        }
    }
    Ok(pdf::write(&doc, assets))
}
