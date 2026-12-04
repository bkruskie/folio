// Words typed before Folio closed (a crash, a power cut) that the last save does not have, read
// from the draft journal (ADR-0053). Offered, never applied without the student: "Recover"
// saves them as a new version with the origin "restored"; "Discard" sets them aside. Both are
// recorded.
import { History } from "lucide-react";
import type { DraftOffer } from "../../contracts/DraftOffer";
import { formatDate, t, useT } from "../../i18n/index.ts";

export function draftHeadline(o: DraftOffer): string {
  const when = formatDate(o.journaled_at, { hour: "2-digit", minute: "2-digit" });
  if (o.words_added > 0) return t("paper.recoverWords", { count: o.words_added, when });
  return t("paper.recoverPassages", { count: o.passages, when });
}

export function DraftRecovery({ offer, onRecover, onDiscard }: { offer: DraftOffer; onRecover: () => void; onDiscard: () => void }) {
  const t = useT();
  return (
    <section className="fo-oldfig fo-draft" aria-label={t("paper.unsavedWordsFromBeforeFolio")} data-draft-offer="">
      <p>
        <History size={14} aria-hidden="true" focusable="false" /> <strong>{draftHeadline(offer)}</strong>
      </p>
      <p className="fo-muted">
        {t("paper.folioKeptThemInA")}{" "}{offer.words_removed ? t("paper.theyAlsoTakeOutThe", { words_removed: offer.words_removed }) : ""}
        {t("paper.recoveringSavesThemAsA")}
      </p>
      {offer.preview ? <blockquote className="fo-draft-preview">{offer.preview}</blockquote> : null}
      <div className="fo-oldfig-actions">
        <button className="fo-primary" onClick={onRecover}>{t("paper.recover")}</button>
        <button className="fo-quiet" onClick={onDiscard}>{t("paper.discardThem")}</button>
      </div>
    </section>
  );
}
