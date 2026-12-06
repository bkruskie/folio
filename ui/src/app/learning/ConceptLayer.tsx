// Keeps the shared concept list current (for the source viewer's marks, the paper's concept
// layer and the assistant), marks the selected term as a concept in one step (Ctrl+Alt+K, or
// ⌘+Option+K), and shows briefly what was marked with a way to write its definition. Mounted once
// in App beside the concept dialog; it draws only that short notice.
import { useEffect } from "react";
import { Lightbulb } from "lucide-react";
import type { LearningApi } from "../../data/learning.ts";
import { clearConceptNotice, markPickedNow, openConcept, setConceptStore, setConcepts, setOpenInsights, useConceptStore } from "./conceptStore.ts";
import { t, useT } from "../../i18n/index.ts";

export const MARK_KEYS = "Ctrl+Alt+K";

export function ConceptLayer({ api, projectId, onOpenInsights }: { api: LearningApi; projectId: string; onOpenInsights: () => void }) {
  const t = useT();
  useEffect(() => {
    setConceptStore(api, projectId);
    let live = true;
    const load = () => api.view().then((v) => { if (live) setConcepts(v.concepts); }, () => {});
    void load();
    const stop = api.watch(() => void load());
    return () => { live = false; stop(); setConceptStore(null, null); };
  }, [api, projectId]);
  useEffect(() => { setOpenInsights(onOpenInsights); return () => setOpenInsights(null); }, [onOpenInsights]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.altKey && !e.shiftKey && (e.key.toLowerCase() === "k" || e.code === "KeyK")) {
        e.preventDefault();
        void markPickedNow();
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);
  const { notice } = useConceptStore();
  if (!notice) return null;
  // Read already by the app's live region; this is the visible copy.
  return (
    <div className="fo-concept-toast" aria-hidden="false">
      <Lightbulb size={16} aria-hidden="true" />
      <span>{notice.text}</span>
      {notice.id ? <button className="fo-quiet" onClick={() => { openConcept(notice.id!); clearConceptNotice(); }}>{t("learning.openTheConcept")}</button> : null}
      <button className="fo-quiet" aria-label={t("learning.closeThisNotice")} onClick={clearConceptNotice}>{t("learning.close")}</button>
    </div>
  );
}
