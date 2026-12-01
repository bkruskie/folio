// Folio's workspace: projects on the left, the source you are reading in the middle, the evidence
// you have taken from your sources on the right. Everything shown comes from the core; in a
// plain browser there is no core and the window says so instead of inventing anything.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { ProjectsApi } from "../data/projects.ts";
import { CLAIM_KINDS, claimLabel, placeOf, type ResearchApi } from "../data/research.ts";
import type { ClaimKind } from "../contracts/ClaimKind";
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
import { Paper } from "./paper/Paper.tsx";
import type { CitationsApi } from "../data/citations.ts";
import { CitationCheck } from "./CitationCheck.tsx";
import type { AssistantApi } from "../data/assistant.ts";
import { AssistantPanel } from "./AssistantPanel.tsx";
import type { VisionApi } from "../data/vision.ts";
import { GlassScreen, isVisual } from "./GlassScreen.tsx";
import type { MapsApi } from "../data/maps.ts";
import { Maps, scrollToPassage, scrollToSegment } from "./Maps.tsx";
import { PanelHandle, WritingModeToggle } from "./WorkspaceLayout.tsx";
import { AppearanceMenu } from "./AppearanceMenu.tsx";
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
  assistant?: AssistantApi | null;
  /** Glass Screen: pictures, PDF pages and figures. */
  vision?: VisionApi | null;
  /** Research maps: evidence, argument, source maps and the contribution timeline. */
  maps?: MapsApi | null;
  /** Why there is no core (browser preview). */
  unavailable?: string;
}

/** A selection inside one passage, as character offsets in the source's extracted text. */
interface Picked { assetId: string; start: number; end: number; words: string }

const KIND_WORD: Record<EvidenceKind, string> = {
  quote: "Quote", paraphrase: "Paraphrase", statistic: "Statistic", figure: "Figure", observation: "Your observation",
};

export function App({ projects, sources, research, provenance, capture, packages, documents, citations, assistant, vision, maps, unavailable }: AppProps) {
  const [centerTab, setCenterTab] = useState<"paper" | "source">("paper");
  const [rightTab, setRightTab] = useState<"evidence" | "assistant">("evidence");
  const [list, setList] = useState<ProjectSummary[]>([]);
  const [openId, setOpenId] = useState<string | null>(null);
  const [assets, setAssets] = useState<AssetSummary[]>([]);
  const [reading, setReading] = useState<AssetText | null>(null);
  const [evidence, setEvidence] = useState<EvidenceView[]>([]);
  const [claims, setClaims] = useState<ClaimView[]>([]);
  const [record, setRecord] = useState<{ events: number; broken_at: number | null } | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [newName, setNewName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [insights, setInsights] = useState(false);
  const [citeView, setCiteView] = useState(false);
  const [mapsView, setMapsView] = useState(false);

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
    setPicked(null);
    setCenterTab("source");
    try {
      setReading(await sources.text(a.id));
      setInsights(false);
      if (provenance && openId) void provenance.research(openId, { type: "source_opened", asset_id: a.id }).catch(() => {});
    } catch (e) { fail(e); }
  };
  const save = async (kind: EvidenceKind) => {
    if (!research || !openId || !picked) return;
    try {
      const e = await research.capture(openId, picked.assetId, picked.start, picked.end, kind);
      setPicked(null);
      window.getSelection()?.removeAllRanges();
      setNotice(`Saved as ${KIND_WORD[e.kind].toLowerCase()}: ${placeOf(e)}.`);
      await loadProject();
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
              </div>
              <div className="fo-label">Sources</div>
              {assets.length === 0 ? <p className="fo-muted">No files yet. Import a PDF, Word export, text, Markdown or JSON file.</p> : null}
              <ul className="fo-list">
                {assets.map((a) => (
                  <li key={a.id}>
                    <button className="fo-nav" aria-current={reading?.asset.id === a.id ? "true" : undefined} onClick={() => void read(a)}>
                      <span>{a.name}</span>
                      <span className="fo-muted">{stateWord(a)}</span>
                    </button>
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
          {open && documents && !(insights && provenance) && !(citeView && citations) && !(mapsView && maps) ? (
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
            : open && citeView && citations ? <CitationCheck api={citations} projectId={open.id} projectName={open.name} onClose={() => setCiteView(false)} />
            : open && insights && provenance ? <Insights api={provenance} projectId={open.id} onClose={() => setInsights(false)} />
            : !open ? <div className="fo-empty"><p>Open a project or start a new one. Each project keeps its own sources, evidence and record.</p></div>
            : documents && centerTab === "paper" ? <Paper api={documents} projectId={open.id} evidence={evidence} claims={claims} onProblem={fail} />
            : !reading ? <div className="fo-empty"><p>Choose a source to read it. Select a passage to save it as evidence, with its exact place.</p></div>
            : <>
              {vision && open && isVisual(reading.asset.media_type) ? <GlassScreen api={vision} projectId={open.id} asset={reading.asset} onNotice={setNotice} /> : null}
              <Reader text={reading} onPick={setPicked} picked={picked} onSave={save} />
            </>}
        </main>

        {open ? <PanelHandle side="right" /> : null}
        {open ? (
          <aside className="fo-right" aria-label={rightTab === "assistant" ? "Assistant panel" : "Evidence"}>
            {assistant ? (
              <div role="tablist" aria-label="Right panel" className="fo-right-tabs">
                <button role="tab" aria-selected={rightTab === "evidence"} onClick={() => setRightTab("evidence")}>Evidence</button>
                <button role="tab" aria-selected={rightTab === "assistant"} onClick={() => setRightTab("assistant")}>Assistant</button>
              </div>
            ) : null}
            {assistant && rightTab === "assistant" && openId ? (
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
            <ClaimsPanel claims={claims} evidence={evidence} onCreate={async (text, kind, ev) => {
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

/** The source's text, passage by passage, under its page headings. Each passage is one text node
 *  whose first character is `char_start`, so a selection maps straight to positions in the
 *  original; a selection that runs across passages is not offered for saving. */
function Reader({ text, picked, onPick, onSave }: {
  text: AssetText; picked: Picked | null; onPick: (p: Picked | null) => void; onSave: (k: EvidenceKind) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const pages = useMemo(() => {
    const out: { page: number | null; segs: AssetText["segments"] }[] = [];
    for (const s of text.segments) {
      const last = out[out.length - 1];
      if (last && last.page === s.locator.page) last.segs.push(s);
      else out.push({ page: s.locator.page, segs: [s] });
    }
    return out;
  }, [text]);

  const onSelect = () => {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) { onPick(null); return; }
    const r = sel.getRangeAt(0);
    const para = (n: Node | null) => (n instanceof Element ? n : n?.parentElement)?.closest<HTMLElement>("[data-start]") ?? null;
    const a = para(r.startContainer), b = para(r.endContainer);
    if (!a || a !== b || !box.current?.contains(a)) { onPick(null); return; }
    const base = Number(a.dataset.start);
    // Offsets in a text node count UTF-16 units; the core counts characters.
    const chars = (s: string) => Array.from(s).length;
    const own = a.textContent ?? "";
    const start = base + chars(own.slice(0, r.startOffset));
    const end = base + chars(own.slice(0, r.endOffset));
    if (end <= start) { onPick(null); return; }
    onPick({ assetId: text.asset.id, start, end, words: own.slice(r.startOffset, r.endOffset) });
  };

  return (
    <div className="fo-reader">
      <div className="fo-reader-head">
        <strong>{text.asset.name}</strong>
        <span className="fo-muted">Original kept · {text.asset.sha256.slice(0, 12)}</span>
      </div>
      {picked ? (
        <div className="fo-pickbar" role="toolbar" aria-label="Save the selected passage">
          <span className="fo-muted">Save “{picked.words.length > 60 ? picked.words.slice(0, 60) + "…" : picked.words}” as</span>
          <button onClick={() => onSave("quote")}>Quote</button>
          <button onClick={() => onSave("paraphrase")}>Paraphrase</button>
          <button onClick={() => onSave("statistic")}>Statistic</button>
        </div>
      ) : null}
      <div className="fo-page" ref={box} onMouseUp={onSelect} onKeyUp={onSelect}>
        {pages.map((p, i) => (
          <section key={i} aria-label={p.page != null ? `Page ${p.page}` : "Text"}>
            {p.page != null ? <div className="fo-pageno">Page {p.page}</div> : null}
            {p.segs.map((s) => <p key={s.seq} data-start={s.locator.char_start}>{s.text}</p>)}
          </section>
        ))}
      </div>
    </div>
  );
}

/** Claims: what kind of statement each one is (the student's call), what it rests on, whether it
 *  is contested, and what it still needs. Standing is the core's, computed by stated rules. */
function ClaimsPanel({ claims, evidence, onCreate }: {
  claims: ClaimView[]; evidence: EvidenceView[];
  onCreate: (text: string, kind: ClaimKind, evidence: string[]) => Promise<boolean>;
}) {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<ClaimKind>("paraphrase");
  const [picked, setPicked] = useState<string[]>([]);
  const usable = evidence.filter((e) => e.state === "accepted");
  const words = (id: string) => evidence.find((e) => e.id === id)?.text ?? "";
  const submit = async () => {
    if (await onCreate(text.trim(), kind, picked)) { setText(""); setPicked([]); }
  };
  return (
    <section className="fo-claims" aria-label="Claims">
      <div className="fo-label">Claims</div>
      <ul className="fo-evidence">
        {claims.filter((c) => !c.withdrawn).map((c) => (
          <li key={c.id} id={`fo-claim-${c.id}`} tabIndex={-1} className="fo-ev">
            <div className="fo-ev-words">{c.text}</div>
            <div className="fo-ev-meta">
              <span className="fo-tag" data-tone="info">{claimLabel(c.kind)}</span>
              {c.kind_basis === "suggested" ? <span className="fo-tag" data-tone="warn">Kind suggested, not confirmed</span> : null}
              {c.suggested_kind ? <span className="fo-tag">Assistant suggests: {claimLabel(c.suggested_kind)}</span> : null}
              {c.kind === "quotation" && c.standing.found_word_for_word > 0 ? <span className="fo-tag" data-tone="ok">Found word for word</span> : null}
              {c.standing.contested ? <span className="fo-tag" data-tone="danger">Contested</span> : null}
              {c.standing.tentative ? <span className="fo-tag" data-tone="warn">Tentative</span> : null}
            </div>
            <div className="fo-muted">
              {c.standing.evidence === 0 ? "Rests on no evidence" : `Rests on ${c.standing.evidence} evidence from ${c.standing.sources} ${c.standing.sources === 1 ? "source" : "sources"}`}
            </div>
            {c.standing.gaps.length ? (
              <ul className="fo-gaps">{c.standing.gaps.map((g) => <li key={g}>{g}</li>)}</ul>
            ) : null}
          </li>
        ))}
      </ul>
      <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void submit(); }}>
        <label htmlFor="fo-claim-text" className="fo-label">New claim</label>
        <textarea id="fo-claim-text" value={text} onChange={(e) => setText(e.target.value)} rows={3} maxLength={4000} placeholder="What does your paper assert?" />
        <label htmlFor="fo-claim-kind" className="fo-muted">What kind of statement is it?</label>
        <select id="fo-claim-kind" value={kind} onChange={(e) => setKind(e.target.value as ClaimKind)}>
          {CLAIM_KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label} — {k.hint}</option>)}
        </select>
        {usable.length ? (
          <fieldset className="fo-rests">
            <legend className="fo-muted">It rests on</legend>
            {usable.map((e) => (
              <label key={e.id}>
                <input type="checkbox" checked={picked.includes(e.id)}
                  onChange={(ev) => setPicked((p) => ev.target.checked ? [...p, e.id] : p.filter((x) => x !== e.id))} />
                <span>{words(e.id).length > 70 ? words(e.id).slice(0, 70) + "…" : words(e.id)}</span>
              </label>
            ))}
          </fieldset>
        ) : null}
        <button type="submit" className="fo-primary" disabled={!text.trim()}>Add claim</button>
      </form>
    </section>
  );
}
