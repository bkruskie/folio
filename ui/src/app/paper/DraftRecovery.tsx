// Words typed before Folio closed (a crash, a power cut) that the last save does not have, read
// from the draft journal (ADR-0052). Offered, never applied without the student: "Recover"
// saves them as a new version with the origin "restored"; "Discard" sets them aside. Both are
// recorded.
import { History } from "lucide-react";
import type { DraftOffer } from "../../contracts/DraftOffer";

export function draftHeadline(o: DraftOffer): string {
  const when = new Date(o.journaled_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (o.words_added > 0) return `Recover ${o.words_added} ${o.words_added === 1 ? "word" : "words"} typed before Folio closed (at ${when})`;
  return `Recover changes to ${o.passages} ${o.passages === 1 ? "passage" : "passages"} made before Folio closed (at ${when})`;
}

export function DraftRecovery({ offer, onRecover, onDiscard }: { offer: DraftOffer; onRecover: () => void; onDiscard: () => void }) {
  return (
    <section className="fo-oldfig fo-draft" aria-label="Unsaved words from before Folio closed" data-draft-offer="">
      <p>
        <History size={14} aria-hidden="true" focusable="false" /> <strong>{draftHeadline(offer)}</strong>
      </p>
      <p className="fo-muted">
        Folio kept them in a safety copy beside your project. {offer.words_removed ? `They also take out ${offer.words_removed} ${offer.words_removed === 1 ? "word" : "words"} the saved paper has. ` : ""}
        Recovering saves them as a new version, marked as restored; nothing earlier is lost either way.
      </p>
      {offer.preview ? <blockquote className="fo-draft-preview">{offer.preview}</blockquote> : null}
      <div className="fo-oldfig-actions">
        <button className="fo-primary" onClick={onRecover}>Recover</button>
        <button className="fo-link" onClick={onDiscard}>Discard them</button>
      </div>
    </section>
  );
}
