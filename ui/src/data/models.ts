// Models and the local model server, as the core reports them (T4.6). Everything shown is what
// the core measured or recorded; nothing here guesses.
import { useCallback, useEffect, useState } from "react";
import type { ErrorEnvelope } from "../contracts/ErrorEnvelope";
import type { ModelListing } from "../contracts/ModelListing";
import type { ModelSummary } from "../contracts/ModelSummary";
import type { RuntimeStatus } from "../contracts/RuntimeStatus";
import type { TaskSummary } from "../contracts/TaskSummary";
import type { SetModelAppearance } from "../contracts/SetModelAppearance";
import type { ModelAppearance } from "../contracts/ModelAppearance";
import { makeCommand } from "./contractCheck.ts";
import { failureText, type CoreTransport, type ModelCopy } from "./transport.ts";

export interface ModelsState {
  listings: ModelListing[] | null;
  /** A model being copied into the models folder, with its progress. */
  copying: ModelCopy | null;
  status: RuntimeStatus | null;
  /** The last thing refused or failed, in words. */
  problem: string | null;
  busy: boolean;
  /** The latest benchmark task seen (queued, running with counted progress, or finished). */
  benchmarkTask: TaskSummary | null;
  benchmark(m: ModelSummary): Promise<void>;
  cancelBenchmark(): Promise<void>;
  reload(): Promise<void>;
  addModel(): Promise<void>;
  load(modelId: string, context: number): Promise<void>;
  unload(): Promise<void>;
  remove(m: ModelSummary): Promise<void>;
  dismiss(): void;
  /** Folio's models folder (null in a browser preview). */
  folder: string | null;
  /** Re-read the models folder (new GGUF files there appear in the library). */
  scan(): Promise<void>;
  openFolder(): Promise<void>;
  /** Save the edit window (returns false if it was refused; the reason is in `problem`). */
  saveAppearance(modelId: string, a: ModelAppearance, edit: SetModelAppearance): Promise<boolean>;
  resetAppearance(modelId: string, a: ModelAppearance): Promise<boolean>;
  toggleFavorite(l: ModelListing): Promise<void>;
  pickImage(modelId: string): Promise<void>;
  /** Label pictures as data URLs, by image hash. */
  images: Record<string, string>;
  /** Context chosen per model (for loading from the library, the bay or the panel). */
  contextFor(l: ModelListing): number;
  setContext(modelId: string, context: number): void;
  /** Models dropped on the window, newest last (Model Center puts a single one in the bay). */
  dropped: string[] | null;
}

/** The default context for a model: 4,096 tokens, or less if it was trained for less. */
export function defaultContext(l: ModelListing): number {
  return l.model.trained_context === null ? 4096 : Math.min(4096, l.model.trained_context);
}

export function useModels(t: CoreTransport | null): ModelsState {
  const [listings, setListings] = useState<ModelListing[] | null>(null);
  const [status, setStatus] = useState<RuntimeStatus | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [copying, setCopying] = useState<ModelCopy | null>(null);
  const [busy, setBusy] = useState(false);
  const [benchmarkTask, setTask] = useState<TaskSummary | null>(null);
  const [folder, setFolder] = useState<string | null>(null);
  const [images, setImages] = useState<Record<string, string>>({});
  const [contexts, setContexts] = useState<Record<string, number>>({});
  const [dropped, setDropped] = useState<string[] | null>(null);
  // Events and command replies can arrive in either order: keep the newest revision of a task.
  const setBenchmarkTask = useCallback((task: TaskSummary) => {
    setTask((prev) => (prev && prev.id === task.id && prev.revision >= task.revision ? prev : task));
  }, []);

  const reload = useCallback(async () => {
    if (!t) return;
    try {
      const [l, s] = await Promise.all([t.query("models.list"), t.query("runtime.status")]);
      setListings(l);
      setStatus(s);
    } catch (e) { setProblem(failureText(e)); }
  }, [t]);

  useEffect(() => {
    if (!t) return;
    void reload();
    const subs = [
      t.onRuntimeStatus?.((s) => setStatus(s)),
      t.onModelRefused?.((e: ErrorEnvelope) => setProblem(e.summary)),
      t.onModelCopy?.((c) => setCopying(c.finished ? null : c)),
      t.onModelDropped?.((d) => { setDropped(d.ids); void reload(); }),
      t.subscribe?.((d) => {
        const type = d.event.event_type;
        if (type.startsWith("model.")) void reload();
        if (type.startsWith("task.")) {
          const task = d.event.payload as TaskSummary;
          if (task.kind === "model.benchmark") setBenchmarkTask(task);
        }
      }),
    ];
    return () => subs.forEach((u) => u?.());
  }, [t, reload, setBenchmarkTask]);

  const run = useCallback(async (f: () => Promise<unknown>) => {
    setBusy(true);
    setProblem(null);
    try { await f(); } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); void reload(); }
  }, [reload]);

  // The folder, and a scan so files put there while Folio was closed appear; then again
  // whenever you come back to the window (you may have copied a model in meanwhile).
  useEffect(() => {
    if (!t) return;
    t.query("models.folder").then(setFolder, () => setFolder(null));
    let last = 0;
    const quietScan = () => {
      const now = Date.now();
      if (now - last < 2000) return;
      last = now;
      t.execute(makeCommand("models.scan", null, {})).then(() => reload(), () => {});
    };
    quietScan();
    const onVisible = () => { if (document.visibilityState === "visible") quietScan(); };
    window.addEventListener("focus", quietScan);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.removeEventListener("focus", quietScan);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [t, reload]);

  // Label pictures, fetched once per picture.
  useEffect(() => {
    if (!t || !listings) return;
    for (const l of listings) {
      const sha = l.appearance.image_sha256;
      if (sha && !(sha in images)) {
        t.query("model.label_image", { model_id: l.model.id }).then(
          (url) => { if (url) setImages((m) => ({ ...m, [sha]: url })); },
          () => {},
        );
      }
    }
  }, [t, listings, images]);

  const appearanceCmd = (type: string, id: string, a: ModelAppearance, payload: unknown) =>
    t!.execute(makeCommand(type, null, payload, { record_id: id, expected_revision: a.revision }));
  const attempt = async (f: () => Promise<unknown>): Promise<boolean> => {
    setProblem(null);
    try { await f(); return true; } catch (e) { setProblem(failureText(e)); return false; } finally { void reload(); }
  };

  return {
    listings, status, problem, busy, reload, folder, images, dropped, copying,
    scan: () => run(() => t!.execute(makeCommand("models.scan", null, {}))),
    openFolder: async () => { try { await t?.openModelsFolder?.(); } catch (e) { setProblem(failureText(e)); } },
    saveAppearance: (id, a, edit) => attempt(() => appearanceCmd("model.appearance.set", id, a, edit)),
    resetAppearance: (id, a) => attempt(() => appearanceCmd("model.appearance.reset", id, a, {})),
    toggleFavorite: async (l) => {
      const a = l.appearance;
      await attempt(() => appearanceCmd("model.appearance.set", l.model.id, a, {
        display_name: a.display_name, nickname: a.nickname, note: a.note, tags: a.tags, color: a.color, favorite: !a.favorite, remove_image: false,
      } satisfies SetModelAppearance));
    },
    pickImage: async (id) => { try { await t?.pickLabelImage?.(id); } catch (e) { setProblem(failureText(e)); } },
    contextFor: (l) => contexts[l.model.id] ?? defaultContext(l),
    setContext: (id, c) => setContexts((m) => ({ ...m, [id]: c })),
    dismiss: () => setProblem(null),
    addModel: () => run(async () => { await t?.addModelDialog?.(); }),
    load: (modelId, context) => run(async () => {
      const s = await t!.execute(makeCommand("runtime.load", null, { model_id: modelId, context })) as RuntimeStatus;
      setStatus(s);
    }),
    unload: () => run(async () => { setStatus(await t!.execute(makeCommand("runtime.unload", null, {})) as RuntimeStatus); }),
    benchmarkTask,
    benchmark: (m) => run(async () => {
      const r = await t!.execute(makeCommand("model.benchmark", null, {}, { record_id: m.id, expected_revision: m.revision })) as { task: TaskSummary };
      setBenchmarkTask(r.task);
    }),
    cancelBenchmark: () => run(async () => {
      const task = benchmarkTask;
      if (task) await t!.execute(makeCommand("task.cancel", null, {}, { record_id: task.id, expected_revision: task.revision }));
    }),
    remove: (m) => run(() => t!.execute(makeCommand("model.remove", null, {}, { record_id: m.id, expected_revision: m.revision }))),
  };
}

/** One line for the status bar. */
export function runtimeLine(s: RuntimeStatus | null, listings: ModelListing[] | null): string {
  if (!s) return "Model: unknown";
  const name = listings?.find((l) => l.model.id === s.model_id)?.model.name ?? "model";
  switch (s.state) {
    case "not_installed": return "Model: server not in this build";
    case "idle": return "Model: none loaded";
    case "loading": return `Model: loading ${name}…`;
    case "ready": return `Model: ${name} ready`;
    case "restarting": return `Model: ${name} stopped; restarting`;
    case "gave_up": return `Model: ${name} keeps stopping`;
    case "refused": return "Model: server refused to start";
  }
}
