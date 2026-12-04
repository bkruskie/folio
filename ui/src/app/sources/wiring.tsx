// Where the Source Manager and the style-change preview meet the window (ADR-0066): the hooks
// the ribbon calls (`openSourceManager()`, `requestStyleChange()`), the commands for the ribbon's
// launchers and the palette, and the two windows themselves.
import { useEffect, useState } from "react";
import { ArrowLeftRight } from "lucide-react";
import type { CitationStyle } from "../../contracts/CitationStyle";
import type { DocumentStyle } from "../../contracts/DocumentStyle";
import type { SourceView } from "../../contracts/SourceView";
import type { SourceUsePlace } from "../../contracts/SourceUsePlace";
import type { ResearchApi } from "../../data/research.ts";
import { sourceMgrApi } from "../../data/sourcemgr.ts";
import { newId } from "../../data/ids.ts";
import { t, useT } from "../../i18n/index.ts";
import type { Command } from "../commands.ts";
import { paperSnapshot, setSourceManager, setStyleChangeHook, usePaperChrome } from "../chrome/paperBridge.ts";
import { scrollToSegment } from "../Maps.tsx";
import { SourceManager } from "./SourceManager.tsx";
import { StyleChangeDialog } from "./StyleChangeDialog.tsx";

let openStyle: ((s: DocumentStyle | null) => void) | null = null;

/** Commands: the style-change preview (References › Citations ↘). The manager's own command is the
 *  window's `source-manager`. */
export function sourceCommands({ needProject, review }: { needProject: string | undefined; review: boolean }): Command[] {
  const paper = paperSnapshot();
  return [{
    id: "style-change", group: t("app.goTo"), label: t("stylechg.command"), icon: ArrowLeftRight, keywords: t("stylechg.keywords"), edits: true,
    unavailable: needProject ?? (!sourceMgrApi() ? t("app.notAvailableHere") : !paper ? t("stylechg.openPaperFirst") : review ? t("app.notAvailableHere") : undefined),
    run: () => openStyle?.(null),
  }];
}

export function SourceTools({ projectId, research, review, style, onRead, onDetails, onImport, fallback }: {
  projectId: string | null; research: ResearchApi | null; review: boolean; style?: CitationStyle | undefined;
  onRead: (assetId: string) => void; onDetails: (assetId: string) => void; onImport?: (() => void) | undefined;
  /** What Research › Sources opens where the manager is not available (the sources panel). */
  fallback: () => void;
}) {
  useT();
  const api = sourceMgrApi();
  const paper = usePaperChrome();
  const [manager, setManager] = useState(false);
  const [styleTo, setStyleTo] = useState<DocumentStyle | null | undefined>(undefined);
  const [sources, setSources] = useState<SourceView[]>([]);
  useEffect(() => {
    setSourceManager(() => { if (api && projectId) setManager(true); else fallback(); });
    return () => setSourceManager(null);
  });
  useEffect(() => {
    openStyle = (s) => { if (paperSnapshot()) setStyleTo(s ?? paperSnapshot()!.settings.style); };
    if (!api || review) { setStyleChangeHook(null); return () => { openStyle = null; }; }
    setStyleChangeHook((next) => { if (!paperSnapshot()) return false; setStyleTo(next); return true; });
    return () => { setStyleChangeHook(null); openStyle = null; };
  }, [api, review]);
  useEffect(() => { if (!projectId) { setManager(false); setStyleTo(undefined); } }, [projectId]);
  useEffect(() => { if (styleTo !== undefined && research) research.sources().then(setSources, () => setSources([])); }, [styleTo, research]);
  if (!api || !projectId) return null;
  const cite = paper && !paper.readOnly ? (sourceId: string) => {
    paper.editor.chain().focus().insertContent({ type: "citation", attrs: { citationId: newId("cit"), claimId: null, evidenceIds: [], sourceIds: [sourceId], locator: null } }).run();
    setManager(false);
  } : undefined;
  const goTo = (u: SourceUsePlace) => { setManager(false); scrollToSegment(u.segment_id); };
  return (
    <>
      {manager ? <SourceManager api={api} research={research} projectId={projectId} style={style} readOnly={review} onClose={() => setManager(false)}
        onRead={(a) => { setManager(false); onRead(a); }} onDetails={(a) => { setManager(false); onDetails(a); }} onCite={cite} onGoTo={goTo}
        onImport={onImport} rewritePaper={paper?.rewrite ? (run) => paper.rewrite!(() => run()) : undefined} /> : null}
      {styleTo !== undefined && styleTo !== null && paper ? <StyleChangeDialog api={api} projectId={projectId} paper={paper} initial={styleTo} sources={sources}
        onClose={() => setStyleTo(undefined)} onGoTo={(seg) => { setStyleTo(undefined); scrollToSegment(seg); }} /> : null}
    </>
  );
}
