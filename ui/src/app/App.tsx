// Folio's workspace: projects on the left, the source you are reading in the middle, the evidence
// you have taken from your sources on the right. Everything shown comes from the core; in a
// plain browser there is no core and the window says so instead of inventing anything.
import { useCallback, useEffect, useState } from "react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { ProjectsApi } from "../data/projects.ts";
import { placeOf, type ResearchApi } from "../data/research.ts";
import type { ClaimView } from "../contracts/ClaimView";
import type { SourcesApi } from "../data/sources.ts";
import type { ProvenanceApi } from "../data/provenance.ts";
import { Insights, RecordingControl, useHeartbeat } from "./Insights.tsx";
import { failureText } from "../data/transport.ts";
import type { CaptureApi } from "../data/capture.ts";
import { CaptureBadge, CaptureControl } from "./CaptureControl.tsx";
import type { PackagesApi } from "../data/packages.ts";
import { ProjectActions } from "./ProjectActions.tsx";
import { OfflineIndicator } from "./OfflineIndicator.tsx";
import type { DocumentsApi } from "../data/documents.ts";
import type { WritingApi } from "../data/writing.ts";
import { Paper } from "./paper/Paper.tsx";
import { ProjectDetailsDialog } from "./ProjectDetails.tsx";
import type { CitationsApi } from "../data/citations.ts";
import { CitationCheck } from "./CitationCheck.tsx";
import { Originality } from "./Originality.tsx";
import type { OriginalityApi } from "../data/originality.ts";
import type { AssistantApi } from "../data/assistant.ts";
import { AssistantPanel } from "./AssistantPanel.tsx";
import type { VisionApi } from "../data/vision.ts";
import { GlassScreen, isVisual } from "./GlassScreen.tsx";
import type { MapsApi } from "../data/maps.ts";
import { Maps, scrollToPassage, scrollToSegment } from "./Maps.tsx";
import { PanelHandle, WritingModeToggle } from "./WorkspaceLayout.tsx";
import { AppearanceMenu } from "./AppearanceMenu.tsx";
import type { AnnotationsApi } from "../data/annotations.ts";
import { SourceViewer } from "./SourceViewer.tsx";
import { ClaimsPanel } from "./ClaimsPanel.tsx";
import { SourceDetails, citationStyleOf } from "./SourceDetails.tsx";
import type { CitationStyle } from "../contracts/CitationStyle";
import { ReferencePanel } from "./reference/ReferencePanel.tsx";
import { onLookup, referenceApi } from "../data/reference.ts";
import "./app.css";

export interface AppProps {
  projects?: ProjectsApi;
  sources?: SourcesApi | null;
  research?: ResearchApi | null;
  provenance?: ProvenanceApi | null;
  /** Folio Capture's switch and pairing (desktop only). */
  capture?: CaptureApi | null;
  /** Project files, backups and the network indicator (ADR-0030). */
  packages?: PackagesApi | null;
  documents?: DocumentsApi | null;
  /** The six-step citation check and reference lists. */
  citations?: CitationsApi | null;
  originality?: OriginalityApi | null;
  assistant?: AssistantApi | null;
  /** Glass Screen: pictures, PDF pages and figures. */
  vision?: VisionApi | null;
  /** Research maps: evidence, argument, source maps and the contribution timeline. */
  maps?: MapsApi | null;
  /** Source viewer: highlights and notes in a source. */
  annotations?: AnnotationsApi | null;
  /** Folio's writing check (desktop). */
  writing?: WritingApi | null | undefined;
  /** Why there is no core (browser preview). */
  unavailable?: string;
}

const KIND_WORD: Record<EvidenceKind, string> = {
  quote: "Quote", paraphrase: "Paraphrase", statistic: "Statistic", figure: "Figure", observation: "Your observation",
};

export function App({ projects, sources, research, provenance, capture, packages, documents, citations, originality, assistant, vision, maps, annotations, writing, unavailable }: AppProps) {
  const [centerTab, setCenterTab] = useState<"paper" | "source">("paper");
  const [rightTab, setRightTab] = useState<"evidence" | "assistant" | "reference">("evidence");
  useEffect(() => onLookup(() => setRightTab("reference")), []);
  const [list, setList] = useState<ProjectSummary[]>([]);
  const [openId, setOpenId] = useState<string | null>(null);
  const [assets, setAssets] = useState<AssetSummary[]>([]);
  const [reading, setReading] = useState<AssetText | null>(null);
  const [evidence, setEvidence] = useState<EvidenceView[]>([]);
  const [claims, setClaims] = useState<ClaimView[]>([]);
  const [record, setRecord] = useState<{ events: number; broken_at: number | null } | null>(null);
  const [newName, setNewName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [insights, setInsights] = useState(false);
  const [citeView, setCiteView] = useState(false);
  const [mapsView, setMapsView] = useState(false);
  const [origView, setOrigView] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [sourceDetails, setSourceDetails] = useState<string | null>(null);
  const [projectStyle, setProjectStyle] = useState<CitationStyle | undefined>(undefined);

  const fail = useCallback((e: unknown) => setProblem(failureText(e)), []);
  const open = list.find((p) => p.id === openId) ?? null;
  useHeartbeat(provenance, openId);

  const loadProjects = useCallback(async () => {
    if (!projects) return;
    try {
      setList(await projects.list());
      setOpenId(await projects.current());
    } catch (e) { fail(e); }
  }, [projects, fail]);

  const loadProject = useCallback(async () => {
    if (!sources || !research || !openId) return;
    try {
      const [a, ev, cl, rec] = await Promise.all([sources.list(), research.evidence(), research.claims(), research.verifyRecord()]);
      setAssets(a);
      setEvidence(ev);
      setClaims(cl);
      setRecord(rec);
    } catch (e) { fail(e); }
  }, [sources, research, openId, fail]);

  useEffect(() => { void loadProjects(); }, [loadProjects]);
  useEffect(() => {
    if (!openId) { setAssets([]); setEvidence([]); setClaims([]); setReading(null); setRecord(null); return; }
    void loadProject();
  }, [openId, loadProject]);
  useEffect(() => {
    if (!projects) return;
    const stop = projects.watch(() => void loadProjects());
    return () => stop();
  }, [projects, loadProjects]);
  useEffect(() => {
    if (!sources || !research) return;
    const a = sources.watch(() => void loadProject());
    const b = research.watch(() => void loadProject());
    return () => { a(); b(); };
  }, [sources, research, loadProject]);
  useEffect(() => {
    // The paper, the assistant and Glass Screen add to the record too: refresh its count.
    if (!research || !openId) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stop = research.watchRecord(() => {
      clearTimeout(timer);
      timer = setTimeout(() => { research.verifyRecord().then(setRecord, () => {}); }, 150);
    });
    return () => { clearTimeout(timer); stop(); };
  }, [research, openId]);

  const create = async () => {
    if (!projects || !newName.trim()) return;
    try {
      const p = await projects.create(newName.trim());
      setNewName("");
      await projects.open(p.id);
      await loadProjects();
    } catch (e) { fail(e); }
  };
  const openProject = async (id: string) => {
    if (!projects) return;
    try { await projects.open(id); setReading(null); await loadProjects(); } catch (e) { fail(e); }
  };
  const close = async () => {
    if (!projects) return;
    try { await projects.close(); setReading(null); await loadProjects(); } catch (e) { fail(e); }
  };
  const read = async (a: AssetSummary) => {
    if (!sources) return;
    setCenterTab("source");
    try {
      setReading(await sources.text(a.id));
      setInsights(false);
      if (provenance && openId) void provenance.research(openId, { type: "source_opened", asset_id: a.id }).catch(() => {});
    } catch (e) { fail(e); }
  };
  if (unavailable || !projects) {
    return (
      <div className="shell fo-app">
        <TopBar project={null} />
        <main className="fo-empty"><p>{unavailable ?? "The Folio core is not connected."} Nothing here is invented, so there is nothing to show.</p></main>
      </div>
    );
  }

  return (
    <div className="shell fo-app">
      <TopBar project={open} capture={capture} packages={packages} onImport={open && sources?.importDialog ? () => void sources.importDialog!().catch(fail) : undefined} />
      {problem ? <div className="fo-banner" role="alert">{problem} <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></div> : null}
      {notice ? <div className="fo-banner fo-banner--ok" role="status">{notice} <button className="fo-link" onClick={() => setNotice(null)}>Dismiss</button></div> : null}
      <div className="fo-body">
        <nav className="fo-left" aria-label="Project">
          {open ? (
            <>
              <div className="fo-project-head">
                <div className="fo-project-title">{open.name}</div>
                <button className="fo-link" onClick={() => void close()}>All projects</button>
                {provenance ? <> · <button className="fo-link" aria-pressed={insights} onClick={() => { setInsights((v) => !v); setMapsView(false); }}>Project insights</button></> : null}
                {maps ? <> · <button className="fo-link" aria-pressed={mapsView} onClick={() => { setMapsView((v) => !v); setInsights(false); setCiteView(false); }}>Maps</button></> : null}
                {citations ? <> · <button className="fo-link" aria-pressed={citeView} onClick={() => { setCiteView((v) => !v); setInsights(false); setMapsView(false); }}>Citation check</button></> : null}
                {originality ? <> · <button className="fo-link" aria-pressed={origView} onClick={() => { setOrigView((v) => !v); setCiteView(false); setInsights(false); setMapsView(false); }}>Originality</button></> : null}
                {documents ? <> · <button className="fo-link" onClick={() => setDetailsOpen(true)}>Project details</button></> : null}
                {documents && detailsOpen ? <ProjectDetailsDialog api={documents} projectId={open.id} onClose={() => setDetailsOpen(false)} /> : null}
              </div>
              <div className="fo-label">Sources</div>
              {assets.length === 0 ? <p className="fo-muted">No files yet. Import a PDF, Word export, text, Markdown or JSON file.</p> : null}
              <ul className="fo-list">
                {assets.map((a) => (
                  <li key={a.id}>
                    <button className="fo-nav" aria-current={reading?.asset.id === a.id ? "true" : undefined} onClick={() => void read(a)}>
                      <span id={`fo-asset-${a.id}`}>{a.name}</span>
                      <span className="fo-muted">{stateWord(a)}</span>
                    </button>
                    {research ? <button className="fo-link fo-nav-details" aria-describedby={`fo-asset-${a.id}`} aria-pressed={sourceDetails === a.id}
                      onClick={() => { setSourceDetails(sourceDetails === a.id ? null : a.id); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); if (reading?.asset.id !== a.id || centerTab !== "source") void read(a); }}>Source details</button> : null}
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <>
              <div className="fo-label">Projects</div>
              <ul className="fo-list">
                {list.filter((p) => p.status === "active").map((p) => (
                  <li key={p.id}><button className="fo-nav" onClick={() => void openProject(p.id)}>{p.name}</button></li>
                ))}
              </ul>
              <form className="fo-new" onSubmit={(e) => { e.preventDefault(); void create(); }}>
                <label htmlFor="fo-new-name" className="fo-label">New project</label>
                <input id="fo-new-name" value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="Title of your paper" maxLength={200} />
                <button type="submit" className="fo-primary" disabled={!newName.trim()}>Create</button>
              </form>
              {packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null}
            </>
          )}
          {capture ? <CaptureControl api={capture} /> : null}
        </nav>
        <PanelHandle side="left" />

        <main className="fo-center">
          {open && documents && !(insights && provenance) && !(citeView && citations) && !(mapsView && maps) && !(origView && originality) ? (
            <div className="fo-center-tabs" role="tablist" aria-label="Workspace">
              <button role="tab" aria-selected={centerTab === "paper"} onClick={() => setCenterTab("paper")}>Paper</button>
              <button role="tab" aria-selected={centerTab === "source"} onClick={() => setCenterTab("source")}>Source</button>
            </div>
          ) : null}
          {open && mapsView && maps ? <Maps api={maps} projectId={open.id} onClose={() => setMapsView(false)}
              onOpenClaim={(id) => { setRightTab("evidence"); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setMapsView(false); void read(a).then(() => scrollToPassage(at)); } }}
              onOpenSection={(_doc, segment) => { setMapsView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenAssistant={assistant ? () => setRightTab("assistant") : undefined} />
            : open && origView && originality ? <Originality api={originality} projectId={open.id} onClose={() => setOrigView(false)}
              paperBody={documents ? async (id) => (await documents.get(id)).body : undefined}
              onOpenSection={(segment) => { setOrigView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setOrigView(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : open && citeView && citations ? <CitationCheck api={citations} projectId={open.id} projectName={open.name} onClose={() => setCiteView(false)} />
            : open && insights && provenance ? <Insights api={provenance} projectId={open.id} onClose={() => setInsights(false)} writing={writing} />
            : !open ? <div className="fo-empty"><p>Open a project or start a new one. Each project keeps its own sources, evidence and record.</p></div>
            : documents && centerTab === "paper" ? <Paper api={documents} projectId={open.id} evidence={evidence} claims={claims} onProblem={fail} writing={writing}
                references={citations ? (s) => citations.references(s === "chicago17" ? "chicago17_author_date" : s, true) : undefined} />
            : !reading ? <div className="fo-empty"><p>Choose a source to read it. Select a passage to save it as evidence, with its exact place.</p></div>
            : <>
              {research && sourceDetails === reading.asset.id ? <SourceDetails api={research} projectId={open.id} asset={reading.asset} style={projectStyle}
                onClose={() => setSourceDetails(null)} onProblem={fail} /> : null}
              {vision && open && isVisual(reading.asset.media_type) ? <GlassScreen api={vision} projectId={open.id} asset={reading.asset} onNotice={setNotice} /> : null}
              {sources ? <SourceViewer projectId={open.id} reading={reading} assets={assets} sources={sources} research={research}
                provenance={provenance} annotations={annotations} vision={vision} onNotice={setNotice} onProblem={fail} onSaved={() => void loadProject()} /> : null}
            </>}
        </main>

        {open ? <PanelHandle side="right" /> : null}
        {open ? (
          <aside className="fo-right" aria-label={rightTab === "assistant" ? "Assistant panel" : rightTab === "reference" ? "Reference" : "Evidence"}>
            {assistant || referenceApi() ? (
              <div role="tablist" aria-label="Right panel" className="fo-right-tabs">
                <button role="tab" aria-selected={rightTab === "evidence"} onClick={() => setRightTab("evidence")}>Evidence</button>
                {assistant ? <button role="tab" aria-selected={rightTab === "assistant"} onClick={() => setRightTab("assistant")}>Assistant</button> : null}
                {referenceApi() ? <button role="tab" aria-selected={rightTab === "reference"} onClick={() => setRightTab("reference")}>Reference</button> : null}
              </div>
            ) : null}
            {rightTab === "reference" && referenceApi() ? <ReferencePanel api={referenceApi()!} projectId={openId} />
            : assistant && rightTab === "assistant" && openId ? (
              <AssistantPanel api={assistant} projectId={openId} assets={assets} onOpenSource={(id) => { const a = assets.find((x) => x.id === id); if (a) void read(a); }} />
            ) : <>
            <div className="fo-label">Evidence</div>
            {evidence.length === 0 ? <p className="fo-muted">Nothing saved yet.</p> : null}
            <ul className="fo-evidence">
              {evidence.map((e) => (
                <li key={e.id} className="fo-ev" data-state={e.state}>
                  <div className="fo-ev-words" data-folio-source={`evidence:${e.id}`}>{e.kind === "observation" ? e.text : `“${e.text}”`}</div>
                  <div className="fo-ev-meta">
                    <span className="fo-tag" data-tone="info">{KIND_WORD[e.kind]}</span>
                    {e.quote_check === "found" ? <span className="fo-tag" data-tone="ok">Found word for word</span> : null}
                    {e.quote_check === "not_found" ? <span className="fo-tag" data-tone="danger">Not in the source</span> : null}
                    {e.state !== "accepted" ? <span className="fo-tag" data-tone="warn">{e.state === "proposed" ? "Waiting for you" : "Rejected"}</span> : null}
                  </div>
                  {e.kind !== "observation" ? <div className="fo-muted">{placeOf(e)}{e.author.type === "assistant" ? " · proposed by the assistant" : e.author.type === "capture" ? " · selected in your browser" : ""}</div> : null}
                </li>
              ))}
            </ul>
            <ClaimsPanel claims={claims} evidence={evidence} api={research} projectId={openId} onProblem={fail} onChanged={() => void loadProject()} onCreate={async (text, kind, ev) => {
              if (!research || !openId) return false;
              try { await research.createClaim(openId, text, kind, ev); await loadProject(); return true; } catch (e) { fail(e); return false; }
            }} />
            </>}
          </aside>
        ) : null}
      </div>
      <footer className="fo-status">
        <span>{open ? `${assets.length} sources · ${evidence.length} evidence · ${claims.length} claims` : `${list.length} projects`}</span>
        <span className="fo-grow" />
        {record ? (
          <span data-testid="record">{record.broken_at == null ? `Record intact · ${record.events} events` : `Record altered at event ${record.broken_at}`}</span>
        ) : null}
        {open && provenance ? <RecordingControl api={provenance} projectId={open.id} /> : null}
        <span>Saved on this computer</span>
      </footer>
    </div>
  );
}

function stateWord(a: AssetSummary): string {
  if (a.retention === "missing") return "Stored copy missing";
  switch (a.extraction) {
    case "extracted": return a.segments === 1 ? "1 passage" : `${a.segments} passages`;
    case "failed": return "Saved · text not read";
    case "unsupported": return "Saved · no reader yet";
    default: return "Reading…";
  }
}

function TopBar({ project, onImport, capture, packages }: { project: ProjectSummary | null; onImport?: (() => void) | undefined; capture?: CaptureApi | null | undefined; packages?: PackagesApi | null | undefined }) {
  return (
    <header className="fo-top">
      <span className="fo-wordmark">Folio</span>
      <span className="fo-muted fo-tagline">Research. Reason. Record.</span>
      <span className="fo-grow" />
      {project ? <span className="fo-muted">{project.name}</span> : null}
      {onImport ? <button className="fo-primary" onClick={onImport}>Import files</button> : null}
      {project ? <WritingModeToggle /> : null}
      <AppearanceMenu />
      <OfflineIndicator api={packages} />
      {capture ? <CaptureBadge api={capture} /> : null}
    </header>
  );
}
