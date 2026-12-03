// Keeps the shared concept list current (for the source viewer's marks, the paper's concept
// layer and the assistant), marks the selected term as a concept in one step (Ctrl+Shift+K, or
// ⌘+Shift+K), and shows briefly what was marked with a way to write its definition. Mounted once
// in App beside the concept dialog; it draws only that short notice.
import { useEffect } from "react";
import { Lightbulb } from "lucide-react";
import type { LearningApi } from "../../data/learning.ts";
import { clearConceptNotice, markPickedNow, openConcept, setConceptStore, setConcepts, setOpenInsights, useConceptStore } from "./conceptStore.ts";

export const MARK_KEYS = "Ctrl+Shift+K";

export function ConceptLayer({ api, projectId, onOpenInsights }: { api: LearningApi; projectId: string; onOpenInsights: () => void }) {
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
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        void markPickedNow();
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);
  const { notice } = useConceptStore();
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(clearConceptNotice, 9_000);
    return () => clearTimeout(t);
  }, [notice]);
  if (!notice) return null;
  // Read already by the app's live region; this is the visible copy.
  return (
    <div className="fo-concept-toast" aria-hidden="false">
      <Lightbulb size={16} aria-hidden="true" />
      <span>{notice.text}</span>
      {notice.id ? <button className="fo-link" onClick={() => { openConcept(notice.id!); clearConceptNotice(); }}>Open the concept</button> : null}
      <button className="fo-link" aria-label="Close this notice" onClick={clearConceptNotice}>Close</button>
    </div>
  );
}
