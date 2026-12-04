import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./tokens/tokens.css";
import { App } from "./app/App.tsx";
// The shared visual language last, so it is the one definition of buttons, fields, tabs and tags.
import "./components/system.css";
import { detectCore } from "./data/core.ts";
import { settingsFrom, type SettingsSource } from "./data/settings.ts";
import { projectsFrom, type ProjectsSource } from "./data/projects.ts";
import { sourcesFrom, type SourcesApi } from "./data/sources.ts";
import { researchFrom, type ResearchApi } from "./data/research.ts";
import { provenanceFrom, type ProvenanceApi } from "./data/provenance.ts";
import { captureFrom, type CaptureApi } from "./data/capture.ts";
import { packagesFrom, type PackagesApi } from "./data/packages.ts";
import { documentsFrom, type DocumentsApi } from "./data/documents.ts";
import { computeFrom, setComputeApi } from "./data/compute.ts";
import { citationsFrom, type CitationsApi } from "./data/citations.ts";
import { originalityFrom, type OriginalityApi } from "./data/originality.ts";
import { assistantFrom, type AssistantApi } from "./data/assistant.ts";
import { visionFrom, type VisionApi } from "./data/vision.ts";
import { mapsFrom, type MapsApi } from "./data/maps.ts";
import { learningFrom, type LearningApi } from "./data/learning.ts";
import { annotationsFrom, type AnnotationsApi } from "./data/annotations.ts";
import { writingFrom, type WritingApi } from "./data/writing.ts";
import { referenceFrom, setReference } from "./data/reference.ts";
import { peopleFrom, setPeople, type PeopleApi } from "./data/people.ts";
import { groupworkFrom, setGroupwork } from "./data/groupwork.ts";
import { integrityFrom, type IntegrityApi } from "./data/integrity.ts";
import { insightFrom, setInsight } from "./data/insight.ts";
import { searchFrom, type SearchApi } from "./data/search.ts";
import { setSourceMgr, sourceMgrFrom } from "./data/sourcemgr.ts";
import { feedbackFrom, setFeedback } from "./data/feedback.ts";
import { watchStateMotion } from "./motion/watch.ts";
import { startAppearance } from "./app/appearance.ts";
import { installCloseGuard } from "./app/closeGuard.ts";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");

// Inside the desktop window the core is reachable over IPC; in a plain browser it is not, and
// the window says so instead of pretending (browser preview).
const core = detectCore();
let settings: SettingsSource | undefined;
let projects: ProjectsSource | undefined;
let sources: SourcesApi | null = null;
let research: ResearchApi | null = null;
let provenance: ProvenanceApi | null = null;
let capture: CaptureApi | null = null;
let packages: PackagesApi | null = null;
let documents: DocumentsApi | null = null;
let citations: CitationsApi | null = null;
let originality: OriginalityApi | null = null;
let assistant: AssistantApi | null = null;
let vision: VisionApi | null = null;
let maps: MapsApi | null = null;
let annotations: AnnotationsApi | null = null;
let writing: WritingApi | null = null;
let learning: LearningApi | null = null;
let people: PeopleApi | null = null;
let integrity: IntegrityApi | null = null;
let search: SearchApi | null = null;
if (core.kind === "connected") {
  const { tauriTransport } = await import("./data/tauri.ts");
  settings = settingsFrom(tauriTransport);
  projects = projectsFrom(tauriTransport);
  sources = sourcesFrom(tauriTransport);
  research = researchFrom(tauriTransport);
  provenance = provenanceFrom(tauriTransport);
  capture = captureFrom(tauriTransport);
  packages = packagesFrom(tauriTransport);
  documents = documentsFrom(tauriTransport);
  setComputeApi(computeFrom(tauriTransport));
  citations = citationsFrom(tauriTransport);
  originality = originalityFrom(tauriTransport);
  assistant = assistantFrom(tauriTransport);
  vision = visionFrom(tauriTransport);
  maps = mapsFrom(tauriTransport);
  annotations = annotationsFrom(tauriTransport);
  writing = writingFrom(tauriTransport);
  learning = learningFrom(tauriTransport);
  setReference(referenceFrom(tauriTransport));
  people = peopleFrom(tauriTransport);
  setPeople(people);
  setGroupwork(groupworkFrom(tauriTransport));
  setFeedback(feedbackFrom(tauriTransport, true));
  integrity = integrityFrom(tauriTransport);
  setSourceMgr(sourceMgrFrom(tauriTransport));
  search = searchFrom(tauriTransport);
  setInsight(insightFrom(tauriTransport, true));
}

watchStateMotion(document.body);
// Closing or hiding the window saves the paper first (never lose the last words typed).
installCloseGuard(core.kind === "connected" ? (mayClose) => {
  void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().onCloseRequested(async (e) => {
    if (!(await mayClose())) e.preventDefault();
  })).catch(() => {});
} : undefined);
void startAppearance(settings);

createRoot(root).render(
  <StrictMode>
    {projects?.kind === "core"
      ? <App projects={projects} sources={sources} research={research} provenance={provenance} capture={capture} packages={packages} documents={documents} citations={citations} originality={originality} assistant={assistant} vision={vision} maps={maps} annotations={annotations} writing={writing} learning={learning} people={people} integrity={integrity} search={search} />
      : <App unavailable={core.kind === "unavailable" ? core.reason : "The Folio core is not connected."} />}
  </StrictMode>,
);

if (core.kind === "connected" && settings && projects) {
  const { appReady } = await import("./data/tauri.ts");
  // Show the window once React has committed the first render, so it never appears blank.
  // (Not requestAnimationFrame: a hidden window never paints, so that would wait forever.)
  await new Promise((r) => setTimeout(r, 0));
  const { smoke } = await appReady();
  if (smoke) {
    const { runSmoke } = await import("./app/smoke.ts");
    await runSmoke(settings, projects, sources);
  }
}
