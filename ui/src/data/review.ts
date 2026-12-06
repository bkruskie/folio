// Types for reviewing a paper: comments (anchored by the core), version comparison and figure
// placement. They mirror `domain::comments`, `domain::compare` and `domain::paperfigures`.

export type AnchorState = "exact" | "shifted" | "followed" | "detached";

export interface CommentAnchor {
  state: AnchorState;
  segment_id: string | null;
  start: number | null;
  end: number | null;
  /** Why it moved, or why its words are gone. */
  note: string | null;
}

/** What a comment is (chosen when writing it; ADR-0066). */
export type CommentKind = "praise" | "suggestion" | "question" | "must_fix";
/** Where it comes from: the student who owns the paper, a group member, or (reserved for a later,
 *  signed layer) an instructor's feedback. */
export type CommentSource = "student" | "member" | "instructor_feedback";

export interface Mention { person_id: string; name: string }

export interface CommentReply {
  seq: number; text: string; at: number;
  person_id?: string | null; author_name?: string | null; mentions?: Mention[];
  /** Written by this computer's person: they may edit it (ADR-0073). */
  mine?: boolean;
  /** The words as first written; `text` is the latest edit. */
  original_text?: string;
  edits?: { seq: number; text: string; at: number }[];
}

export interface CommentView {
  id: string;
  document_id: string;
  segment_id: string;
  start: number;
  end: number;
  /** The commented words, as Folio read them from the saved paper. */
  quote: string;
  anchored_revision: number;
  text: string;
  author: "student" | "assistant";
  ai_session_id: string | null;
  status: "open" | "resolved" | "suggested" | "dismissed";
  revision: number;
  created_at: number;
  updated_at: number;
  replies: CommentReply[];
  anchor: CommentAnchor;
  /** Who wrote it (absent: the project's owner, or the assistant). */
  person_id?: string | null;
  author_name?: string | null;
  /** Written by this computer's person: they may edit or withdraw it. */
  mine?: boolean;
  kind?: CommentKind | null;
  source?: CommentSource;
  mentions?: Mention[];
  /** When its writer withdrew it (kept on record, out of the margin). */
  withdrawn_at?: number | null;
  /** The words as first written; `text` is the latest edit. */
  original_text?: string;
  edits?: { seq: number; text: string; at: number }[];
}

export interface Piece { op: "same" | "ins" | "del"; text: string }

export interface PassageCompare {
  segment_id: string;
  kind: "paragraph" | "heading" | "caption";
  status: "same" | "inserted" | "deleted" | "changed";
  moved: boolean;
  old_text: string | null;
  new_text: string | null;
  pieces: Piece[];
  note: string | null;
}

export interface Comparison {
  from: number;
  to: number;
  from_at: number;
  to_at: number;
  from_words: number;
  to_words: number;
  passages: PassageCompare[];
  inserted: number;
  deleted: number;
  changed: number;
  moved: number;
}

export interface PlacementRequest {
  evidence_id?: string | null;
  asset_id?: string | null;
  style?: string;
  number: number;
  title: string;
  page?: string | null;
}

/** A figure's label and credit, rendered by the core from its structure (`figure.caption`). */
export interface FigureCaption {
  label: string;
  title: string;
  credit_runs: { text: string; italic: boolean }[] | null;
  credit: string | null;
  missing: string[];
  note: string | null;
  /** APA: label and title above the figure, the note below. */
  above: boolean;
  /** Where the label goes: the style's place unless the student chose one (ADR-0074). */
  label_above?: boolean;
  /** IEEE: credited as "Reproduced from [n]" (numbered with the reference list on export). */
  by_reference: boolean;
  /** The caption blocks export writes above and below the picture (`caption` nodes), so the page
   *  on screen shows the same words in the same places (`paperfigures::caption_blocks`). */
  above_blocks?: Record<string, unknown>[];
  below_blocks?: Record<string, unknown>[];
}

export interface Placement {
  asset_id: string;
  evidence_id: string | null;
  source_id: string | null;
  /** From the student's own description; empty when they have not written one. */
  alt: string;
  /** The block to insert: one `image` node carrying the figure's structure. */
  nodes: Record<string, unknown>[];
  /** The label at that place (preview only; the paper numbers figures by order). */
  label: string;
  missing: string[];
  note: string | null;
  credit: string | null;
}

/** An older figure (picture + written caption, from before figures were numbered for you) and
 *  what converting it keeps. */
export interface OldFigure {
  segment_id: string;
  caption_segments: string[];
  /** The captions as written, one per line. */
  caption_text: string;
  /** The caption words that are not Folio's label or credit: kept as the figure's title. */
  title: string;
  page: string | null;
  label_found: boolean;
  credit_found: boolean;
  /** Why this figure stays as written, when it cannot be converted. */
  refused: string | null;
}

export interface OldFigures { revision: number; figures: OldFigure[] }
