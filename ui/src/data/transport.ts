// How the UI reaches the trusted core. Implemented by the desktop shell's IPC bridge (tauri.ts);
// in a plain browser there is no transport and every feature says so instead of pretending.
import type { FeedbackQueries, FeedbackQueryArgs } from "./feedback.ts";
import type { AppearanceSettings } from "../contracts/AppearanceSettings";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { DeletedProjectBackup } from "../contracts/DeletedProjectBackup";
import type { ErrorEnvelope } from "../contracts/ErrorEnvelope";
import type { EventDelivery } from "../contracts/EventDelivery";
import type { ProjectActivity } from "../contracts/ProjectActivity";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { SearchResults } from "../contracts/SearchResults";
import type { TaskSummary } from "../contracts/TaskSummary";
import type { HardwareProfile } from "../contracts/HardwareProfile";
import type { Admission } from "../contracts/Admission";
import type { ModelListing } from "../contracts/ModelListing";
import type { RuntimeStatus } from "../contracts/RuntimeStatus";
import type { SourceView } from "../contracts/SourceView";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { EvidenceState } from "../contracts/EvidenceState";
import type { ClaimView } from "../contracts/ClaimView";
import type { WorkSummary } from "../contracts/WorkSummary";
import type { MilestoneView } from "../contracts/MilestoneView";
import type { SourceUse } from "../contracts/SourceUse";
import type { Timeline } from "../contracts/Timeline";
import type { Trace } from "../contracts/Trace";
import type { LearningView } from "../contracts/LearningView";
import type { RenderedReport } from "../contracts/RenderedReport";
import type { BackupEntry } from "../contracts/BackupEntry";
import type { BackupSettings } from "../contracts/BackupSettings";
import type { NetworkStatus } from "../contracts/NetworkStatus";
import type { PackageInfo } from "../contracts/PackageInfo";
import type { CitationCheck } from "../contracts/CitationCheck";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { ReferenceEntry } from "../contracts/ReferenceEntry";

/** Every read-only query the core answers, and what it returns. */
export interface Queries extends ComputeQueries, SourceMgrQueries, FeedbackQueries {
  "settings.appearance": AppearanceSettings;
  "projects.list": ProjectSummary[];
  "projects.deleted": DeletedProjectBackup[];
  "project.current": string | null;
  "project.activity": ProjectActivity;
  "assets.list": AssetSummary[];
  "asset.text": AssetText;
  /** A source's extracted content as structured JSON (format `folio.source/1`). */
  "asset.json": { format: string; text: string; passages: { seq: number; page: number | null; line_start: number; line_end: number; char_start: number; char_end: number; text: string }[] };
  "tasks.list": TaskSummary[];
  "tasks.active": TaskSummary[];
  "search.query": SearchResults;
  "hardware.profile": HardwareProfile;
  "models.list": ModelListing[];
  "model.admission": Admission;
  "runtime.status": RuntimeStatus;
  "models.folder": string;
  "model.label_image": string | null;
  /** What a stored source is, from its own bytes, with graded facts. Read-only. */
  "file.identify": import("../contracts/FileIdentity").FileIdentity;
  /** The project's source registry. */
  "sources.list": SourceView[];
  /** Evidence, oldest first; `state` narrows it. */
  "evidence.list": EvidenceView[];
  /** Claims with their links and standing, computed now by stated rules. */
  "claims.list": ClaimView[];
  /** The project's record recomputed: how many events, its fingerprint, and where it breaks. */
  "record.verify": { events: number; fingerprint: string; broken_at: number | null };
  /** The chain plus whether the project's own tables agree with it (security audit 2026-12). */
  "record.check": RecordCheck;
  /** Does today's record contain an earlier fingerprint (kept outside this computer)? */
  "record.anchor": RecordAnchor;
  /** Checkpoints the student made, each still found in the record or not (audit O3). */
  "record.checkpoints": import("./integrity.ts").Checkpoint[];
  // Insight and the class review (ADR-0071).
  "insight.statistics": import("./insight.ts").Statistics;
  "insight.overview": import("./insight.ts").Overview;
  "insight.entries": { entries: import("./insight.ts").RecordEntry[]; more: number };
  "class.list": import("./insight.ts").ClassList;
  "class.anchor": import("./insight.ts").ClassAnchor;
  // The process record and the reports written from it (provenance).
  "provenance.work": WorkSummary;
  "provenance.milestones": MilestoneView[];
  "provenance.sources": SourceUse[];
  "provenance.timeline": Timeline;
  "provenance.trace": Trace;
  "learning.view": LearningView;
  "provenance.ai_statement": RenderedReport;
  "provenance.report": RenderedReport;
  /** Folio Capture: the switch, how many browsers are paired, whether the receiver listens. */
  "capture.status": import("./capture.ts").CaptureStatus;
  /** Web pages captured into the open project (sealed records). */
  "captures.list": { id: string; asset_id: string; source_id: string | null; url: string; title: string | null; mode: string; captured_at: number; fingerprint: string; pages: number }[];
  /** Automatic backup schedule and retention (ADR-0030). */
  "backups.settings": BackupSettings;
  /** A project's backups, newest first. */
  "backups.list": BackupEntry[];
  /** Unpack a backup somewhere temporary and check every file's hash and the record chain. */
  "backups.verify": { ok: boolean; package: PackageInfo | null; reason: string | null };
  /** For the offline indicator. */
  "network.status": NetworkStatus;
  /** The project's papers, active first. */
  "documents.list": import("../contracts/DocumentSummary").DocumentSummary[];
  "document.get": import("../contracts/DocumentView").DocumentView;
  /** Every version of a paper, newest first; nothing is ever removed. */
  "document.versions": import("../contracts/DocumentVersionSummary").DocumentVersionSummary[];
  "document.version": import("../contracts/DocumentVersionView").DocumentVersionView;
  /** One passage's versions: when, its words, and where they came from (as declared). */
  "segment.history": import("../contracts/SegmentHistory").SegmentHistory;
  /** Comments on a paper, each anchored against the paper as it is now. */
  "comments.list": import("./review.ts").CommentView[];
  /** Two versions of a paper compared passage by passage (read-only track changes). */
  "document.compare": import("./review.ts").Comparison;
  /** A figure or picture made ready for the paper: image and caption(s) in the style. */
  "figure.placement": import("./review.ts").Placement;
  /** A saved figure's region drawn by Folio, as a data URL. */
  "figure.image": { data_url: string };
  /** A figure's label (numbered by its place) and its credit in the paper's style, now. */
  "figure.caption": import("./review.ts").FigureCaption;
  /** Older figures (picture + written caption) in a paper, and the title converting keeps. */
  "document.old_figures": import("./review.ts").OldFigures;
  /** The project's assignment details (instructions, question, discipline, style, format). */
  "assignment.get": import("../contracts/AssignmentView").AssignmentView;
  /** The six-step citation check in a style, with findings and fixes. */
  "citations.check": CitationCheck;
  /** The reference list in a style (all sources, or only those cited). */
  "references.list": ReferenceEntry[];
  /** The citation verification report as Markdown or HTML. */
  "citations.report": { text: string };
  /** Assistant sessions with every message (contents gone where the student deleted them). */
  "ai.sessions": import("../contracts/AiSessionView").AiSessionView[];
  "ai.suggestions": import("../contracts/SuggestionView").SuggestionView[];
  "models.roles": import("../contracts/ModelRolesView").ModelRolesView;
  /** A connection test of a runtime on this computer (127.0.0.1 only). */
  "runtime.connections": { reachable: boolean; port: number; models: string[]; reason?: string };
  /** A role's model tested with a tiny request; figures only as the runtime reports them. */
  "models.test": import("../contracts/ModelTestReport").ModelTestReport;
  /** A registered model's readiness: what Folio checked and what will and will not work. */
  "models.doctor": DoctorReport;
  // Glass Screen: pictures, PDF pages and figures.
  "asset.visual": import("../contracts/AssetVisual").AssetVisual | null;
  "asset.image": { data_url: string };
  "asset.page_image": { data_url: string };
  "evidence.ocr_crop": import("./vision.ts").OcrCrop;
  "ocr.region_words": import("./vision.ts").RegionWords;
  "figures.list": import("../contracts/FigureView").FigureView[];
  "figure.readings": import("../contracts/ModelReading").ModelReading[];
  "vision.status": import("./vision.ts").VisionStatus;
  // Research maps (read-only views of stored records).
  "maps.evidence": import("../contracts/MapGraph").MapGraph;
  "maps.argument": import("../contracts/MapGraph").MapGraph;
  "maps.sources": import("../contracts/MapGraph").MapGraph;
  "maps.timeline": import("../contracts/MapTimeline").MapTimeline;
  "maps.knowledge": import("../contracts/MapGraph").MapGraph;
  "learning.connections": import("../contracts/KnowledgeConnections").KnowledgeConnections;
  "learning.review": import("../contracts/LearningReview").LearningReview;
  // Source viewer: highlights and notes in one source.
  "annotations.list": import("../contracts/SourceAnnotations").SourceAnnotations;
  // Source details: what a file says about its source, and a reference previewed as typed.
  "source.detect": import("../contracts/FileDetection").FileDetection;
  "source.history": import("../contracts/SourceChange").SourceChange[];
  "reference.preview": import("../contracts/ReferencePreview").ReferencePreview;
  // Originality check: the stored report of a paper, and its section for the instructor.
  "originality.report": import("../contracts/OriginalityReport").OriginalityReport | null;
  "originality.export": import("../contracts/RenderedReport").RenderedReport;
  // The writing checker: a paper's settings, Folio's rules and the writing summary.
  "writing.settings": import("../contracts/WritingSettingsView").WritingSettingsView;
  "writing.rules": import("../contracts/WritingRuleInfo").WritingRuleInfo[];
  "writing.summary": import("../contracts/WritingSummary").WritingSummary;
  // The Reference panel: dictionary, thesaurus, packs, encyclopedia articles (ADR-0051).
  "reference.define": import("../contracts/DictionaryLookup").DictionaryLookup;
  "reference.thesaurus": import("../contracts/ThesaurusResult").ThesaurusResult;
  "reference.packs": import("../contracts/PacksOverview").PacksOverview;
  "reference.wordnet_licence": { text: string };
  "reference.pack.lookup": import("../contracts/PackLookup").PackLookup;
  "reference.article.search": import("../contracts/ArticleSearch").ArticleSearch;
  "reference.article": import("../contracts/ArticleView").ArticleView;
  "reference.article.fulltext": import("../contracts/ArticleTextSearch").ArticleTextSearch;
  /** A picture stored in an encyclopedia file, decoded in the extractor child (ADR-0064). */
  "reference.article.picture": import("../contracts/ArticlePicture").ArticlePicture;
  /** How far whole-article indexing of an encyclopedia has come (ADR-0064). */
  "reference.pack.fulltext_status": { state: "none" | "running" | "partial" | "capped" | "complete"; done: number; total: number; chars: number; cut: number; layout: boolean; coverage: string };
  /** One search across everything in the open project (ADR-0064). */
  "search.everything": import("../contracts/FindResults").FindResults;
  /** The project's members, for the search's person filter. */
  "search.people": { id: string; name: string }[];
  /** Search across the projects included in library search (read-only). */
  "library.search": import("../contracts/LibrarySearch").LibrarySearch;
  /** Projects included in library search. */
  "library.search.shared": string[];
  // ADR-0053: the draft journal, importable types, review mode.
  /** Words typed before Folio closed that the saved paper lacks, offered back; null when none. */
  "draft.pending": import("../contracts/DraftOffer").DraftOffer | null;
  /** Every file type Folio imports (one list in the core). */
  "import.types": { label: string; extensions: string[]; media_type: string }[];
  /** Whether the open project is open for review (read-only). */
  "session.review": { review: boolean; project_id: string | null };
  // ADR-0059: people and hand-offs between group members.
  "people.me": import("../contracts/LocalPerson").LocalPerson;
  "people.members": import("../contracts/MemberView").MemberView[];
  "people.contributions": import("../contracts/PersonContribution").PersonContribution[];
  "handoff.list": import("../contracts/HandoffView").HandoffView[];
  /** Whether this computer holds the open project or passed it on (its copy is then read-only). */
  "handoff.state": { project_id: string; state: "holding" | "passed"; other_name: string | null; at: number | null };
  "handoff.pending": import("../contracts/HandoffInspection").HandoffInspection | null;
  /** The learning review of one person in a group project (`person`: a person id or "owner"). */
  "learning.review.person": import("../contracts/LearningReview").LearningReview;
  // ADR-0069: the Group dialog (key history, problems and fixes, instructors) and replay.
  "people.key_card": { card: string };
  "group.key_history": import("../contracts/MemberKeyHistory").MemberKeyHistory[];
  "group.key_breaks": import("../contracts/KeyBreakView").KeyBreakView[];
  "group.problems": import("../contracts/GroupProblem").GroupProblem[];
  "group.lost_key_options": { students: string[]; instructors: string[] };
  "replay.timeline": import("../contracts/ReplayTimeline").ReplayTimeline;
  "passage.story": import("../contracts/PassageStory").PassageStory;
}

/** `models.doctor`: each check (ok / warn / fail / unknown) and what will and will not work. */
export interface DoctorReport {
  checks: { id: string; status: "ok" | "warn" | "fail" | "unknown"; title: string; detail: string }[];
  works: string[];
  wont: string[];
  summary: string;
}

/** Equations, code runs and Lean checks (ADR-0049). */
export interface ComputeQueries {
  "compute.interpreters": import("./compute.ts").InterpreterList;
  "compute.settings": import("./compute.ts").ComputeSettings;
  "code.runs": import("./compute.ts").RunView[];
  "code.run": import("./compute.ts").RunView | null;
  "code.output": { media_type: string; data_url: string; text: string | null };
  "math.check": { ok: boolean; problem: string | null; units?: { a: string; a_dim: string; b: string; b_dim: string }[] };
}

/** The Source Manager, the style-change preview and reading records (ADR-0067). */
export interface SourceMgrQueries {
  "sources.manager": import("../contracts/SourceManagerView").SourceManagerView;
  "sources.export": { text: string; extension: string; lost: { source_id: string; lost: string[] }[] };
  "highlight.meanings": import("../contracts/HighlightMeaning").HighlightMeaning[];
  "source.reading": import("../contracts/ReadingSummary").ReadingSummary;
  "research.timeline": import("../contracts/ResearchTimeline").ResearchTimeline;
  "citations.style_preview": import("../contracts/StylePreview").StylePreview;
  "document.style_changes": import("./sourcemgr.ts").StyleChangeRecord[];
}

/** Queries that take arguments. */
export interface QueryArgs extends FeedbackQueryArgs {
  "insight.entries": { person: string; kind: import("./insight.ts").ActivityKind; day: number | null };
  "class.anchor": { index: number; fingerprint: string };
  "compute.interpreters": { refresh?: boolean };
  "record.anchor": { fingerprint: string };
  "code.runs": { document_id: string; segment_id?: string };
  "code.run": { run_id: string };
  "code.output": { run_id: string; idx: number };
  "math.check": { latex: string };
  "asset.text": { asset_id: string };
  "asset.json": { asset_id: string };
  "search.query": { text: string };
  "file.identify": { asset_id: string };
  "model.admission": { model_id: string; context: number };
  "model.label_image": { model_id: string };
  "evidence.list": { state?: EvidenceState };
  "provenance.timeline": { after?: number; limit?: number };
  "provenance.trace": { id: string };
  "backups.list": { project_id: string };
  "backups.verify": { project_id: string; file: string };
  "document.get": { document_id: string };
  "document.versions": { document_id: string };
  "document.version": { document_id: string; revision: number };
  "segment.history": { document_id: string; segment_id: string };
  "comments.list": { document_id: string };
  "document.compare": { document_id: string; from: number; to: number };
  "figure.placement": import("./review.ts").PlacementRequest;
  "figure.image": { evidence_id: string };
  "figure.caption": { style: string; number: number; attrs: Record<string, unknown>; chapter?: number; separator?: import("../contracts/ChapterSeparator").ChapterSeparator };
  "document.old_figures": { document_id: string };
  "citations.check": { style?: CitationStyle };
  "references.list": { style?: CitationStyle; cited_only?: boolean };
  "citations.report": { style?: CitationStyle; format?: "markdown" | "html"; title?: string; lang?: string };
  "provenance.ai_statement": { lang?: string };
  "provenance.report": { lang?: string };
  "runtime.connections": { backend: "ollama" | "lm_studio"; address?: string };
  "models.test": { role: "writing" | "reasoning" | "vision" | "embeddings" };
  "models.doctor": { model_id: string };
  "asset.visual": { asset_id: string };
  "asset.image": { asset_id: string };
  "asset.page_image": { asset_id: string; page: number; max_px?: number };
  "evidence.ocr_crop": { evidence_id: string };
  "ocr.region_words": { asset_id: string; page?: number; region: [number, number, number, number] };
  "figures.list": { asset_id?: string };
  "figure.readings": { evidence_id: string };
  "maps.timeline": { writing_limit?: number };
  "annotations.list": { asset_id: string };
  "source.detect": { asset_id: string };
  "reference.define": { query: string };
  "reference.thesaurus": { request: import("../contracts/ThesaurusRequest").ThesaurusRequest };
  "reference.packs": { document_id?: string };
  "reference.pack.lookup": { pack_id: string; word: string };
  "reference.article.search": { pack_id: string; query: string };
  "reference.article": { pack_id: string; path: string };
  "reference.article.fulltext": { pack_id: string; query: string };
  "reference.article.picture": { pack_id: string; path: string; max_px?: number };
  "reference.pack.fulltext_status": { pack_id: string };
  "search.everything": { query: import("../contracts/FindQuery").FindQuery };
  "library.search": { text: string };
  "source.history": { source_id: string };
  "originality.report": { document_id: string };
  "originality.export": { document_id: string };
  "writing.settings": { document_id: string };
  "writing.rules": { document_id: string };
  "draft.pending": { document_id: string };
  "learning.review.person": { person: string | null };
  "group.problems": { all?: boolean };
  "group.lost_key_options": { member: string };
  "replay.timeline": { document_id: string };
  "passage.story": { document_id: string; segment_id: string };
  "sources.manager": { style?: CitationStyle };
  "sources.export": { format: import("../contracts/SourceExportFormat").SourceExportFormat; style?: CitationStyle; ids?: string[] };
  "source.reading": { source_id: string };
  "research.timeline": { source_id?: string };
  "citations.style_preview": { document_id: string; style: import("../contracts/DocumentStyle").DocumentStyle };
  "document.style_changes": { document_id: string };
  "reference.preview": { style: CitationStyle; kind: import("../contracts/SourceKind").SourceKind; fields: import("../contracts/SourceFields").SourceFields };
}
type ArgsFor<Q extends keyof Queries> = Q extends keyof QueryArgs ? [args: QueryArgs[Q]] : [];

/** `instructor`: one PDF with the paper, the citation check, the AI use statement and the process summary, the record fingerprint on every page. */
export type ExportFormat = "docx" | "pdf" | "html" | "md" | "txt" | "instructor";

export interface ModelCopy { name: string; done?: number; total?: number; finished?: boolean }

export interface CoreTransport {
  execute(cmd: CommandEnvelope): Promise<unknown>; // rejects with an ErrorEnvelope
  query<Q extends keyof Queries>(name: Q, ...args: ArgsFor<Q>): Promise<Queries[Q]>;
  /** Open the native file picker; chosen files go straight to the core (desktop only). */
  importDialog?(): Promise<void>;
  /** Drag-over feedback from the desktop window (no paths). */
  onDropHover?(cb: (hover: { active: boolean; count?: number }) => void): Subscription;
  /** Imports the core refused before queueing (e.g. no project open). */
  onImportRefused?(cb: (e: ErrorEnvelope) => void): Subscription;
  /** Open the native picker for a GGUF model; the path goes straight to the core (desktop only). */
  addModelDialog?(): Promise<void>;
  /** Model files the core refused to register (not a model, damaged…). */
  onModelRefused?(cb: (e: ErrorEnvelope) => void): Subscription;
  /** A model being copied into the models folder: progress, then `finished`. */
  onModelCopy?(cb: (c: ModelCopy) => void): Subscription;
  /** Open the system's open dialog and say what the chosen file is (desktop only). The file is
   *  only read: not imported, opened, unpacked or run. The window never learns where it is. */
  identifyFileDialog?(): Promise<void>;
  /** Insert › Picture › From a file (ADR-0074): the system's open dialog for one picture, imported
   *  by the core; `onPictureImported` then names the file it became (or why not). */
  insertPictureDialog?(): Promise<void>;
  onPictureImported?(cb: (r: PictureImported) => void): Subscription;
  /** Review mode: open the system's open dialog and compare the chosen file's SHA-256 with the
   *  exports the open project recorded (desktop only). Reads only; records nothing. */
  checkSubmittedFileDialog?(): Promise<void>;
  onSubmittedChecked?(cb: (r: import("./integrity.ts").SubmittedResult) => void): Subscription;
  onFileIdentified?(cb: (r: { ok: true; identity: import("../contracts/FileIdentity").FileIdentity } | { ok: false; summary: string }) => void): Subscription;
  /** Open the system's save dialog and write a source's content there as structured JSON
   *  (desktop only). The window never names a folder; closing the dialog saves nothing. */
  exportSourceJsonDialog?(assetId: string): Promise<void>;
  /** Save the project's sources as a reference file where the student chooses (ADR-0067). */
  exportSourcesDialog?(format: import("../contracts/SourceExportFormat").SourceExportFormat, style: string | null, ids: string[] | null): Promise<void>;
  onSourcesExported?(cb: (r: { ok: true; file_name: string; bytes: number } | { ok: false; summary: string }) => void): Subscription;
  /** How an export ended. Carries the file's name, never its folder. */
  onSourceExported?(cb: (r: { ok: true; file_name: string; bytes: number } | { ok: false; summary: string }) => void): Subscription;
  /** Open the system's save dialog and export a paper (desktop only). Rejects with "No document
   *  yet" before any dialog when the editor has not made the document. */
  /** `comments`: with the paper's comments, coloured by author or kind (ADR-0066). */
  exportDocumentDialog?(documentId: string, format: ExportFormat, comments?: "author" | "kind" | null): Promise<void>;
  /** How a paper export ended. Carries the file's name, never its folder. */
  onDocumentExported?(cb: (r: { ok: true; file_name: string; bytes: number; format: string } | { ok: false; summary: string }) => void): Subscription;
  /** Open Folio's models folder in the system file manager (desktop only). */
  openModelsFolder?(): Promise<void>;
  /** Choose a label picture for a model in the native picker (desktop only). */
  pickLabelImage?(modelId: string): Promise<void>;
  /** Pair a model with its vision projector (mmproj GGUF) in the native picker (desktop only). */
  pickProjectorDialog?(modelId: string): Promise<void>;
  /** GGUF files dropped on the window were registered (their IDs). */
  onModelDropped?(cb: (d: { ids: string[] }) => void): Subscription;
  /** Model runtime state, pushed when it changes (loading, ready, restarting, gave up…). */
  onRuntimeStatus?(cb: (s: RuntimeStatus) => void): Subscription;
  /** Folio Capture's switch (desktop only; the extension can never change it). */
  captureSetEnabled?(enabled: boolean): Promise<unknown>;
  /** A fresh one-time code to pair a browser extension (desktop only). */
  capturePairingCode?(): Promise<import("./capture.ts").PairingCode>;
  /** "Show in Folio" from the browser extension: open this captured source (desktop). */
  onCaptureShow?(cb: (s: import("./capture.ts").CaptureShow) => void): Subscription;
  /** Save a whole project as one `.folio` file in the system's save dialog (desktop only). The
   *  window never names a folder. An optional password seals it. */
  exportPackageDialog?(projectId: string, password: string | null): Promise<void>;
  onPackageExported?(cb: (r: PackageExported) => void): Subscription;
  /** Pick a `.folio` file in the system's open dialog and bring it in as a new project. */
  importPackageDialog?(): Promise<void>;
  /** Open a `.folio` file for review only, without bringing it in (desktop; ADR-0055). */
  reviewPackageDialog?(): Promise<void>;
  /** Where each page begins as the PDF export lays out the editor's paper (ADR-0055). */
  documentPages?(documentId: string, body: unknown): Promise<import("../contracts/PageLayout").PageLayout>;
  /** The password for a sealed file that the core is holding (by token, never by path). */
  importPackageUnlock?(token: string, password: string): Promise<void>;
  importPackageCancel?(): Promise<void>;
  onPackageImported?(cb: (r: PackageImported) => void): Subscription;
  /** Back a project up now / restore one of its backups as a new project. */
  backUpNow?(projectId: string): Promise<void>;
  restoreBackup?(projectId: string, file: string): Promise<void>;
  onBackupDone?(cb: (r: BackupDone) => void): Subscription;
  /** Ask the assistant with its answer streamed (`onAssistantDelta`) while it is written; the
   *  result is the recorded exchange, as with `execute`. Stop with `assistant.stop`. */
  assistantAsk?(cmd: CommandEnvelope): Promise<unknown>;
  /** Run a code block or check a Lean block off the window's thread (desktop only); the result is
   *  the recorded run. Stop with `code.stop` through `execute`. */
  codeRun?(cmd: CommandEnvelope): Promise<unknown>;
  /** Choose the project's Lake project in the native folder dialog, or forget it (desktop only). */
  chooseLakeProject?(clear: boolean): Promise<void>;
  /** Pieces of an answer as they arrive (not a record: the exchange is recorded when it ends). */
  onAssistantDelta?(cb: (d: import("../contracts/AssistDelta").AssistDelta) => void): Subscription;
  /** Test a role's model off the window's thread (desktop). */
  testModelRole?(role: "writing" | "reasoning" | "vision" | "embeddings"): Promise<import("../contracts/ModelTestReport").ModelTestReport>;
  /** Check the paper's writing off the window's thread (desktop): Folio's deterministic checker. */
  writingCheck?(request: import("../contracts/WritingCheckRequest").WritingCheckRequest): Promise<import("../contracts/WritingReport").WritingReport>;
  /** Choose a reference pack (.folio-dict or .zim) in the native picker (desktop only). */
  pickReferencePack?(): Promise<void>;
  /** How installing a chosen pack is going (its file name only). */
  onReferencePack?(cb: (p: import("./reference.ts").PackProgress) => void): Subscription;
  /** Keep a dictionary or encyclopedia entry as a source (desktop only, off the window's thread). */
  referenceCite?(entry: import("../contracts/CiteEntry").CiteEntry): Promise<{ source: SourceView; asset_id: string }>;
  /** Pass the open project to a group member (desktop; ADR-0059): signed in the core, saved where
   *  the student chooses in the system's dialog; an optional password seals it. */
  handoffPassDialog?(projectId: string, toPerson: string | null, toName: string, note: string, password: string | null): Promise<void>;
  onHandoffPassed?(cb: (r: HandoffPassedEvent) => void): Subscription;
  /** Pick a hand-off file and see who held it and what changed before deciding. */
  handoffReceiveDialog?(): Promise<void>;
  handoffReceiveUnlock?(token: string, password: string): Promise<void>;
  onHandoffInspected?(cb: (r: HandoffInspected) => void): Subscription;
  /** Continue from the inspected file, or open it as a separate copy. */
  handoffDecide?(token: string, separate: boolean): Promise<void>;
  handoffCancel?(): Promise<void>;
  onHandoffReceived?(cb: (r: HandoffReceived) => void): Subscription;
  /** Make a new key for this computer's person (ADR-0060; signed into each project with the old one). */
  personNewKey?(): Promise<import("../contracts/LocalPerson").LocalPerson>;
  /** Record that this computer's person continues a member whose key was lost (to be confirmed in person). */
  memberReplaceKey?(personId: string): Promise<{ replacement_id: string; confirmed: boolean }>;
  /** What combining the inspected file with this copy would do (nothing changes yet). */
  handoffMergePlan?(token: string): Promise<import("../contracts/MergePlan").MergePlan>;
  /** Combine them, with a decision for every passage and item changed in both. */
  handoffMerge?(token: string, decisions: import("../contracts/MergeDecision").MergeDecision[]): Promise<{ project_id: string; merge: { merge_id: string; papers: number; decisions: number } }>;
  /** One Group dialog action (ADR-0069): add an instructor, continue under a new key, sign a confirmation. */
  groupAct?(action: "add_instructor" | "key_break" | "confirm_code", args: Record<string, unknown>): Promise<Record<string, unknown>>;
  /** Core events (at-least-once, per-stream sequence). Call the result to unsubscribe. */
  subscribe?(onDelivery: (d: EventDelivery) => void): Subscription;
}

/** How passing a project on ended (ADR-0059). */
export type HandoffPassedEvent =
  | { ok: true; passed: import("../contracts/HandoffPassed").HandoffPassed }
  | { ok: false; summary: string };
/** A hand-off file looked at before deciding; `password` when it is sealed. */
export type HandoffInspected =
  | { ok: true; inspection: import("../contracts/HandoffInspection").HandoffInspection }
  | { ok: false; summary: string; password?: "needed" | "wrong" | null; token?: string; file_name?: string };
export type HandoffReceived =
  | { ok: true; separate: boolean; result: { project: ProjectSummary | { project: ProjectSummary } } }
  | { ok: false; summary: string };

/** How a package export ended. Carries the file's name, never its folder. */
export type PackageExported =
  | { ok: true; file_name: string; package: PackageInfo }
  | { ok: false; summary: string; password?: string | null };
/** How bringing a package in ended. `password` is "needed" or "wrong" when one must be typed;
 *  `token` then names the file the core is holding. */
export type PackageImported =
  | { ok: true; file_name: string; project: ProjectSummary; review?: boolean }
  | { ok: false; summary: string; password?: "needed" | "wrong" | null; token?: string; file_name?: string; review?: boolean };
export type BackupDone =
  | { ok: true; action: "backup"; backup: BackupEntry }
  | { ok: true; action: "restore"; project: ProjectSummary }
  | { ok: false; action: "backup" | "restore"; summary: string };

/** Unsubscribe function that also says when the subscription is live. */
export type Subscription = (() => void) & { ready: Promise<void> };

/** What Insert › Picture › From a file brought in (`paper://picture`). */
export type PictureImported =
  | { ok: true; asset: import("../contracts/AssetSummary").AssetSummary }
  | { ok: false; cancelled: true }
  | { ok: false; summary: string };

export function subscription(stop: () => void, ready: Promise<void> = Promise.resolve()): Subscription {
  return Object.assign(() => stop(), { ready });
}

export function isErrorEnvelope(e: unknown): e is ErrorEnvelope {
  return typeof e === "object" && e !== null && "code" in e && "summary" in e;
}

/** A user-facing sentence for any failure. */
export function failureText(e: unknown): string {
  return isErrorEnvelope(e) ? e.summary : "Something went wrong. Nothing was changed.";
}

/** `record.check`: the chain, and the project's data compared with it. */
export interface RecordCheck {
  events: number;
  fingerprint: string;
  broken_at: number | null;
  /** True when every compared row matches its recorded event and the structure is Folio's own. */
  agrees: boolean;
  /** One sentence in plain words, as the reports print it. */
  summary: string;
  data: { compared: number; problem_count: number; papers_not_covered: number; problems: { area: string; record_id: string | null; detail: string }[] };
}

/** `record.anchor`: where an earlier fingerprint lies in today's record, if anywhere. */
export interface RecordAnchor {
  /** The fingerprint is the hash of this event, and the chain verifies up to it. */
  found_at: number | null;
  events: number;
  broken_at: number | null;
}
