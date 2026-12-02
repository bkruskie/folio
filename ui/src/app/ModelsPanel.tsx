// Which local model does which job. Runtimes are reached on this computer only (127.0.0.1);
// the core refuses any other address. Nothing here reaches the internet.
import { useEffect, useState } from "react";
import type { BackendKind } from "../contracts/BackendKind";
import type { ModelRoles } from "../contracts/ModelRoles";
import type { RoleModel } from "../contracts/RoleModel";
import type { ModelListing } from "../contracts/ModelListing";
import { BACKEND_WORD, type AssistantApi, type Connection } from "../data/assistant.ts";
import { RoleTest } from "./RoleTest.tsx";
import { ModelDoctor } from "./ModelDoctor.tsx";
import { failureText } from "../data/transport.ts";

const ROLES: { key: keyof ModelRoles; label: string }[] = [
  { key: "writing", label: "Writing and research" },
  { key: "reasoning", label: "Reasoning" },
  { key: "vision", label: "Vision (Glass Screen)" },
  { key: "embeddings", label: "Embeddings" },
];
const EMPTY: ModelRoles = { writing: null, reasoning: null, vision: null, embeddings: null };
type Local = Exclude<BackendKind, "built_in">;

export function ModelsPanel({ api, onClose }: { api: AssistantApi; onClose: () => void }) {
  const [roles, setRoles] = useState<ModelRoles>(EMPTY);
  const [revision, setRevision] = useState<number | null>(null);
  const [found, setFound] = useState<Partial<Record<Local, Connection>>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [registered, setRegistered] = useState<ModelListing[]>([]);
  const [changed, setChanged] = useState(false);

  useEffect(() => {
    api.roles().then((v) => { setRoles(v.roles); setRevision(v.revision); }).catch((e) => setProblem(failureText(e)));
    api.models().then(setRegistered).catch(() => setRegistered([]));
    // A model added here (or dropped on the window) appears without reopening the panel.
    const watching = api.watch(() => { api.models().then(setRegistered).catch(() => {}); });
    const refused = api.onModelRefused?.((e) => setProblem(e.summary));
    return () => { watching(); refused?.(); };
  }, [api]);

  const test = async (b: Local) => {
    setProblem(null);
    try { setFound((f) => ({ ...f, [b]: undefined })); const c = await api.test(b); setFound((f) => ({ ...f, [b]: c })); }
    catch (e) { setProblem(failureText(e)); }
  };
  const set = (key: keyof ModelRoles, r: RoleModel | null) => { setSaved(false); setChanged(true); setRoles((x) => ({ ...x, [key]: r })); };
  const save = async () => {
    if (revision == null) return;
    setProblem(null);
    try { const v = await api.setRoles(roles, revision); setRoles(v.roles); setRevision(v.revision); setSaved(true); setChanged(false); }
    catch (e) { setProblem(failureText(e)); }
  };

  return (
    <section className="fo-assist" aria-label="Models">
      <div className="fo-assist-head">
        <span className="fo-label">Models</span>
        <button className="fo-link" onClick={onClose}>Back to the assistant</button>
      </div>
      <p className="fo-muted">Folio uses models on this computer only: its own runtime, or Ollama and LM Studio running here.</p>
      {problem ? <div className="fo-assist-problem" role="alert">{problem}</div> : null}

      <div className="fo-label">Connections</div>
      {(["ollama", "lm_studio"] as Local[]).map((b) => {
        const c = found[b];
        return (
          <div key={b} className="fo-conn">
            <span>{BACKEND_WORD[b]}</span>
            <span className="fo-grow" />
            {c ? <span className="fo-tag" data-tone={c.reachable ? "ok" : "warn"}>{c.reachable ? `${c.models.length} ${c.models.length === 1 ? "model" : "models"} on port ${c.port}` : `Not reachable on port ${c.port}`}</span> : null}
            <button className="fo-secondary" onClick={() => void test(b)}>Test connection</button>
          </div>
        );
      })}

      {api.addModel ? (
        <div className="fo-conn">
          <span>Model files (GGUF) for Folio's own runtime</span>
          <span className="fo-grow" />
          <button className="fo-secondary" onClick={() => { setProblem(null); api.addModel!().catch((e) => setProblem(failureText(e))); }}>Add a model…</button>
        </div>
      ) : null}
      <ModelDoctor api={api} models={registered} />

      <div className="fo-label">Roles</div>
      {ROLES.map(({ key, label }) => {
        const r = roles[key];
        const id = `fo-role-${key}`;
        const offered = r && r.backend !== "built_in" ? found[r.backend]?.models ?? [] : [];
        return (
          <fieldset key={key} className="fo-role">
            <legend>{label}</legend>
            <label htmlFor={id} className="fo-sr">{label}: runtime</label>
            <select id={id} value={r?.backend ?? ""} onChange={(e) => {
              const b = e.target.value as BackendKind | "";
              set(key, b ? { backend: b, model: r?.model ?? "", port: null } : null);
            }}>
              <option value="">Not assigned</option>
              <option value="built_in">{BACKEND_WORD.built_in}: the loaded model</option>
              <option value="ollama">{BACKEND_WORD.ollama}</option>
              <option value="lm_studio">{BACKEND_WORD.lm_studio}</option>
            </select>
            {r && r.backend !== "built_in" ? (
              <>
                <label htmlFor={`${id}-model`} className="fo-muted">Model name</label>
                <input id={`${id}-model`} list={`${id}-list`} value={r.model} maxLength={300}
                  onChange={(e) => set(key, { ...r, model: e.target.value })} />
                <datalist id={`${id}-list`}>{offered.map((m) => <option key={m} value={m} />)}</datalist>
              </>
            ) : null}
            {r && r.backend === "built_in" && key === "embeddings" ? (
              <>
                <label htmlFor={`${id}-file`} className="fo-muted">Embedding model (Folio runs it beside the loaded model)</label>
                <select id={`${id}-file`} value={r.model} onChange={(e) => set(key, { ...r, model: e.target.value })}>
                  <option value="">Choose a registered model…</option>
                  {registered.map((m) => <option key={m.model.id} value={m.model.id}>{m.model.name}</option>)}
                </select>
              </>
            ) : null}
            {key === "embeddings" && !r ? <span className="fo-muted">Not assigned: the assistant chooses passages by word matching only.</span> : null}
            <RoleTest api={api} role={key} dirty={changed} />
          </fieldset>
        );
      })}
      <div className="fo-composer-row">
        <span className="fo-grow" />
        {saved ? <span className="fo-muted" role="status">Saved</span> : null}
        <button className="fo-primary" disabled={revision == null || Object.entries(roles).some(([k, r]) => r && (r.backend !== "built_in" || k === "embeddings") && !r.model.trim())} onClick={() => void save()}>
          Save roles
        </button>
      </div>
    </section>
  );
}
