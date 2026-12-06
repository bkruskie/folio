//! # CSM — Canonical Semantic Model (contract crate)
//!
//! The single definition of what Folio's shared records *are*: how they are identified,
//! who acted, which revision is meant, and the shapes of commands, events and errors that
//! cross the boundary between the trusted core and the untrusted UI.
//!
//! This crate deliberately contains **no storage, no services and no orchestration**
//! (ADR-0018, Stage 1 CSM proposal). TypeScript equivalents are generated from these types,
//! so the UI cannot drift from the core.

pub mod annotations;
pub mod asset;
pub mod assistant;
pub mod citations;
pub mod document;
pub mod envelope;
pub mod error;
pub mod fileintel;
pub mod groupwork;
pub mod id;
pub mod knowledge;
pub mod lang;
pub mod layout;
pub mod maps;
pub mod model;
pub mod originality;
pub mod package;
pub mod people;
pub mod project;
pub mod provenance;
pub mod reference;
pub mod research;
pub mod schema;
pub mod search;
pub mod settings;
pub mod sources;
pub mod task;
pub mod vision;
pub mod writing;

pub use annotations::{
    AddHighlight, AddSourceNote, EditSourceNote, HighlightColour, HighlightToEvidence, HighlightView,
    NoteEarlier, RecolourHighlight, RemoveAnnotation, SourceAnnotations, SourceNoteView,
};
pub use asset::{AssetSummary, AssetText, ExtractionState, Retention, TextLocator, TextSegment};
pub use assistant::{
    AiMessageView, AiSessionView, AskAssist, AssistDelta, AssistMode, BackendKind, CheckedAnswer,
    CheckedStatement, ExchangeOutcome, InstructionsFrom, LearningQuestion, ModelRoles, ModelRolesView,
    ModelTestReport, ModelUsed, PaperContext, PaperParagraph, Passage, PassageWhy, QuestionKind, RankSource,
    RetrievalMethod, RetrievalNote, ReviewFinding, ReviewKind, ReviewSeverity, RoleModel, StartAssist,
    StatementLabel, StopAssist, SuggestionState, SuggestionStep, SuggestionView, Usage,
};
pub use citations::{
    CheckFinding, CheckStep, CitationCheck, CitationStyle, CitationUnit, DecideRelevance, FindingSeverity,
    ReferenceEntry, Relevance, StepStatus, TextRun,
};
pub use document::{
    ChangeOrigin, CombinedSide, CreateDocument, DocumentSettings, DocumentStatus, DocumentStyle,
    DocumentSummary, DocumentVersionSummary, DocumentVersionView, DocumentView, DraftJournalWrite,
    DraftOffer, InternalPasteSource, PageLayout, PageStartView, RenameDocument, RestoreDocument,
    SaveDocument, SegmentChange, SegmentHistory, SegmentOriginReport, SegmentVersion, SetDocumentSettings,
};
pub use envelope::{
    Actor, CommandEnvelope, EventDelivery, EventEnvelope, Revision, Target, CONTRACT_VERSION,
};
pub use error::{ErrorCode, ErrorEnvelope, FieldError};
pub use fileintel::{CapabilityLevel, EvidenceGrade, FileFact, FileIdentity, LevelClaim};
pub use groupwork::{
    GroupProblem, KeyBreakView, KeyEvent, KeyEventKind, MarkerKind, MemberKeyHistory, NextStep,
    PassageEvidence, PassageSource, PassageStory, PassageSuggestion, ProblemFix, ProblemKind, ReplayMarker,
    ReplayTimeline, ReplayVersion,
};
pub use id::{kinds, Id, IdError, RecordKind};
pub use knowledge::{
    AddLearningLink, ConceptOrigin, ConceptRelation, ConnectionEnd, ConnectionKind, ConnectionSuggestionView,
    DecideLearningLink, InquiryKind, KnowledgeConnection, KnowledgeConnections, LearningLinkRole,
    LearningLinkView, LearningReview, LearningTargetKind, RelabelLearningLink, ReviewItem, ReviewItemKind,
    ReviewSection, ReviewTopic,
};
pub use lang::ReportLang;
pub use maps::{
    EdgeAuthor, MapEdge, MapFlag, MapGraph, MapLane, MapLinkKind, MapNode, MapNodeKind, MapRelation,
    MapTimeline, MapTimelineItem, OriginCount, TimelinePerson, WritingOrigin,
};
pub use model::{
    Admission, BenchmarkResult, HardwareProfile, LoadModel, MemoryEstimate, ModelAppearance, ModelFileState,
    ModelListing, ModelPlacement, ModelSummary, RegisterModel, RuntimeBuild, RuntimeState, RuntimeStatus,
    SetModelAppearance,
};
pub use originality::{
    Arrival, CategoryCount, CorpusSummary, MarkedPiece, MatchJudgement, MatchKind, MatchPlace, MeaningMatch,
    MeaningReport, OriginalityFlag, OriginalityMatch, OriginalityReport, Similarity, SourceTally, WordMark,
};
pub use package::{BackupEntry, BackupSettings, NetworkStatus, PackageInfo, SetBackupSettings, SetNetwork};
pub use people::{
    AreaCount, Continuity, ContributionArea, Contributor, DepartureView, HandoffInspection, HandoffPassed,
    HandoffReceipt, HandoffView, HoldingState, KeyChangeKind, KeyChangeView, LocalPerson, MemberRole,
    MemberView, MergeCarried, MergeCarriedKind, MergeChoice, MergeDecision, MergeDocument, MergeItemConflict,
    MergeItemCount, MergeKept, MergeOutcome, MergePassage, MergePlan, PassageChange, PassageStep,
    PersonContribution, RenamePerson,
};
pub use project::{
    ActivityEntry, CreateProject, DeleteProject, DeletedProjectBackup, ProjectActivity, ProjectStatus,
    ProjectSummary, RenameProject, RestoreProject,
};
pub use provenance::{
    ActivityKind, ConceptInput, ConceptView, Heartbeat, KindTime, LearningEntryView, LearningKind,
    LearningView, MarkMilestone, MilestoneKind, MilestoneView, PauseRecording, PauseView,
    PositionSuggestionView, QuestionStatus, QuestionView, RecordLearning, RenderedReport, ResearchActivity,
    SetIdleThreshold, SetQuestionStatus, SourceUse, Strand, Timeline, TimelineEntry, Trace, TraceEdge,
    TraceNode, WorkSessionView, WorkSummary,
};
pub use reference::{
    ArticleHit, ArticleImage, ArticleLink, ArticlePicture, ArticleSearch, ArticleSection, ArticleTextHit,
    ArticleTextSearch, ArticleView, CiteEntry, DictionaryLookup, Inflection, LabelKind, OnlineService,
    OpenOnline, PackEntry, PackKind, PackLookup, PackSense, PackSource, PackView, PacksOverview,
    ReferenceKind, ReferenceWork, RegisterLabel, RemovePack, SetPackSpelling, SpellingVariants,
    ThesaurusGroup, ThesaurusOption, ThesaurusRequest, ThesaurusResult, WordClass, WordEntry, WordSense,
};
pub use research::{
    AddObservation, Author, Basis, CaptureEvidence, ClaimKind, ClaimLinkView, ClaimRelation, ClaimStanding,
    ClaimView, ConfirmOcr, CreateClaim, CreateSource, DecideEvidence, DecideLink, DetectConfidence,
    DetectConflict, DetectedFields, DetectedReference, DetectedValue, EvidenceAuthor, EvidenceKind,
    EvidenceState, EvidenceView, FieldChange, FieldOrigin, FieldState, FileDetection, FromReference,
    LinkClaim, LinkTarget, MarkSource, OcrCheck, ProposeEvidence, QuoteCheck, ReferencePreview, SetKind,
    SourceChange, SourceFields, SourceKind, SourceMark, SourceView, SuggestKind, UpdateSource, VerifyFields,
    WithdrawLink, WithdrawnLinkView,
};
pub use search::{
    FindGroup, FindHit, FindKind, FindPlace, FindQuery, FindResults, LibraryProjectHits, LibrarySearch,
    SearchHit, SearchResults, ShareInSearch, MATCH_END, MATCH_START,
};
pub use settings::{AppearanceSettings, MotionPreference, SetAppearance, ThemePreference};
pub use sources::{
    ChangeStyle, CitationChange, FedItem, HighlightMeaning, KindCount, LayoutChange, LikelyDuplicate,
    LinkTypedCitation, ManagedSource, MeaningCount, MeaningName, MergeCounts, MergeSources, MergedSource,
    ReadingSummary, ReferenceChange, ResearchMoment, ResearchTimeline, SetHighlightMeanings,
    SourceExportFormat, SourceManagerView, SourceUsePlace, StyleNeed, StylePreview, TypedCitation,
};
pub use task::{ResourceClass, TaskState, TaskSummary};
pub use vision::{
    AssetVisual, CaptureFigure, ConfirmNumber, DescribeFigure, FigureArea, FigureView, ImageFacts,
    ModelReading, ReadFigure, TextOrigin, VisibleText,
};
pub use writing::{
    IgnoreWritingIssue, ParagraphStats, RecordWritingCheck, SetWritingDialect, SetWritingRule,
    WritingBlockKind, WritingCategory, WritingCategoryCount, WritingCheckPoint, WritingCheckRequest,
    WritingConfidence, WritingDialect, WritingIssue, WritingReport, WritingRuleCount, WritingRuleInfo,
    WritingRuleOff, WritingSegment, WritingSettingsView, WritingSeverity, WritingSummary, WritingWord,
};

/// Milliseconds since the Unix epoch. Used for every timestamp crossing the boundary.
pub type TimestampMs = i64;

/// Current time in milliseconds since the Unix epoch.
pub fn now_ms() -> TimestampMs {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
