//! The originality check: the paper's words compared with the project's own files, every match
//! judged from Folio's own record (quotation marks, citations, where the words came in), never
//! from guesses about style.
//!
//! * **Exact and explainable.** Every match carries both texts with the differing words marked
//!   and the exact place in the file (page, lines, characters). The similarity measure for a
//!   close paraphrase is stated in words with its counts ("11 of 14 content words …").
//! * **No single score.** Matched words are counted by recorded category; the shares say what
//!   they are a share of, and the caveats say what Folio cannot know.
//! * **Meaning-level matches** come from an embedding model, are labelled as such and are never
//!   counted with the word matches.
//! * **On the student's side.** Each judgement explains itself and says how to fix it (quote,
//!   cite, paraphrase further); Folio never rewrites the paper.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::TimestampMs;

/// How the paper's words match the file's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MatchKind {
    /// Character for character (runs of whitespace aside).
    Exact,
    /// The same words; only case, punctuation, accents, look-alike letters, or a PDF's line-break
    /// hyphens differ.
    NearExact,
    /// Lightly edited copy: most content words kept, mostly in the same order.
    Edited,
    /// Patchwriting: many of the source's content words, some swapped or moved.
    Patchwriting,
}

/// What Folio's record says about a match, and so what (if anything) needs doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MatchJudgement {
    /// In quotation marks (or a block quotation) with a citation to this source.
    QuotedCited,
    /// In quotation marks, but no citation to this source.
    QuotedNotCited,
    /// Cited, but the words are too close to the source to count as a paraphrase.
    CitedNotQuoted,
    /// Neither quoted nor cited.
    NotCited,
    /// A common academic phrase or a very short match.
    CommonPhrase,
    /// The student's own writing elsewhere in this project (another paper).
    OwnWriting,
    /// Words that came into the paper through an accepted AI suggestion or a paste, and are not
    /// quoted and cited.
    AiOrPaste,
}

/// How one word (or the text between words) compares with the other side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WordMark {
    /// The same word.
    Same,
    /// The same word in another form (case, punctuation, accents, look-alike letters, or a
    /// different ending such as "studies"/"study").
    Form,
    /// Not on the other side.
    Different,
    /// Spaces and punctuation between words.
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MarkedPiece {
    pub text: String,
    pub mark: WordMark,
}

/// Where the matching words are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MatchPlace {
    /// `source` (a project file) or `paper` (another paper in this project).
    pub kind: String,
    /// The file (`ast_…`), for a source.
    pub asset_id: Option<String>,
    /// The source records for that file (`src_…`); empty when the file has none.
    pub source_ids: Vec<String>,
    /// The other paper (`doc_…`) and its passage (`seg_…`).
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
    /// The file's or paper's name.
    pub name: String,
    /// Page of the file (PDFs), first and last.
    pub page_start: Option<u32>,
    pub page_end: Option<u32>,
    pub line_start: u32,
    pub line_end: u32,
    pub char_start: u32,
    pub char_end: u32,
}

/// The stated similarity measure for an edited copy or patchwriting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Similarity {
    /// Content words (not stop words) in the paper's sentence.
    pub content_words: u32,
    /// Of those, how many (by word stem) are also in the source passage.
    pub shared: u32,
    /// Of the shared ones, how many keep the source's order (longest common subsequence).
    pub in_order: u32,
    /// The measure in words.
    pub description: String,
}

/// How the matching words came into the paper, from the passage's recorded origins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Arrival {
    /// `ai_suggestion`, `pasted_external`, `pasted_evidence` or `pasted_paper`.
    pub kind: String,
    /// The suggestion, evidence or address, when recorded.
    pub reference: Option<String>,
    /// True when Folio found the matching words in the recorded suggestion or evidence itself;
    /// false when only the passage is known to have received such text.
    pub words_in_it: bool,
}

/// One match between the paper and a project file (or another paper).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OriginalityMatch {
    /// Stable within a report: passage, kind and place.
    pub id: String,
    /// The paper's passage (`seg_…`).
    pub segment_id: String,
    /// Where in that passage's plain text (characters).
    pub paper_start: u32,
    pub paper_end: u32,
    pub kind: MatchKind,
    /// Words of the paper in this match.
    pub words: u32,
    pub paper: Vec<MarkedPiece>,
    pub source: Vec<MarkedPiece>,
    pub place: MatchPlace,
    /// For edited copy and patchwriting.
    pub similarity: Option<Similarity>,
    /// In quotation marks or a block quotation.
    pub quoted: bool,
    /// A citation to this source covers these words (same sentence, or the passage's next
    /// citation).
    pub cited: bool,
    /// The paper cites this source somewhere else.
    pub cited_elsewhere: bool,
    pub arrived: Vec<Arrival>,
    pub judgement: MatchJudgement,
    /// Why, in plain words.
    pub explanation: String,
    /// What the student can do (Folio never rewrites for them).
    pub fix: String,
}

/// Matched words in one category.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CategoryCount {
    pub judgement: MatchJudgement,
    /// Words of the paper counted here (each word once, under the most serious category that
    /// covers it).
    pub words: u32,
    pub matches: u32,
    /// `words` as a share of the paper's words, one decimal.
    pub share_percent: f64,
}

/// Matches with one file or paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceTally {
    pub place_kind: String,
    pub asset_id: Option<String>,
    pub document_id: Option<String>,
    pub source_ids: Vec<String>,
    pub name: String,
    pub words: u32,
    pub matches: u32,
    /// Matches that need something done (not quoted-and-cited, not common phrases, not own
    /// writing).
    pub to_review: u32,
    /// Cautions on the source (user-generated, contested).
    #[serde(default)]
    #[ts(as = "Option<Vec<crate::SourceMark>>", optional)]
    pub marks: Vec<crate::SourceMark>,
}

/// Something else to check: a cited page, a quotation, a figure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OriginalityFlag {
    /// `cited_page_mismatch`, `quotation_differs`, `quotation_not_found`, `figure_without_credit`,
    /// `figure_without_source`.
    pub kind: String,
    pub message: String,
    pub fix: String,
    pub segment_id: Option<String>,
    /// The source, evidence or file it is about.
    pub record_id: Option<String>,
    pub paper: Vec<MarkedPiece>,
    pub source: Vec<MarkedPiece>,
}

/// What was compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CorpusSummary {
    /// Project files with text.
    pub files: u32,
    /// Files that have no text yet (not extracted, failed, or pictures without OCR): not compared.
    pub files_without_text: Vec<String>,
    /// Other papers of this project.
    pub other_papers: u32,
}

/// `originality.report`: the originality check of one paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OriginalityReport {
    pub document_id: String,
    pub document_name: String,
    /// The paper's revision this report is for.
    #[ts(type = "number")]
    pub revision: u64,
    /// True when the paper has been saved since (filled when read).
    pub stale: bool,
    #[ts(type = "number")]
    pub computed_at: TimestampMs,
    #[ts(type = "number")]
    pub duration_ms: u64,
    pub paper_words: u32,
    /// Words of the paper in any match (each once).
    pub matched_words: u32,
    pub categories: Vec<CategoryCount>,
    pub sources: Vec<SourceTally>,
    pub matches: Vec<OriginalityMatch>,
    pub flags: Vec<OriginalityFlag>,
    pub corpus: CorpusSummary,
    /// Passages whose matches were reused from the last check (unchanged text and files).
    pub passages_reused: u32,
    pub passages_checked: u32,
    /// The similarity measures, in words.
    pub measure: Vec<String>,
    /// What these numbers are not.
    pub caveats: Vec<String>,
    /// How to paraphrase (a learning note, not a rewrite).
    pub paraphrase_note: Vec<String>,
}

/// One sentence of the paper close in meaning to a source passage, as an embedding model judged
/// it. Never counted with the word matches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MeaningMatch {
    pub segment_id: String,
    pub sentence: String,
    pub passage: String,
    pub place: MatchPlace,
    /// Cosine similarity of the two vectors, two decimals.
    pub similarity: f64,
}

/// `originality.meaning`: meaning-level matches, labelled with the model that judged them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MeaningReport {
    pub document_id: String,
    /// The embedding model, in words; None when none could be used.
    pub model: Option<String>,
    /// Why there are no results, when there are none for a reason.
    pub note: Option<String>,
    /// The cut-off used.
    pub threshold: f64,
    pub matches: Vec<MeaningMatch>,
}
