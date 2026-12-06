// Review mode (use case R4): a project opened read-only, for an instructor. The core refuses
// every change and records nothing, not even the reading; this banner says so and shows the
// record check and its fingerprint, the same one the student's copy has. It also compares the
// project's data with its record and checks an earlier fingerprint (security audit 2026-12).
import { useEffect, useId, useState } from "react";
import { Eye, History, MessageSquareQuote, PlayCircle, X } from "lucide-react";
import type { ResearchApi } from "../data/research.ts";
import type { RecordAnchor, RecordCheck } from "../data/transport.ts";
import type { IntegrityApi } from "../data/integrity.ts";
import { SubmittedFileCheck } from "./integrity/SubmittedFileCheck.tsx";
import { t, useT } from "../i18n/index.ts";

export function ReviewBanner({ research, integrity, onFeedback, onShowCheckpoints, onReplay, onOpenNormally, onClose }: {
  research?: ResearchApi | null | undefined;
  /** Checkpoints and "Check a submitted file" (audit O3/O4). */
  integrity?: IntegrityApi | null | undefined;
  onShowCheckpoints?: () => void;
  /** Give feedback: the instructor's comments, rubric and questions (ADR-0070). */
  onFeedback?: (() => void) | undefined;
  /** Play the paper's history version by version (ADR-0069). */
  onReplay?: (() => void) | undefined;
  onOpenNormally: () => void; onClose: () => void;
}) {
  const t = useT();
  const [rec, setRec] = useState<{ events: number; fingerprint: string; broken_at: number | null } | null>(null);
  const [check, setCheck] = useState<RecordCheck | null>(null);
  const [earlier, setEarlier] = useState("");
  const [anchor, setAnchor] = useState<{ fp: string; a: RecordAnchor } | null>(null);
  const fieldId = useId();
  useEffect(() => {
    let live = true;
    research?.verifyRecord().then((r) => { if (live) setRec(r); }, () => {});
    research?.checkRecord?.().then((c) => { if (live) setCheck(c); }, () => {});
    return () => { live = false; };
  }, [research]);
  const fp = earlier.trim().toLowerCase();
  const wellFormed = /^[0-9a-f]{64}$/.test(fp);
  const compare = () => {
    if (!wellFormed || !research?.anchorRecord) return;
    research.anchorRecord(fp).then((a) => setAnchor({ fp, a }), () => {});
  };
  return (
    <section className="fo-review" aria-label={t("review.reviewMode")} data-review="">
      <Eye size={16} aria-hidden="true" focusable="false" />
      <div>
        <strong>{t("review.reviewModeReadOnly")}</strong>{" "}{t("review.nothingInThisProjectCan")}
        {rec ? (
          <span className="fo-review-record">
            {" "}{t("review.record")}{" "}{rec.broken_at == null ? t("review.intactEvents", { events: rec.events }) : t("review.alteredAtEvent", { broken_at: rec.broken_at })}
            {rec.fingerprint ? <>{" "}{t("review.fingerprint")}{" "}<code>{rec.fingerprint.slice(0, 16)}</code></> : null}
          </span>
        ) : null}
        {check ? (
          <span className="fo-review-record" role="status">
            {" "}{check.agrees ? t("review.projectDataAgreesWithThe") : t("review.projectDataDoesNotAgree", { problem_count: check.data.problem_count, checkDataProblems: check.data.problems[0]?.detail ?? "" })}
          </span>
        ) : null}
        {research?.anchorRecord ? (
          <form className="fo-review-anchor" onSubmit={(e) => { e.preventDefault(); compare(); }}>
            <label htmlFor={fieldId}>{t("review.earlierFingerprintFromACheckpoint")}</label>
            <input id={fieldId} value={earlier} spellCheck={false} autoComplete="off"
              onChange={(e) => { setEarlier(e.target.value); setAnchor(null); }} placeholder={t("review.64Characters")} />
            <button className="fo-secondary" type="submit" disabled={!wellFormed}>{t("review.compare")}</button>
            {anchor && anchor.fp === fp ? (
              <span role="status">
                {anchor.a.found_at != null
                  ? t("review.foundAtEventOfEverything", { found_at: anchor.a.found_at, events: anchor.a.events })
                  : t("review.notInThisRecordIt")}
              </span>
            ) : null}
          </form>
        ) : null}
        {integrity ? <SubmittedFileCheck api={integrity} /> : null}
        {integrity && onShowCheckpoints ? <button type="button" className="fo-secondary fo-review-checkpoints" onClick={onShowCheckpoints}><History size={14} aria-hidden="true" />{t("review.checkpointsRecordedInThisProject")}</button> : null}
      </div>
      <span className="fo-grow" />
      {onReplay ? <button type="button" className="fo-secondary" onClick={onReplay}><PlayCircle size={14} aria-hidden="true" />{t("replay.short")}</button> : null}
      {onFeedback ? <button type="button" className="fo-primary" onClick={onFeedback}><MessageSquareQuote size={14} aria-hidden="true" focusable="false" />{t("feedback.give")}</button> : null}
      <button type="button" className="fo-secondary" onClick={onOpenNormally}>{t("review.openNormally")}</button>
      <button type="button" className="fo-secondary" onClick={onClose}><X size={14} aria-hidden="true" />{t("review.close")}</button>
    </section>
  );
}
