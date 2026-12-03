// The Reference panel's client (ADR-0052): the built-in dictionary and thesaurus, installed packs
// (dictionaries, encyclopedias), online look-ups opened in the student's own browser (recorded,
// refused under strict isolation by the core) and entries kept as citable sources.
import type { ArticleSearch } from "../contracts/ArticleSearch";
import type { ArticleTextSearch } from "../contracts/ArticleTextSearch";
import type { ArticleView } from "../contracts/ArticleView";
import type { CiteEntry } from "../contracts/CiteEntry";
import type { DictionaryLookup } from "../contracts/DictionaryLookup";
import type { PackLookup } from "../contracts/PackLookup";
import type { PacksOverview } from "../contracts/PacksOverview";
import type { SourceView } from "../contracts/SourceView";
import type { ThesaurusRequest } from "../contracts/ThesaurusRequest";
import type { ThesaurusResult } from "../contracts/ThesaurusResult";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport, Subscription } from "./transport.ts";

/** How installing a chosen pack is going (the file's name only). */
export type PackProgress = { name: string; state: "checking" | "installed" | "refused"; summary?: string };

export interface ReferenceApi {
  define(query: string): Promise<DictionaryLookup>;
  thesaurus(request: ThesaurusRequest): Promise<ThesaurusResult>;
  packs(documentId?: string | null): Promise<PacksOverview>;
  wordnetLicence(): Promise<string>;
  lookupInPack(packId: string, word: string): Promise<PackLookup>;
  searchArticles(packId: string, query: string): Promise<ArticleSearch>;
  article(packId: string, path: string): Promise<ArticleView>;
  /** Articles whose words match, from Folio's own index of the encyclopedia (ADR-0055). */
  searchArticleText?: (packId: string, query: string) => Promise<ArticleTextSearch>;
  /** A picture in an article, from the encyclopedia file itself (never the network). */
  picture?: (packId: string, path: string) => Promise<import("../contracts/ArticlePicture").ArticlePicture>;
  /** How far whole-article indexing has come, and starting (or continuing) it. */
  fullTextStatus?: (packId: string) => Promise<import("./transport.ts").Queries["reference.pack.fulltext_status"]>;
  indexWholeArticles?: (packId: string) => Promise<unknown>;
  /** Open a word (or a pack's download page) in the student's browser; returns the address. */
  openOnline(service: string, term: string): Promise<{ url: string }>;
  removePack(packId: string): Promise<unknown>;
  setSpelling(projectId: string, documentId: string, packId: string, on: boolean): Promise<unknown>;
  /** Choose a pack in the native file dialog (desktop only); progress arrives on `onPack`. */
  installDialog?: () => Promise<void>;
  onPack?: (cb: (p: PackProgress) => void) => Subscription;
  /** Keep an entry as a source in the open project (desktop only). */
  keep?: (entry: CiteEntry) => Promise<{ source: SourceView; asset_id: string }>;
}

export function referenceFrom(t: CoreTransport): ReferenceApi {
  return {
    define: (query) => t.query("reference.define", { query }),
    thesaurus: (request) => t.query("reference.thesaurus", { request }),
    packs: (document_id) => t.query("reference.packs", document_id ? { document_id } : {}),
    wordnetLicence: async () => (await t.query("reference.wordnet_licence")).text,
    lookupInPack: (pack_id, word) => t.query("reference.pack.lookup", { pack_id, word }),
    searchArticles: (pack_id, query) => t.query("reference.article.search", { pack_id, query }),
    article: (pack_id, path) => t.query("reference.article", { pack_id, path }),
    searchArticleText: (pack_id, query) => t.query("reference.article.fulltext", { pack_id, query }),
    picture: (pack_id, path) => t.query("reference.article.picture", { pack_id, path, max_px: 640 }),
    fullTextStatus: (pack_id) => t.query("reference.pack.fulltext_status", { pack_id }),
    indexWholeArticles: (id) => t.execute(makeCommand("reference.pack.fulltext", null, {}, { record_id: id, expected_revision: null })),
    openOnline: async (service, term) => (await t.execute(makeCommand("reference.online.open", null, { service, term }))) as { url: string },
    removePack: (id) => t.execute(makeCommand("reference.pack.remove", null, {}, { record_id: id, expected_revision: null })),
    setSpelling: (p, d, pack_id, on) => t.execute(makeCommand("reference.pack.spelling", p, { pack_id, on }, { record_id: d, expected_revision: null })),
    ...(t.pickReferencePack ? { installDialog: () => t.pickReferencePack!() } : {}),
    ...(t.onReferencePack ? { onPack: (cb: (p: PackProgress) => void) => t.onReferencePack!(cb) } : {}),
    ...(t.referenceCite ? { keep: (entry: CiteEntry) => t.referenceCite!(entry) } : {}),
  };
}

// One Reference client for the window (set by main.tsx), so the paper, the source viewer and the
// side panel reach it without threading it through every component.
let current: ReferenceApi | null = null;
const listeners = new Set<(term: LookupRequest) => void>();

export function setReference(api: ReferenceApi | null) { current = api; }
export function referenceApi(): ReferenceApi | null { return current; }

// The paper open in the editor (its spelling check is what packs may join).
let paper: string | null = null;
export function setCurrentPaper(id: string | null) { paper = id; }
export function currentPaper(): string | null { return paper; }

/** Ask the Reference panel to look something up (from the paper or the source viewer). */
export interface LookupRequest { term: string; from: "paper" | "source" | "search" }
let pending: LookupRequest | null = null;
export function requestLookup(r: LookupRequest) {
  // Kept until a panel takes it: the panel may only now be opening.
  pending = r;
  for (const l of listeners) l(r);
}
/** The last request not yet shown (a panel that just opened shows it). */
export function takeLookup(): LookupRequest | null {
  const r = pending;
  pending = null;
  return r;
}
export function onLookup(cb: (r: LookupRequest) => void): () => void {
  listeners.add(cb);
  return () => { listeners.delete(cb); };
}

/** Wiktionary-style labels that say a word is informal, contested or regional. */
export const INFORMAL_LABELS = new Set(["slang", "informal", "colloquial", "colloquialism", "vulgar", "vulgarism", "derogatory",
  "offensive", "disparagement", "ethnic slur", "obscenity", "Internet", "neologism", "nonstandard", "humorous", "dated",
  "archaic", "archaism", "obsolete", "regional", "dialectal"]);
