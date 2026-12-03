//! The writing checker's contract (ADR-0046): what the window sends to be checked, the issues
//! Folio finds, the rules and their explanations, the student's choices (rules turned off, issues
//! ignored, words added to the project's dictionary) and the writing summary in Project insights.
//!
//! Every issue is found by stated, deterministic rules running on this computer. Nothing here is
//! a grade or a model's opinion; a fix is only ever applied by the student.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::document::DocumentStyle;
use crate::TimestampMs;

/// What kind of problem an issue is. Each has its own underline colour and line style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingCategory {
    Spelling,
    Grammar,
    Punctuation,
    /// Academic style (formality, precision, concision).
    Style,
    /// The same thing written the same way throughout.
    Consistency,
    /// Sentence and paragraph length and variety (information, never an error).
    Readability,
    /// Statements that need a source: statistics, quotations, "studies show".
    Evidence,
}

impl WritingCategory {
    pub const ALL: [WritingCategory; 7] = [
        WritingCategory::Spelling,
        WritingCategory::Grammar,
        WritingCategory::Punctuation,
        WritingCategory::Style,
        WritingCategory::Consistency,
        WritingCategory::Readability,
        WritingCategory::Evidence,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            WritingCategory::Spelling => "spelling",
            WritingCategory::Grammar => "grammar",
            WritingCategory::Punctuation => "punctuation",
            WritingCategory::Style => "style",
            WritingCategory::Consistency => "consistency",
            WritingCategory::Readability => "readability",
            WritingCategory::Evidence => "evidence",
        }
    }
}

/// How sure the rule is that something is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingSeverity {
    /// Almost certainly a mistake (a misspelling, "could of").
    Error,
    /// Worth reconsidering; the student decides.
    Suggestion,
    /// Information about the writing, not a problem (passive share, sentence variety).
    Info,
}

/// How sure Folio is about one finding (ADR-0050). `High`: shown as a problem. `Low`: the words
/// or the sentence's shape could be read more than one way (a name Folio does not know, an
/// acronym, a long sentence that may be two), so it is shown as "worth a look".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingConfidence {
    #[default]
    High,
    Low,
}

/// Which English the paper is written in. `auto` follows the paper's own majority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingDialect {
    #[default]
    Auto,
    Us,
    Uk,
}

/// Where a passage sits in the paper; some checks apply only to body text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingBlockKind {
    #[default]
    Paragraph,
    Heading,
    /// A paragraph inside a block quotation: quoted words are never corrected.
    Blockquote,
    ListItem,
    Caption,
    TableCell,
}

/// One passage as it is in the editor now. In `text`, a citation is U+E000 and a footnote
/// U+E001 (one character each); offsets in issues count UTF-16 code units of this text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WritingSegment {
    pub segment_id: String,
    #[serde(default)]
    pub kind: WritingBlockKind,
    /// Heading level (1–3) for headings.
    #[serde(default)]
    pub level: Option<u8>,
    pub text: String,
}

/// `writing_check`: check the paper's passages as they are in the editor (not yet saved).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WritingCheckRequest {
    pub document_id: String,
    pub segments: Vec<WritingSegment>,
    /// Also run the deeper grammar pass (Harper's rules); slower, so the window asks for it
    /// after the fast pass has answered.
    #[serde(default)]
    pub deep: bool,
}

/// One thing the checker found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingIssue {
    /// Stable for the same rule, passage and words (used to ignore it once).
    pub key: String,
    pub segment_id: String,
    /// Start and end in UTF-16 code units of the passage text.
    pub start: u32,
    pub end: u32,
    pub rule: String,
    pub category: WritingCategory,
    pub severity: WritingSeverity,
    /// How sure the rule is about this finding; low ones are shown as "worth a look".
    #[serde(default)]
    pub confidence: WritingConfidence,
    /// What was found here, in plain words.
    pub message: String,
    /// The words the issue covers.
    pub flagged: String,
    /// Replacements the student may apply (never applied by Folio). Empty: explain only. At most
    /// three, best first; for grammar and punctuation, only fixes Folio checked: applied, the
    /// sentence is no longer flagged for this rule and has no new finding of another rule.
    pub suggestions: Vec<String>,
    /// For each suggestion, the whole sentence as it would read with it (to preview the fix).
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub previews: Vec<String>,
}

/// A rule: what it checks, in plain words, and why it matters in academic writing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingRuleInfo {
    pub id: String,
    pub category: WritingCategory,
    pub severity: WritingSeverity,
    pub title: String,
    pub explanation: String,
    pub why: String,
    /// On unless the student turns it off (some depend on the paper's style).
    pub default_on: bool,
    /// `folio` (Folio's own rules) or `harper` (Harper's grammar rules, Apache-2.0).
    pub engine: String,
}

/// Sentence statistics for one paragraph. The grade level is information only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ParagraphStats {
    pub segment_id: String,
    pub sentences: u32,
    pub words: u32,
    pub average_sentence_words: f32,
    pub longest_sentence_words: u32,
    /// Flesch–Kincaid grade level (a rough reading-difficulty estimate); none under 30 words.
    pub grade_level: Option<f32>,
}

/// The result of one check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingReport {
    pub issues: Vec<WritingIssue>,
    pub paragraphs: Vec<ParagraphStats>,
    /// The rules that found something here, with their explanations.
    pub rules: Vec<WritingRuleInfo>,
    pub style: DocumentStyle,
    /// The English checked against (`auto` resolved to the paper's majority, or `auto` when the
    /// paper does not show one yet).
    pub dialect: WritingDialect,
    /// Whether the deeper grammar pass ran for every passage.
    pub deep: bool,
    /// Passages checked now and passages whose earlier result was reused (unchanged text).
    pub checked: u32,
    pub reused: u32,
    pub elapsed_ms: u32,
    /// Issues hidden because the student ignored them or turned their rule off.
    pub hidden: u32,
    /// What did the checking, e.g. "Folio rules; Harper 3.2.0 dictionary and grammar".
    pub engine: String,
}

/// The paper's checker settings and the project's dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingSettingsView {
    pub document_id: String,
    pub dialect: WritingDialect,
    /// Rules the student turned off for this paper.
    pub rules_off: Vec<String>,
    /// Rules the student turned on for this paper although they are off by default for its style.
    pub rules_on: Vec<String>,
    /// Words the student added to the project's dictionary.
    pub words: Vec<String>,
    /// How many words Folio accepts because they appear in the project's sources.
    #[ts(type = "number")]
    pub source_words: u64,
}

/// `writing.rule.set` (student; target: the document): turn one rule on or off for this paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetWritingRule {
    pub rule: String,
    pub on: bool,
}

/// `writing.dialect.set` (student; target: the document).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetWritingDialect {
    pub dialect: WritingDialect,
}

/// `writing.issue.ignore` (student; target: the document): hide this one issue (this rule on
/// these words in this passage). If the words change, it is checked again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct IgnoreWritingIssue {
    pub segment_id: String,
    pub rule: String,
    pub flagged: String,
    pub category: WritingCategory,
}

/// `writing.word.add` / `writing.word.remove` (student): the project's own dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WritingWord {
    pub word: String,
}

/// `writing.check.record` (student; target: the document): Folio checks the saved paper and
/// keeps what it found, by category, for the writing summary. Nothing is sent but the paper id.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RecordWritingCheck {}

/// How many, per category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingCategoryCount {
    pub category: WritingCategory,
    pub count: u32,
}

/// One recorded check of a saved paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingCheckPoint {
    pub document_id: String,
    pub document_name: String,
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub words: u32,
    /// Issues open at this point.
    pub open: Vec<WritingCategoryCount>,
    /// Issues not there at this paper's previous point.
    pub new_found: Vec<WritingCategoryCount>,
    /// Issues there at the previous point and gone now (rewritten, removed or fixed).
    pub no_longer_flagged: Vec<WritingCategoryCount>,
}

/// The writing summary: a learning record of what the checker found and what changed, never a
/// grade.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingSummary {
    pub points: Vec<WritingCheckPoint>,
    /// Suggestions the student applied with a click (from the passage history), by category.
    pub applied: Vec<WritingCategoryCount>,
    /// The rules behind those applied suggestions, most used first.
    pub applied_rules: Vec<WritingRuleCount>,
    pub ignored: u32,
    pub words_added: u32,
    /// Rules turned off, per paper.
    pub rules_off: Vec<WritingRuleOff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingRuleCount {
    pub rule: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WritingRuleOff {
    pub document_id: String,
    pub rule: String,
}

/// The rule id format: lowercase words with `_`, or `harper:` and Harper's rule name.
pub fn valid_rule_id(id: &str) -> bool {
    let (body, harper) = match id.strip_prefix("harper:") {
        Some(rest) => (rest, true),
        None => (id, false),
    };
    !body.is_empty()
        && body.len() <= 64
        && body.chars().all(|c| {
            if harper {
                c.is_ascii_alphanumeric()
            } else {
                c.is_ascii_lowercase() || c == '_'
            }
        })
}
