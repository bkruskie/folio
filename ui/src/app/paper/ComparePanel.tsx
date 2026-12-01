// Track changes, first slice (read-only): any two versions compared passage by passage, inline
// (words taken out struck through, words put in underlined) or side by side. The core rebuilds
// both versions exactly and compares them with the same diff it records on every save.
import { useEffect, useState } from "react";
import type { DocumentVersionSummary } from "../../contracts/DocumentVersionSummary";
import type { DocumentsApi } from "../../data/documents.ts";
import type { Comparison, PassageCompare, Piece } from "../../data/review.ts";
import { failureText } from "../../data/transport.ts";

const STATUS_WORD: Record<PassageCompare["status"], string> = {
  same: "", inserted: "Added", deleted: "Removed", changed: "Edited",
};

export function Pieces({ pieces, side }: { pieces: Piece[]; side?: "old" | "new" }) {
  return <>{pieces.map((p, i) => {
    if (p.op === "same") return <span key={i}>{p.text}</span>;
    if (p.op === "del") return side === "new" ? null : <del key={i} className="fo-del">{p.text}</del>;
    return side === "old" ? null : <ins key={i} className="fo-ins">{p.text}</ins>;
  })}</>;
}

export function ComparePanel({ api, documentId, revision }: { api: DocumentsApi; documentId: string; revision: number }) {
  const [versions, setVersions] = useState<DocumentVersionSummary[]>([]);
  const [from, setFrom] = useState<number | null>(null);
  const [to, setTo] = useState<number | null>(null);
  const [layout, setLayout] = useState<"inline" | "side">("inline");
  const [onlyChanges, setOnlyChanges] = useState(true);
  const [c, setC] = useState<Comparison | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.versions(documentId).then((v) => {
      if (!live) return;
      setVersions(v);
      setTo((t) => t ?? v[0]?.revision ?? null);
      setFrom((f) => f ?? v[1]?.revision ?? v[0]?.revision ?? null);
    }, (e) => { if (live) setError(failureText(e)); });
    return () => { live = false; };
  }, [api, documentId, revision]);

  useEffect(() => {
    if (from == null || to == null) return;
    let live = true;
    api.compare(documentId, from, to).then((x) => { if (live) { setC(x); setError(null); } }, (e) => { if (live) setError(failureText(e)); });
    return () => { live = false; };
  }, [api, documentId, from, to]);

  const pick = (label: string, value: number | null, set: (n: number) => void) => (
    <label className="fo-compare-pick">{label}
      <select value={value ?? ""} onChange={(e) => set(Number(e.target.value))}>
        {versions.map((v) => <option key={v.revision} value={v.revision}>Version {v.revision}{v.revision === revision ? " (current)" : ""}</option>)}
      </select>
    </label>
  );
  const shown = c ? c.passages.filter((p) => !onlyChanges || p.status !== "same" || p.moved) : [];
  return (
    <aside className="fo-side fo-side-wide" aria-label="Compare versions">
      <div className="fo-label">Compare versions</div>
      <div className="fo-compare-head">
        {pick("From", from, setFrom)}
        {pick("To", to, setTo)}
      </div>
      <div className="fo-compare-head" role="group" aria-label="Layout">
        <button aria-pressed={layout === "inline"} onClick={() => setLayout("inline")}>Inline</button>
        <button aria-pressed={layout === "side"} onClick={() => setLayout("side")}>Side by side</button>
        <label className="fo-compare-pick"><input type="checkbox" checked={onlyChanges} onChange={(e) => setOnlyChanges(e.target.checked)} /> Changes only</label>
      </div>
      {error ? <p className="fo-muted">{error}</p> : !c ? <p className="fo-muted">{versions.length ? "Comparing…" : "No versions yet."}</p> : <>
        <p className="fo-muted" aria-live="polite">
          {c.from === c.to ? "The same version on both sides." :
            `${c.changed} edited · ${c.inserted} added · ${c.deleted} removed · ${c.moved} moved · ${c.from_words} → ${c.to_words} words`}
        </p>
        {!shown.length ? <p className="fo-muted">No passage changed.</p> : (
          <ol className="fo-compare">
            {shown.map((p) => (
              <li key={`${p.segment_id}:${p.status}`} data-status={p.status} data-kind={p.kind}>
                <div className="fo-ev-meta">
                  {p.status !== "same" ? <span className="fo-tag" data-tone={p.status === "deleted" ? "warn" : "info"}>{STATUS_WORD[p.status]}</span> : null}
                  {p.moved ? <span className="fo-tag">Moved</span> : null}
                  {p.kind !== "paragraph" ? <span className="fo-muted">{p.kind === "heading" ? "Heading" : "Caption"}</span> : null}
                  {p.note ? <span className="fo-muted">{p.note}</span> : null}
                </div>
                {layout === "inline" ? <div className="fo-hist-text"><Pieces pieces={p.pieces} /></div> : (
                  <div className="fo-compare-sides">
                    <div className="fo-hist-text" aria-label={`Version ${c.from}`}>{p.old_text == null ? <span className="fo-muted">(not there)</span> : <Pieces pieces={p.pieces} side="old" />}</div>
                    <div className="fo-hist-text" aria-label={`Version ${c.to}`}>{p.new_text == null ? <span className="fo-muted">(removed)</span> : <Pieces pieces={p.pieces} side="new" />}</div>
                  </div>
                )}
              </li>
            ))}
          </ol>
        )}
      </>}
    </aside>
  );
}
