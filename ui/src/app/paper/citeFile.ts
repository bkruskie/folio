// Cite a file before its Source details are saved (use case R2): the details Folio found in the
// file become the source, unverified and marked as from the file (the core reads the file again
// and records a field as from the file only if it finds the same value). Values the file gives
// in disagreeing places are left out: Folio never picks one. The citation check then lists what
// is still unverified or missing.
import type { FileDetection } from "../../contracts/FileDetection";
import type { SourceFields } from "../../contracts/SourceFields";
import type { SourceKind } from "../../contracts/SourceKind";

export interface FromFile { kind: SourceKind; fields: SourceFields; fromFile: string[] }

const EMPTY: SourceFields = {
  title: null, authors: [], issued: null, container_title: null, publisher: null, volume: null,
  issue: null, pages: null, doi: null, isbn: null, url: null, retrieved: null,
};
const TEXT_FIELDS = ["title", "issued", "container_title", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved"] as const;

/** The fields to cite a file by, from what Folio found in it; null when it found no title. */
export function fieldsFromDetection(d: FileDetection, mediaType: string): FromFile | null {
  const disputed = new Set(d.conflicts.map((c) => c.field));
  const fields: SourceFields = { ...EMPTY, authors: [] };
  const fromFile: string[] = [];
  // The most reliable usable value of each field (the list is in Folio's order of reliability).
  const rank = { high: 0, medium: 1, low: 2 } as const;
  const values = [...d.values].filter((v) => v.usable && !disputed.has(v.field)).sort((a, b) => rank[a.confidence] - rank[b.confidence]);
  for (const v of values) {
    if (fromFile.includes(v.field)) continue;
    if (v.field === "authors") {
      if (!v.authors.length) continue;
      fields.authors = v.authors;
    } else if ((TEXT_FIELDS as readonly string[]).includes(v.field)) {
      (fields as unknown as Record<string, string | null>)[v.field] = v.value;
    } else continue;
    fromFile.push(v.field);
  }
  if (!fields.title) return null;
  // The kind by a stated rule from what was found; the student can change it in Source details.
  const kind: SourceKind = mediaType.startsWith("image/") ? "image"
    : fields.container_title && fields.volume ? "journal_article"
    : fields.isbn ? "book"
    : fields.url && !fields.doi ? "web_page"
    : "other";
  return { kind, fields, fromFile };
}
