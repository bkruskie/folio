// Documents client: the project's papers, their versions and each passage's history. The core's
// `documents` module owns them; this only asks it. A save states the revision it was based on,
// and the core refuses it if the paper changed since (nothing is overwritten silently).
import type { ChapterSeparator } from "../contracts/ChapterSeparator";
import type { DocumentSettings } from "../contracts/DocumentSettings";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { DocumentVersionSummary } from "../contracts/DocumentVersionSummary";
import type { DocumentVersionView } from "../contracts/DocumentVersionView";
import type { DocumentView } from "../contracts/DocumentView";
import type { SegmentHistory } from "../contracts/SegmentHistory";
import type { SegmentOriginReport } from "../contracts/SegmentOriginReport";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { FigureView } from "../contracts/FigureView";
import type { ModelReading } from "../contracts/ModelReading";
import type { CommentKind, CommentView, Comparison, FigureCaption, OldFigures, Placement, PlacementRequest } from "./review.ts";
import type { AssignmentDetails } from "../contracts/AssignmentDetails";
import type { AssignmentView } from "../contracts/AssignmentView";
import type { DraftJournalWrite } from "../contracts/DraftJournalWrite";
import type { DraftOffer } from "../contracts/DraftOffer";

export interface DocumentsApi {
  /** Where each page begins as the PDF export lays out `body` (desktop; ADR-0055). */
  pages?: (documentId: string, body: unknown) => Promise<import("../contracts/PageLayout").PageLayout>;
  list(): Promise<DocumentSummary[]>;
  get(id: string): Promise<DocumentView>;
  versions(id: string): Promise<DocumentVersionSummary[]>;
  version(id: string, revision: number): Promise<DocumentVersionView>;
  history(id: string, segmentId: string): Promise<SegmentHistory>;
  create(projectId: string, name: string): Promise<DocumentView>;
  rename(projectId: string, d: DocumentSummary, name: string): Promise<DocumentView>;
  archive(projectId: string, d: DocumentSummary): Promise<DocumentView>;
  /** Bring an archived paper back to the list (archiving is never a deletion). */
  unarchive?(projectId: string, d: DocumentSummary): Promise<DocumentView>;
  setSettings(projectId: string, d: DocumentSummary, settings: DocumentSettings): Promise<DocumentView>;
  /** Save the whole body, based on revision `d.revision`, with the origins the editor saw. */
  save(projectId: string, d: DocumentSummary, body: unknown, origins: SegmentOriginReport[]): Promise<DocumentView>;
  /** Bring back an earlier version as a new one; nothing is deleted. */
  restore(projectId: string, d: DocumentSummary, revision: number): Promise<DocumentView>;
  /** Bring one passage back as it was in an earlier version (reject a change); a new version. */
  restorePassage(projectId: string, d: DocumentSummary, revision: number, segmentId: string): Promise<DocumentView>;
  /** The project's assignment details. */
  assignment(): Promise<AssignmentView>;
  /** Replace them, based on the revision the student saw. */
  setAssignment(projectId: string, details: AssignmentDetails, expectedRevision: number): Promise<AssignmentView>;
  /** Called when documents may have changed (or events were missed). */
  watch(onChanged: () => void): Subscription;
  // Reviewing the paper (ADR: comments, figures, compare).
  /** Every comment on a paper, anchored against the paper as it is now. */
  comments(id: string): Promise<CommentView[]>;
  /** Comment on words of a passage; the range is in the core's plain text of that passage, in
   *  the paper as saved at `d.revision`. */
  addComment(projectId: string, d: DocumentSummary, segmentId: string, start: number, end: number, text: string,
    more?: { kind?: CommentKind | null; mentions?: string[] }): Promise<CommentView>;
  reply(projectId: string, c: CommentView, text: string, mentions?: string[]): Promise<CommentView>;
  /** The writer changes their comment's words (the earlier words stay on record; ADR-0066). */
  editComment?(projectId: string, c: CommentView, text: string): Promise<CommentView>;
  /** A reply's writer changes its words; the earlier words stay in the record (ADR-0073). */
  editReply?(projectId: string, c: CommentView, replySeq: number, text: string): Promise<CommentView>;
  /** The writer withdraws their comment: out of the margin, kept on record. */
  withdrawComment?(projectId: string, c: CommentView): Promise<CommentView>;
  /** The writer puts back a comment they withdrew (Undo after Delete; recorded, ADR-0072). */
  restoreComment?(projectId: string, c: CommentView): Promise<CommentView>;
  /** The group's members, for @mentions (absent where people are not available). */
  members?(): Promise<{ person_id: string; display_name: string; role: string }[]>;
  /** This computer's person id (to tell "mine" and leave me out of mentions). */
  me?(): Promise<string | null>;
  /** Comments changed elsewhere (instructor feedback, ADR-0070): the margin reloads. */
  onCommentsChanged?(cb: () => void): () => void;
  /** resolve / reopen (open ↔ resolved); keep / dismiss (an assistant's suggestion). */
  setCommentState(projectId: string, c: CommentView, action: "resolve" | "reopen" | "keep" | "dismiss"): Promise<CommentView>;
  /** Two versions compared passage by passage. */
  compare(id: string, from: number, to: number): Promise<Comparison>;
  /** Saved figures (all sources) and picture files, for placing in the paper. */
  figures(): Promise<FigureView[]>;
  pictures(): Promise<AssetSummary[]>;
  /** A model's readings of a figure (suggestions; shown only for the student to copy from). */
  readings(evidenceId: string): Promise<ModelReading[]>;
  /** The image and caption(s) for a figure or picture, in the paper's style. */
  placement(req: PlacementRequest): Promise<Placement>;
  /** A figure's label (at `number`, in `chapter` when figures are numbered with chapters) and
   *  credit in `style`, as the paper shows it now. */
  figureCaption(style: string, number: number, attrs: Record<string, unknown>, chapter?: { chapter: number; separator: ChapterSeparator } | null): Promise<FigureCaption>;
  /** Older figures (picture + written caption) in the paper, with what converting keeps. */
  oldFigures(id: string): Promise<OldFigures>;
  /** Convert the older figures the student confirmed (picture passage ids); a new version. */
  convertFigures(projectId: string, d: DocumentSummary, segmentIds: string[]): Promise<DocumentView>;
  /** A figure's region or a picture file, as a data URL, for showing in the paper. */
  imageUrl(a: { evidenceId: string | null; assetId: string }): Promise<string>;
  /** The draft journal (ADR-0053): the editor's unsaved blocks, kept on disk within a fraction of a second. */
  journal?: ((projectId: string, w: DraftJournalWrite) => Promise<unknown>) | undefined;
  /** Everything up to `throughSeq` is saved: the journal can go. */
  clearDraft?: ((projectId: string, documentId: string, throughSeq: number) => Promise<unknown>) | undefined;
  /** Words typed before Folio closed that the saved paper lacks. */
  draftPending?: ((documentId: string) => Promise<DraftOffer | null>) | undefined;
  /** Bring them back as a new version (origin "restored"), or set them aside; both recorded. */
  recoverDraft?: ((projectId: string, d: DocumentSummary) => Promise<DocumentView>) | undefined;
  discardDraft?: ((projectId: string, d: DocumentSummary) => Promise<unknown>) | undefined;
  /** Imported files, what Folio found in one, and a source made from it (cite before Source details, R2). */
  files?: (() => Promise<AssetSummary[]>) | undefined;
  detect?: ((assetId: string) => Promise<import("../contracts/FileDetection").FileDetection>) | undefined;
  createSource?: ((projectId: string, kind: import("../contracts/SourceKind").SourceKind, fields: import("../contracts/SourceFields").SourceFields, assetId: string, fromFile: string[]) => Promise<import("../contracts/SourceView").SourceView>) | undefined;
  /** Insert › Picture › From a file (desktop, ADR-0074): the system's open dialog; the picture is
   *  imported by the core and comes back as the file it became (null: the dialog was closed). */
  pictureFromFile?: (() => Promise<AssetSummary | null>) | undefined;
  /** The project's sources, to cite a work as a whole (with a page) before saving evidence. */
  sources?: (() => Promise<import("../contracts/SourceView").SourceView[]>) | undefined;
}

const commentListeners = new Set<() => void>();
/** Comments were added outside the paper (instructor feedback opened, ADR-0070): margins reload. */
export function notifyCommentsChanged(): void { for (const l of commentListeners) l(); }

export function documentsFrom(t: CoreTransport): DocumentsApi {
  const on = (d: DocumentSummary) => ({ record_id: d.id, expected_revision: d.revision });
  const run = (type: string, p: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, p, payload, target)) as Promise<DocumentView>;
  return {
    ...(t.documentPages ? { pages: (id: string, body: unknown) => t.documentPages!(id, body) } : {}),
    list: () => t.query("documents.list"),
    get: (document_id) => t.query("document.get", { document_id }),
    versions: (document_id) => t.query("document.versions", { document_id }),
    version: (document_id, revision) => t.query("document.version", { document_id, revision }),
    history: (document_id, segment_id) => t.query("segment.history", { document_id, segment_id }),
    create: (p, name) => run("document.create", p, { name }),
    rename: (p, d, name) => run("document.rename", p, { name }, on(d)),
    archive: (p, d) => run("document.archive", p, {}, on(d)),
    unarchive: (p, d) => run("document.unarchive", p, {}, on(d)),
    setSettings: (p, d, settings) => run("document.settings.set", p, { settings }, on(d)),
    save: (p, d, body, origins) => run("document.save", p, { body, origins }, on(d)),
    restore: (p, d, revision) => run("document.restore", p, { revision }, on(d)),
    restorePassage: (p, d, revision, segment_id) => run("document.restore_passage", p, { revision, segment_id }, on(d)),
    assignment: () => t.query("assignment.get"),
    setAssignment: (p, details, expected_revision) =>
      t.execute(makeCommand("assignment.set", p, { details, expected_revision })) as Promise<AssignmentView>,
    comments: (document_id) => t.query("comments.list", { document_id }),
    addComment: (p, d, segment_id, start, end, text, more) =>
      t.execute(makeCommand("comment.add", p, {
        document_id: d.id, revision: d.revision, segment_id, start, end, text,
        ...(more?.kind ? { kind: more.kind } : {}), ...(more?.mentions?.length ? { mentions: more.mentions } : {}),
      })) as Promise<CommentView>,
    reply: (p, c, text, mentions) =>
      t.execute(makeCommand("comment.reply", p, { text, ...(mentions?.length ? { mentions } : {}) }, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    editComment: (p, c, text) =>
      t.execute(makeCommand("comment.edit", p, { text }, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    editReply: (p, c, reply_seq, text) =>
      t.execute(makeCommand("comment.reply_edit", p, { reply_seq, text }, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    withdrawComment: (p, c) =>
      t.execute(makeCommand("comment.withdraw", p, {}, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    restoreComment: (p, c) =>
      t.execute(makeCommand("comment.restore", p, {}, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    members: async () => (await t.query("people.members")).map((m) => ({ person_id: m.person_id, display_name: m.display_name, role: String(m.role) })),
    me: async () => (await t.query("people.me")).id ?? null,
    onCommentsChanged: (cb) => { commentListeners.add(cb); return () => { commentListeners.delete(cb); }; },
    setCommentState: (p, c, action) =>
      t.execute(makeCommand(`comment.${action}`, p, {}, { record_id: c.id, expected_revision: c.revision })) as Promise<CommentView>,
    compare: (document_id, from, to) => t.query("document.compare", { document_id, from, to }),
    figures: () => t.query("figures.list", {}),
    pictures: async () => (await t.query("assets.list")).filter((a) => /^image\/(png|jpeg|webp)$/.test(a.media_type)),
    readings: (evidence_id) => t.query("figure.readings", { evidence_id }),
    placement: (req) => t.query("figure.placement", req),
    figureCaption: (style, number, attrs, chapter) => t.query("figure.caption", chapter ? { style, number, attrs, chapter: chapter.chapter, separator: chapter.separator } : { style, number, attrs }),
    oldFigures: (document_id) => t.query("document.old_figures", { document_id }),
    convertFigures: (p, d, segment_ids) => run("document.convert_figures", p, { segment_ids }, on(d)),
    sources: () => t.query("sources.list"),
    ...(t.insertPictureDialog && t.onPictureImported ? { pictureFromFile: () => pictureFromFile(t) } : {}),
    files: () => t.query("assets.list"),
    detect: (asset_id) => t.query("source.detect", { asset_id }),
    createSource: (p, kind, fields, asset_id, from_file) =>
      t.execute(makeCommand("source.create", p, { kind, fields, asset_id, ...(from_file.length ? { from_file } : {}) })) as Promise<import("../contracts/SourceView").SourceView>,
    journal: (p, w) => t.execute(makeCommand("draft.journal", p, w)),
    clearDraft: (p, document_id, through_seq) => t.execute(makeCommand("draft.clear", p, { document_id, through_seq })),
    draftPending: (document_id) => t.query("draft.pending", { document_id }),
    recoverDraft: (p, d) => run("document.recover_draft", p, {}, on(d)),
    discardDraft: (p, d) => t.execute(makeCommand("document.discard_draft", p, {}, on(d))),
    imageUrl: async ({ evidenceId, assetId }) =>
      (evidenceId ? await t.query("figure.image", { evidence_id: evidenceId }) : await t.query("asset.image", { asset_id: assetId })).data_url,
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^(document|comment)\./.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** Open the picture dialog and wait for the core to say what it imported. */
function pictureFromFile(t: CoreTransport): Promise<AssetSummary | null> {
  return new Promise((resolve, reject) => {
    const stop = t.onPictureImported!((r) => {
      stop();
      if (r.ok) resolve(r.asset);
      else if ("cancelled" in r) resolve(null);
      else reject(new Error(r.summary));
    });
    void stop.ready.then(() => t.insertPictureDialog!()).catch((e: unknown) => { stop(); reject(e instanceof Error ? e : new Error(String(e))); });
  });
}
