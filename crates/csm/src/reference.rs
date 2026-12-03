//! The Reference panel's contract: the built-in dictionary and thesaurus (WordNet 3.1), optional
//! data packs (dictionary packs such as a Wiktionary extract, encyclopedia packs as Kiwix ZIM
//! files), online look-ups the student asks for (opened in their own browser), and reference
//! entries kept as citable sources.
//!
//! Every entry names the work it comes from, its licence and attribution. Nothing is invented:
//! a field the data does not give (an article's revision, an entry's date) is left empty and shown
//! as unknown.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A part of speech as dictionaries group words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WordClass {
    Noun,
    Verb,
    Adjective,
    Adverb,
}

impl WordClass {
    pub fn word(self) -> &'static str {
        match self {
            WordClass::Noun => "noun",
            WordClass::Verb => "verb",
            WordClass::Adjective => "adjective",
            WordClass::Adverb => "adverb",
        }
    }
}

/// What kind of label a dictionary gives a word or sense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LabelKind {
    /// Register or usage: colloquialism, slang, vulgarism, disparagement…
    Usage,
    /// Where it is used: Britain, United States…
    Region,
    /// Subject field: law, medicine, computer science…
    Topic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RegisterLabel {
    pub kind: LabelKind,
    pub text: String,
}

/// One inflected form ("plural": "mice").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Inflection {
    pub label: String,
    pub form: String,
}

/// The American and British spellings of a word, when the word list marks them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SpellingVariants {
    pub us: String,
    pub uk: String,
}

/// One meaning of a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WordSense {
    /// Stable id of the meaning in its work (`wn31:12345`).
    pub id: String,
    /// 1-based, in the dictionary's order (most frequent first).
    pub number: u32,
    pub definition: String,
    pub examples: Vec<String>,
    /// The dictionary's subject group ("animal", "communication").
    pub category: String,
    pub labels: Vec<RegisterLabel>,
    /// Same meaning (other words of the sense).
    pub synonyms: Vec<String>,
    /// Opposite meaning (as the dictionary links them).
    pub antonyms: Vec<String>,
    /// More general words ("dog" → "canine").
    pub broader: Vec<String>,
    /// More specific words (at most a dozen).
    pub narrower: Vec<String>,
    /// Close but not identical (adjectives).
    pub similar: Vec<String>,
    /// Related words of other kinds (derived words, "see also").
    pub related: Vec<String>,
}

/// One word in one part of speech.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WordEntry {
    pub lemma: String,
    pub class: WordClass,
    /// How the looked-up form relates to the lemma ("plural of", "past tense of"), when it differs.
    pub form_of: Option<String>,
    pub inflections: Vec<Inflection>,
    pub senses: Vec<WordSense>,
}

/// What a reference work is, for showing and citing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReferenceKind {
    Dictionary,
    Thesaurus,
    Encyclopedia,
    /// Crowd-sourced slang (contested, informal).
    Slang,
}

/// The work an entry comes from: name, licence and attribution, shown on every entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceWork {
    pub id: String,
    pub kind: ReferenceKind,
    pub name: String,
    pub edition: Option<String>,
    pub publisher: Option<String>,
    /// The data's own date (release, dump or snapshot), as written.
    pub issued: Option<String>,
    pub licence: String,
    pub licence_url: Option<String>,
    pub attribution: String,
    pub url: Option<String>,
}

/// `reference.define`: a word in the built-in dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DictionaryLookup {
    pub query: String,
    pub entries: Vec<WordEntry>,
    pub spelling: Option<SpellingVariants>,
    /// Near spellings when nothing was found.
    pub did_you_mean: Vec<String>,
    pub work: ReferenceWork,
}

/// `reference.thesaurus`: synonyms for one word of a passage (UTF-16 offsets, as the editor counts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ThesaurusRequest {
    pub passage: String,
    pub start: u32,
    pub end: u32,
    /// The passage is a block quotation.
    #[serde(default)]
    pub block_quote: bool,
}

/// One replacement the student can apply with a click.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ThesaurusOption {
    /// The synonym's dictionary form.
    pub word: String,
    /// What would be written: in the same form and capitalisation as the selected word.
    pub replacement: String,
    /// Why to check before using it (register, region, rare, form not matched…).
    pub cautions: Vec<String>,
}

/// Synonyms for one meaning of the word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ThesaurusGroup {
    pub sense_id: String,
    pub class: WordClass,
    pub definition: String,
    pub example: Option<String>,
    /// The meaning is the part of speech the word has in this sentence.
    pub fits: bool,
    /// Why a synonym of this meaning may change what the sentence says.
    pub cautions: Vec<String>,
    pub options: Vec<ThesaurusOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ThesaurusResult {
    pub word: String,
    pub lemma: Option<String>,
    /// Part of speech in this sentence, as Folio's tagger reads it.
    pub class_here: Option<WordClass>,
    /// Its form here ("plural", "past tense"), when not the dictionary form.
    pub form_here: Option<String>,
    pub quoted: bool,
    /// Why nothing can be applied here (inside a quotation, not one word…).
    pub refusal: Option<String>,
    pub groups: Vec<ThesaurusGroup>,
    pub work: ReferenceWork,
}

/// What a data pack holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PackKind {
    /// A Folio dictionary pack (`.folio-dict`), such as a Wiktionary extract.
    Dictionary,
    /// A Kiwix ZIM file (Wikipedia and other encyclopedias).
    Encyclopedia,
}

/// An installed data pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackView {
    pub id: String,
    pub kind: PackKind,
    pub name: String,
    pub version: String,
    pub language: Option<String>,
    pub licence: String,
    pub licence_url: Option<String>,
    pub attribution: String,
    pub publisher: Option<String>,
    pub source_url: Option<String>,
    /// The data's own date (dump or snapshot).
    pub data_date: Option<String>,
    #[ts(type = "number")]
    pub entries: u64,
    /// SHA-256 of the pack's manifest (dictionary packs) or the ZIM file's own MD5 checksum.
    pub fingerprint: String,
    pub file_name: String,
    #[ts(type = "number")]
    pub size_bytes: u64,
    #[ts(type = "number")]
    pub installed_at: i64,
    /// Used by the spelling check of the open paper.
    pub spelling: bool,
    /// Set when the pack can no longer be read as it was installed (moved, changed).
    pub problem: Option<String>,
}

/// A place the student can get a pack from (opened in their browser, never fetched by Folio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackSource {
    pub id: String,
    pub kind: PackKind,
    pub name: String,
    pub description: String,
    pub licence: String,
    pub page_url: String,
    /// What to do after downloading, in words.
    pub steps: Vec<String>,
}

/// An online service the student may open a word in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OnlineService {
    pub id: String,
    pub name: String,
    pub kind: ReferenceKind,
    /// The caution shown with every result ("crowd-sourced, informal, contested").
    pub caution: String,
    /// How Folio reaches it and why (opened in your browser; captured with Folio Capture).
    pub how: String,
}

/// `reference.packs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PacksOverview {
    pub installed: Vec<PackView>,
    pub sources: Vec<PackSource>,
    pub online: Vec<OnlineService>,
    pub strict_isolation: bool,
    pub built_in: ReferenceWork,
}

/// One sense in a dictionary pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackSense {
    pub glosses: Vec<String>,
    /// The source's labels: slang, informal, dated, UK, US, Internet…
    pub labels: Vec<String>,
    pub examples: Vec<String>,
}

/// One entry of a dictionary pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackEntry {
    pub word: String,
    /// Part of speech as the source names it.
    pub pos: Option<String>,
    pub etymology: Option<String>,
    pub senses: Vec<PackSense>,
    pub forms: Vec<String>,
    pub pronunciations: Vec<String>,
}

/// `reference.pack.lookup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackLookup {
    pub pack: PackView,
    pub query: String,
    pub entries: Vec<PackEntry>,
    /// The entry's page on the original site (for citing), when the pack says how to build it.
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleHit {
    pub title: String,
    pub path: String,
}

/// `reference.article.search`: titles in an encyclopedia pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleSearch {
    pub pack: PackView,
    pub query: String,
    pub hits: Vec<ArticleHit>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleSection {
    pub heading: Option<String>,
    pub level: u8,
    pub paragraphs: Vec<String>,
    /// Links to other articles in the same file (only ones the file has), by place in the
    /// paragraphs. Links out of the file are not kept.
    #[serde(default)]
    pub links: Vec<ArticleLink>,
    /// Pictures in this section, stored in the same file (ADR-0063): shown by asking the
    /// extractor child for them; nothing is ever fetched from the network.
    #[serde(default)]
    pub images: Vec<ArticleImage>,
}

/// A picture in an article: its path in the encyclopedia file, its alternative text, and the
/// paragraph it comes before (counted in the section).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleImage {
    pub path: String,
    pub alt: String,
    pub before_paragraph: u32,
}

/// A picture from an encyclopedia file, decoded and re-drawn as PNG by the extractor child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticlePicture {
    pub path: String,
    /// `data:image/png;base64,…`
    pub data_url: String,
    pub width: u32,
    pub height: u32,
}

/// A link inside an article to another article of the same encyclopedia file: characters
/// `start..end` of paragraph `paragraph` (counted in characters), and the article it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleLink {
    pub paragraph: u32,
    pub start: u32,
    pub end: u32,
    pub path: String,
}

/// `reference.article.fulltext`: articles whose words match, from Folio's own index of the
/// file (built in the limited child when the file was installed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleTextSearch {
    pub pack: PackView,
    pub query: String,
    pub hits: Vec<ArticleTextHit>,
    pub more: bool,
    /// What the index covers, in words ("All 1,204 articles", or how much of a very large file).
    pub coverage: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleTextHit {
    pub title: String,
    pub path: String,
    /// Words around the match; the matched words are between U+0002 and U+0003.
    pub snippet: String,
}

/// `reference.article`: an encyclopedia article read from a ZIM file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ArticleView {
    pub pack: PackView,
    pub title: String,
    pub path: String,
    pub redirected_from: Option<String>,
    pub sections: Vec<ArticleSection>,
    /// The snapshot's date (the ZIM file's own date).
    pub snapshot_date: Option<String>,
    /// The article's revision, when the file records one (Kiwix files usually do not).
    pub revision: Option<String>,
    /// The article's address on the original site, when the file names the site.
    pub url: Option<String>,
    /// Text was cut at Folio's display limit.
    pub truncated: bool,
}

/// What to keep as a source: an entry Folio showed (`reference.cite`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export)]
pub enum CiteEntry {
    /// A word in the built-in dictionary.
    Dictionary { word: String },
    /// An entry of an installed dictionary pack.
    PackEntry { pack_id: String, word: String },
    /// An article of an installed encyclopedia pack.
    Article { pack_id: String, path: String },
}

/// `reference.online.open`: open a word in an online service, in the student's own browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct OpenOnline {
    pub service: String,
    pub term: String,
}

/// `reference.pack.spelling`: use (or stop using) a dictionary pack's words in this paper's
/// spelling check (target: the document).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetPackSpelling {
    pub pack_id: String,
    pub on: bool,
}

/// `reference.pack.remove` (target: the pack id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RemovePack {}
