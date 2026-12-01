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
  replies: { seq: number; text: string; at: number }[];
  anchor: CommentAnchor;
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

export interface Placement {
  asset_id: string;
  evidence_id: string | null;
  source_id: string | null;
  /** From the student's own description; empty when they have not written one. */
  alt: string;
  /** ProseMirror blocks to insert in order. */
  nodes: Record<string, unknown>[];
  missing: string[];
  note: string | null;
  credit: string | null;
}
