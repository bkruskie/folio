//! The instructor report: one PDF with the paper, the citation verification report, the AI
//! usage statement and the process (provenance) summary, every page carrying the record's
//! fingerprint (the last hash of Folio's hash-chained record when the report was made), so a
//! reader can match the printout to the project's record. Every section is written by Folio
//! from its records; nothing is a verdict on authorship.

use csm::ReportLang;
use serde::Deserialize;
use serde_json::Value;

use crate::model::{self, Block, Borders, Cell, ListMark, PKind, Para, Run, Table, TextAlign, VAlign};
use crate::{pdf, Assets, ExportError, Settings, Source};

/// One block of a report section (the shape `domain::provreport::blocks_json` writes).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReportBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    Bullets {
        items: Vec<String>,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

/// What the report is about and the record it was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportFacts {
    pub project: String,
    pub paper: String,
    /// When it was made, as written for people.
    pub made: String,
    /// The last hash of the record's chain.
    pub fingerprint: String,
    /// Whether the record's chain checked out when the report was made.
    pub record_intact: bool,
    /// Further sentences about the record, printed on the cover after the fingerprint: whether
    /// the project's data agreed with it, the checkpoints the student made, an earlier
    /// fingerprint the reader checked, and how to use checkpoints (audit O3).
    pub record_notes: Vec<String>,
}

fn plain(text: &str) -> Block {
    let mut p = Para::new(PKind::Plain, "normal", vec![Run::plain(text)]);
    p.fmt.first = Some(0);
    Block::P(p)
}

pub(crate) fn front(text: &str, bold: bool) -> Block {
    let mut p = Para::new(
        PKind::Front,
        "normal",
        vec![Run {
            text: text.into(),
            bold,
            ..Default::default()
        }],
    );
    p.fmt.first = Some(0);
    p.fmt.align = Some(TextAlign::Center);
    Block::P(p)
}

/// Report blocks to layout blocks; `list` numbers each bullet list apart.
pub(crate) fn layout(blocks: &[ReportBlock], list: &mut u32, out: &mut Vec<Block>) {
    for b in blocks {
        match b {
            ReportBlock::Heading { level, text } => {
                let level = (*level).clamp(1, 3);
                let mut p = Para::new(
                    PKind::Heading(level),
                    &format!("heading{level}"),
                    vec![Run {
                        text: text.clone(),
                        bold: true,
                        ..Default::default()
                    }],
                );
                p.fmt.align = Some(if level == 1 {
                    TextAlign::Center
                } else {
                    TextAlign::Left
                });
                out.push(Block::P(p));
            }
            ReportBlock::Paragraph { text } => out.push(plain(text)),
            ReportBlock::Bullets { items } => {
                *list += 1;
                for it in items {
                    let mut p = Para::new(
                        PKind::ListItem(ListMark {
                            marker: "\u{2022}".into(),
                            list: *list,
                            ordered: false,
                            level: 0,
                            start: 1,
                            style: "disc".into(),
                        }),
                        "normal",
                        vec![Run::plain(it)],
                    );
                    p.indent = 1;
                    p.fmt.left = Some(720);
                    p.fmt.first = Some(-360);
                    out.push(Block::P(p));
                }
            }
            ReportBlock::Table { header, rows } => {
                let cell = |t: &String| Cell {
                    runs: vec![Run::plain(t)],
                    colspan: 1,
                    rowspan: 1,
                    align: TextAlign::Left,
                    valign: VAlign::Top,
                    shade: None,
                    header: false,
                };
                let mut all = vec![header.iter().map(cell).collect::<Vec<_>>()];
                all.extend(rows.iter().map(|r| r.iter().map(cell).collect()));
                let mut head = vec![false; all.len()];
                head[0] = true;
                out.push(Block::Table(Table {
                    rows: all,
                    header: head,
                    widths: Vec::new(),
                    borders: Borders::Academic,
                    border_color: [0, 0, 0],
                    repeat_header: true,
                    seg: None,
                }));
            }
        }
    }
}

/// Write the instructor report as one PDF: a cover page, the paper as exported, then each
/// section (citation check, AI use, how the project was made) on its own pages, with the
/// record's fingerprint at the foot of every page.
pub fn instructor_pdf(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
    facts: &ReportFacts,
    sections: &[Vec<ReportBlock>],
) -> Result<Vec<u8>, ExportError> {
    instructor_pdf_in(body, settings, sources, assets, facts, sections, ReportLang::En)
}

/// As `instructor_pdf`, with the cover and Folio's headings in a language (ADR-0063). The
/// sections are given already in that language; the paper is never translated.
pub fn instructor_pdf_in(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
    facts: &ReportFacts,
    sections: &[Vec<ReportBlock>],
    l: ReportLang,
) -> Result<Vec<u8>, ExportError> {
    let mut doc = model::build(body, settings, sources)?;
    let paper_blocks = std::mem::take(&mut doc.blocks);
    let mut blocks = vec![
        front(l.tr("Instructor report"), true),
        front(&facts.paper, false),
        front(&facts.project, false),
        front(&l.fill("Made by Folio on {}", &[&facts.made]), false),
        front("", false),
    ];
    let contents = [
        l.tr("1. The paper, as exported").to_string(),
        l.tr("2. Citation check: every citation's six steps and the references")
            .to_string(),
        l.tr("3. Statement of AI use").to_string(),
        l.tr("4. How this project was made: the process record")
            .to_string(),
    ];
    let mut list = 10_000;
    let mut cover = vec![
        ReportBlock::Heading {
            level: 2,
            text: l.tr("Contents").into(),
        },
        ReportBlock::Bullets {
            items: contents.to_vec(),
        },
        ReportBlock::Heading {
            level: 2,
            text: l.tr("About this report").into(),
        },
        ReportBlock::Paragraph {
            text: l.tr("Every part was written by Folio from what it recorded while the student worked; no model wrote any of it. It shows what was recorded, and says so where something was not. It is not a verdict on who wrote the paper and does not try to detect AI by writing style.").into(),
        },
        ReportBlock::Paragraph {
            text: l.fill(
                "Record fingerprint: {}. This is the last entry of the project's hash-chained record when the report was made; it is printed at the foot of every page. {}",
                &[
                    &facts.fingerprint,
                    l.tr(if facts.record_intact {
                        "The record's chain checked out when the report was made."
                    } else {
                        "The record's chain did NOT check out when the report was made: an entry is missing or was changed."
                    }),
                ],
            ),
        },
    ];
    cover.extend(
        facts
            .record_notes
            .iter()
            .map(|t| ReportBlock::Paragraph { text: t.clone() }),
    );
    layout(&cover, &mut list, &mut blocks);
    let cover_end = blocks.len();
    blocks.push(Block::PageBreak);
    blocks.extend(paper_blocks);
    let single_from = blocks.len();
    // The report's own sections go back to the paper's first page setup: a paper that ends in
    // a two-column (or landscape) section must not pour the citation check and the record
    // into that section's columns.
    let restart = (doc.sections.len() > 1).then(|| {
        let mut first = doc.sections[0].clone();
        first.start = model::Start::NextPage;
        doc.sections.push(first);
        doc.sections.len() - 1
    });
    for (i, s) in sections.iter().enumerate() {
        match restart {
            Some(n) if i == 0 => blocks.push(Block::SectionBreak(n)),
            _ => blocks.push(Block::PageBreak),
        }
        layout(s, &mut list, &mut blocks);
    }
    let blocks_len = blocks.len();
    doc.blocks = blocks;
    doc.title = l.fill("Instructor report: {}", &[&facts.paper]);
    // One report, numbered throughout; the paper's own title page comes after the cover.
    doc.title_page = false;
    doc.header = None;
    doc.footer = Some(l.fill("Folio record fingerprint: {}", &[&facts.fingerprint]));
    let end = blocks_len;
    doc.single_spaced = vec![0..cover_end, single_from..end];
    // Contents lists and page cross-references in the paper get their pages, as in the
    // paper's own export (here the report's page numbers, which are the ones printed).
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
