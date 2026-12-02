// Review mode (use case R4): a project opened read-only, for an instructor. The core refuses
// every change and records nothing, not even the reading; this banner says so and shows the
// record check and its fingerprint, the same one the student's copy has.
import { useEffect, useState } from "react";
import { Eye } from "lucide-react";
import type { ResearchApi } from "../data/research.ts";

export function ReviewBanner({ research, onOpenNormally, onClose }: { research?: ResearchApi | null | undefined; onOpenNormally: () => void; onClose: () => void }) {
  const [rec, setRec] = useState<{ events: number; fingerprint: string; broken_at: number | null } | null>(null);
  useEffect(() => {
    let live = true;
    research?.verifyRecord().then((r) => { if (live) setRec(r); }, () => {});
    return () => { live = false; };
  }, [research]);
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
      </div>
      <span className="fo-grow" />
      <button className="fo-link" onClick={onOpenNormally}>Open normally</button>
      <button className="fo-link" onClick={onClose}>Close</button>
    </section>
  );
}
