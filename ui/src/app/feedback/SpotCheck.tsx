// Citation spot-check in review mode (ADR-0069): click a citation in the paper and see exactly
// what it rests on — the evidence's words as they stand in the source, the page, whether Folio
// found them word for word, the picture for a figure — and the citation's six steps. Read-only.
import { useEffect, useId, useRef, useState } from "react";
import { FileSearch, X } from "lucide-react";
import type { CitationUnit } from "../../contracts/CitationUnit";
import type { EvidenceView } from "../../contracts/EvidenceView";
import type { SourceView } from "../../contracts/SourceView";
import { useT } from "../../i18n/index.ts";
import { StepMarks } from "../CitationCheck.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import "./feedback.css";

/** Where the spot-check reads from (the project open for review). */
export interface SpotCheckSource {
  units(): Promise<CitationUnit[]>;
  sources(): Promise<SourceView[]>;
  /** A figure's picture as a data URL. */
  picture?: ((evidenceId: string, assetId: string) => Promise<string>) | undefined;
}

export interface CitationClick { evidenceIds: string[]; sourceIds: string[]; claimId: string | null; locator: string | null; label: string }

/** The citation's attributes from its element in the paper. */
export function citationFrom(el: HTMLElement): CitationClick {
  const list = (name: string): string[] => {
    try { const v = JSON.parse(el.getAttribute(name) ?? "[]"); return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []; } catch { return []; }
  };
  return {
    evidenceIds: list("data-evidence-ids"), sourceIds: list("data-source-ids"),
    claimId: el.getAttribute("data-claim"), locator: el.getAttribute("data-locator"), label: el.textContent ?? "",
  };
}

export function SpotCheck({ at, cite, evidence, source, onClose }: {
  at: { top: number; left: number }; cite: CitationClick; evidence: EvidenceView[]; source: SpotCheckSource; onClose: () => void;
}) {
  const t = useT();
  const head = useId();
  const box = useRef<HTMLDivElement>(null);
  const [units, setUnits] = useState<CitationUnit[] | null>(null);
  const [sources, setSources] = useState<SourceView[]>([]);
  const [pictures, setPictures] = useState<Record<string, string>>({});
  const ev = cite.evidenceIds.map((id) => evidence.find((e) => e.id === id) ?? null);
  useEffect(() => {
    let live = true;
    source.units().then((u) => { if (live) setUnits(u); }, () => { if (live) setUnits([]); });
    source.sources().then((s) => { if (live) setSources(s); }, () => {});
    for (const e of ev) {
      if (e?.kind === "figure" && e.asset_id && source.picture) {
        source.picture(e.id, e.asset_id).then((url) => { if (live) setPictures((p) => ({ ...p, [e.id]: url })); }, () => {});
      }
    }
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cite, source]);
  useEffect(() => { box.current?.focus(); }, []);
  const title = (id: string | null) => sources.find((s) => s.id === id)?.fields.title ?? null;
  const whole = cite.sourceIds.filter((id) => !ev.some((e) => e?.source_id === id));
  return (
    <div className="fo-spot" role="dialog" aria-labelledby={head} tabIndex={-1} ref={box} style={{ top: at.top, left: at.left }}
      onKeyDown={(e) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); } }}>
      <header className="fo-spot-head">
        <FileSearch size={16} aria-hidden="true" focusable="false" />
        <h2 id={head}>{t("feedback.spot.title", { label: cite.label })}</h2>
        <InfoTip title={t("feedback.spot.name")} text={t("feedback.spot.info")} anchor="feedback-spot-check" />
        <button type="button" className="fo-iconbtn" aria-label={t("feedback.close")} data-tip={t("feedback.close")} onClick={onClose}><X size={14} aria-hidden="true" /></button>
      </header>
      {!ev.length && !whole.length ? <p className="fo-muted">{t("feedback.spot.nothing")}</p> : null}
      {ev.map((e, i) => {
        if (!e) return <p key={cite.evidenceIds[i]} className="fo-spot-missing">{t("feedback.spot.missing")}</p>;
        const unit = units?.find((u) => u.evidence_id === e.id) ?? null;
        return (
          <section key={e.id} className="fo-spot-ev" aria-label={t("feedback.spot.evidence")}>
            <blockquote className="fo-spot-words">{e.kind === "observation" ? e.text : `“${e.text}”`}</blockquote>
            {pictures[e.id] ? <img className="fo-spot-pic" src={pictures[e.id]} alt={t("feedback.spot.picture")} /> : null}
            <p className="fo-spot-meta">
              {title(e.source_id) ?? t("feedback.spot.noSource")}
              {e.locator?.page ? ` · ${t("feedback.spot.page", { page: e.locator.page })}` : ""}
            </p>
            <p className="fo-spot-meta">
              {e.quote_check === "found" ? t("feedback.spot.found") : e.quote_check === "not_found" ? t("feedback.spot.notFound") : t("feedback.spot.notChecked")}
              {e.state === "rejected" ? ` · ${t("feedback.spot.rejected")}` : e.state === "proposed" ? ` · ${t("feedback.spot.proposed")}` : ""}
            </p>
            {unit ? <StepMarks unit={unit} /> : units ? <p className="fo-muted">{t("feedback.spot.noSteps")}</p> : null}
          </section>
        );
      })}
      {whole.map((id) => (
        <section key={id} className="fo-spot-ev" aria-label={t("feedback.spot.evidence")}>
          <p className="fo-spot-meta">{title(id) ?? t("feedback.spot.noSource")}{cite.locator ? ` · ${cite.locator}` : ""}</p>
          <p className="fo-muted">{t("feedback.spot.wholeWork")}</p>
        </section>
      ))}
    </div>
  );
}
