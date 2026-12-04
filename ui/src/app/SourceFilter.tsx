// Find a source among many (use case R3): a search box, filters (kind, reading state, has
// evidence, verified) and a sort (name, date added, last read, citations). Everything is read
// from the core's records; a filter that cannot be known (no citation check here) is not offered.
import { useEffect, useId, useMemo, useState } from "react";
import type { ResearchApi } from "../data/research.ts";
import type { ProvenanceApi } from "../data/provenance.ts";
import type { CitationsApi } from "../data/citations.ts";
import { Search } from "lucide-react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { SourceKind } from "../contracts/SourceKind";
import type { SourceView } from "../contracts/SourceView";
import { KINDS } from "./SourceDetails.tsx";
import { t, useT } from "../i18n/index.ts";

export type SortBy = "name" | "added" | "read" | "cited";
export interface SourceQuery {
  text: string;
  kind: SourceKind | "none" | "";
  state: "" | "read" | "reading" | "failed";
  evidence: "" | "with" | "without";
  verified: "" | "yes" | "no";
  sort: SortBy;
}
export const NO_QUERY: SourceQuery = { text: "", kind: "", state: "", evidence: "", verified: "", sort: "added" };

/** What the list knows about each file, from the core's records. */
export interface SourceFacts {
  sources: SourceView[];
  evidence: EvidenceView[];
  /** When each file was last opened (ms), from the research record. */
  lastRead: Map<string, number>;
  /** Citations of each source in the papers, from the citation check; absent when not known. */
  cited?: Map<string, number> | undefined;
}

/** Show the tools once a project has this many files. */
export const FILTER_FROM = 8;

export function filterSources(assets: AssetSummary[], f: SourceFacts, q: SourceQuery): AssetSummary[] {
  const sourceOf = new Map<string, SourceView>();
  for (const s of f.sources) if (s.asset_id && !sourceOf.has(s.asset_id)) sourceOf.set(s.asset_id, s);
  const withEvidence = new Set(f.evidence.filter((e) => e.state === "accepted" && e.asset_id).map((e) => e.asset_id!));
  const text = q.text.trim().toLowerCase();
  const cites = (a: AssetSummary) => { const s = sourceOf.get(a.id); return s && f.cited ? f.cited.get(s.id) ?? 0 : 0; };
  const out = assets.filter((a) => {
    const s = sourceOf.get(a.id);
    if (text) {
      const hay = [a.name, s?.fields.title ?? "", ...(s?.fields.authors ?? []).map((x) => x.family)].join(" ").toLowerCase();
      if (!text.split(/\s+/).every((w) => hay.includes(w))) return false;
    }
    if (q.kind === "none" ? !!s : q.kind && s?.kind !== q.kind) return false;
    if (q.state === "read" && a.extraction !== "extracted") return false;
    if (q.state === "reading" && !["pending", "running"].includes(a.extraction)) return false;
    if (q.state === "failed" && a.extraction !== "failed") return false;
    if (q.evidence === "with" && !withEvidence.has(a.id)) return false;
    if (q.evidence === "without" && withEvidence.has(a.id)) return false;
    const verified = !!s && s.field_states.length > 0 && s.field_states.every((x) => x.verified);
    if (q.verified === "yes" && !verified) return false;
    if (q.verified === "no" && verified) return false;
    return true;
  });
  const by: Record<SortBy, (a: AssetSummary, b: AssetSummary) => number> = {
    name: (a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true }),
    added: (a, b) => a.created_at - b.created_at,
    // Most recently read first; never-read files last.
    read: (a, b) => (f.lastRead.get(b.id) ?? -1) - (f.lastRead.get(a.id) ?? -1),
    cited: (a, b) => cites(b) - cites(a),
  };
  return [...out].sort((a, b) => by[q.sort](a, b) || a.name.localeCompare(b.name));
}

export function SourceFilter({ q, onChange, shown, total, citedKnown }: {
  q: SourceQuery; onChange: (q: SourceQuery) => void; shown: number; total: number; citedKnown: boolean;
}) {
  const t = useT();
  const id = useId();
  const set = <K extends keyof SourceQuery>(k: K, v: SourceQuery[K]) => onChange({ ...q, [k]: v });
  const active = q.text || q.kind || q.state || q.evidence || q.verified;
  return (
    <div className="fo-srcfilter" role="search" aria-label={t("sources.findASource")}>
      <div className="fo-srcfilter-search">
        <Search size={14} aria-hidden="true" focusable="false" />
        <input type="search" aria-label={t("sources.searchSourcesByNameTitle")} placeholder={t("sources.searchSources")}
          value={q.text} maxLength={200} onChange={(e) => set("text", e.target.value)}
          onKeyDown={(e) => { if (e.key === "Escape" && q.text) { e.stopPropagation(); set("text", ""); } }} />
      </div>
      <div className="fo-srcfilter-row">
        <label htmlFor={`${id}-kind`}>{t("sources.kind")}</label>
        <select id={`${id}-kind`} value={q.kind} onChange={(e) => set("kind", e.target.value as SourceQuery["kind"])}>
          <option value="">{t("sources.any")}</option>
          {KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label}</option>)}
          <option value="none">{t("sources.noDetailsYet")}</option>
        </select>
        <label htmlFor={`${id}-state`}>{t("sources.state")}</label>
        <select id={`${id}-state`} value={q.state} onChange={(e) => set("state", e.target.value as SourceQuery["state"])}>
          <option value="">{t("sources.any")}</option><option value="read">{t("sources.read")}</option><option value="reading">{t("sources.beingRead")}</option><option value="failed">{t("sources.couldNotBeRead")}</option>
        </select>
        <label htmlFor={`${id}-ev`}>{t("sources.evidence")}</label>
        <select id={`${id}-ev`} value={q.evidence} onChange={(e) => set("evidence", e.target.value as SourceQuery["evidence"])}>
          <option value="">{t("sources.any")}</option><option value="with">{t("sources.hasEvidence")}</option><option value="without">{t("sources.noEvidenceYet")}</option>
        </select>
        <label htmlFor={`${id}-ver`}>{t("sources.details")}</label>
        <select id={`${id}-ver`} value={q.verified} onChange={(e) => set("verified", e.target.value as SourceQuery["verified"])}>
          <option value="">{t("sources.any")}</option><option value="yes">{t("sources.allVerified")}</option><option value="no">{t("sources.notAllVerified")}</option>
        </select>
        <label htmlFor={`${id}-sort`}>{t("sources.sort")}</label>
        <select id={`${id}-sort`} value={q.sort} onChange={(e) => set("sort", e.target.value as SortBy)}>
          <option value="added">{t("sources.dateAdded")}</option><option value="name">{t("sources.name")}</option><option value="read">{t("sources.lastRead")}</option>
          {citedKnown ? <option value="cited">{t("sources.mostCited")}</option> : null}
        </select>
      </div>
      <p className="fo-muted fo-srcfilter-count" role="status" aria-live="polite">
        {active ? t("sources.ofFiles", { shown, total }) : t("sources.files", { total })}
        {active ? <> · <button className="fo-quiet" onClick={() => onChange({ ...NO_QUERY, sort: q.sort })}>{t("sources.clearFilters")}</button></> : null}
      </p>
    </div>
  );
}

/** The facts the filter reads, loaded only once the list is long enough to need it. */
export function useSourceFacts(
  research: ResearchApi | null | undefined, provenance: ProvenanceApi | null | undefined, citations: CitationsApi | null | undefined,
  openId: string | null, pulse: number, enabled: boolean, evidence: EvidenceView[],
): SourceFacts | null {
  const [f, setF] = useState<Omit<SourceFacts, "evidence"> | null>(null);
  useEffect(() => {
    if (!enabled || !research || !openId) { setF(null); return; }
    let live = true;
    const tx = setTimeout(() => void (async () => {
      const sources = await research.sources().catch(() => [] as SourceView[]);
      const lastRead = new Map<string, number>();
      if (provenance) {
        // The record's "source opened" events, newest last; a few pages at most.
        let after = 0;
        for (let page = 0; page < 10; page += 1) {
          const tl = await provenance.timeline(after, 1000).catch(() => null);
          if (!tl) break;
          for (const { entry } of tl.entries) {
            const id = (entry.payload as { asset_id?: string } | null)?.asset_id;
            if (entry.event_type === "research.source_opened" && id) lastRead.set(id, entry.at);
            after = Math.max(after, entry.seq);
          }
          if (!tl.truncated) break;
        }
      }
      let cited: Map<string, number> | undefined;
      if (citations) {
        const check = await citations.check("apa7").catch(() => null);
        if (check) {
          cited = new Map();
          for (const u of check.units) if (u.source_id) cited.set(u.source_id, (cited.get(u.source_id) ?? 0) + 1);
        }
      }
      if (live) setF({ sources, lastRead, cited });
    })(), 150);
    return () => { live = false; clearTimeout(tx); };
  }, [research, provenance, citations, openId, pulse, enabled]);
  return useMemo(() => (f ? { ...f, evidence } : null), [f, evidence]);
}
