// Review mode (use case R4): a project opened read-only, for an instructor. The core refuses
// every change and records nothing, not even the reading; this banner says so and shows the
// record check and its fingerprint, the same one the student's copy has. It also compares the
// project's data with its record and checks an earlier fingerprint (security audit 2026-12).
import { useEffect, useId, useState } from "react";
import { Eye } from "lucide-react";
import type { ResearchApi } from "../data/research.ts";
import type { RecordAnchor, RecordCheck } from "../data/transport.ts";
import type { IntegrityApi } from "../data/integrity.ts";
import { SubmittedFileCheck } from "./integrity/SubmittedFileCheck.tsx";

export function ReviewBanner({ research, integrity, onShowCheckpoints, onOpenNormally, onClose }: {
  research?: ResearchApi | null | undefined;
  /** Checkpoints and "Check a submitted file" (audit O3/O4). */
  integrity?: IntegrityApi | null | undefined;
  onShowCheckpoints?: () => void;
  onOpenNormally: () => void; onClose: () => void;
}) {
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
    <section className="fo-review" aria-label="Review mode" data-review="">
      <Eye size={16} aria-hidden="true" focusable="false" />
      <div>
        <strong>Review mode: read-only.</strong> Nothing in this project can be changed, and your reading is not added to its record.
        {rec ? (
          <span className="fo-review-record">
            {" "}Record: {rec.broken_at == null ? `intact (${rec.events} events)` : `altered at event ${rec.broken_at}`}
            {rec.fingerprint ? <> · fingerprint <code>{rec.fingerprint.slice(0, 16)}</code></> : null}
          </span>
        ) : null}
        {check ? (
          <span className="fo-review-record" role="status">
            {" "}{check.agrees ? "Project data agrees with the record." : `Project data does not agree with the record in ${check.data.problem_count} place(s): ${check.data.problems[0]?.detail ?? ""}`}
          </span>
        ) : null}
        {research?.anchorRecord ? (
          <form className="fo-review-anchor" onSubmit={(e) => { e.preventDefault(); compare(); }}>
            <label htmlFor={fieldId}>Earlier fingerprint (from a checkpoint the student handed you)</label>
            <input id={fieldId} value={earlier} spellCheck={false} autoComplete="off"
              onChange={(e) => { setEarlier(e.target.value); setAnchor(null); }} placeholder="64 characters" />
            <button className="fo-link" type="submit" disabled={!wellFormed}>Compare</button>
            {anchor && anchor.fp === fp ? (
              <span role="status">
                {anchor.a.found_at != null
                  ? `Found at event ${anchor.a.found_at} of ${anchor.a.events}: everything up to it is the record you saw then.`
                  : "Not in this record: it was changed or rebuilt before that point, or the fingerprint is from another project."}
              </span>
            ) : null}
          </form>
        ) : null}
        {integrity ? <SubmittedFileCheck api={integrity} /> : null}
        {integrity && onShowCheckpoints ? <button className="fo-link" onClick={onShowCheckpoints}>Checkpoints recorded in this project</button> : null}
      </div>
      <span className="fo-grow" />
      <button className="fo-link" onClick={onOpenNormally}>Open normally</button>
      <button className="fo-link" onClick={onClose}>Close</button>
    </section>
  );
}
