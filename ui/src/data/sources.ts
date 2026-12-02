// Sources client (M3): assets, background tasks, search. The core owns all of it.
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { ErrorEnvelope } from "../contracts/ErrorEnvelope";
import type { SearchResults } from "../contracts/SearchResults";
import type { TaskSummary } from "../contracts/TaskSummary";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface SourcesApi {
  list(): Promise<AssetSummary[]>;
  /** Every type Folio imports, from the core's one list (`assets::IMPORTABLE`). */
  importTypes?(): Promise<{ label: string; extensions: string[]; media_type: string }[]>;
  text(assetId: string): Promise<AssetText>;
  tasks(): Promise<TaskSummary[]>;
  search(text: string): Promise<SearchResults>;
  /** Native file picker (desktop). Absent in a browser. */
  importDialog: (() => Promise<void>) | null;
  retryExtraction(a: AssetSummary): Promise<unknown>;
  cancelTask(t: TaskSummary): Promise<unknown>;
  retryTask(t: TaskSummary): Promise<unknown>;
  rebuildSearch(): Promise<unknown>;
  /** Called when sources or tasks may have changed (or events were missed). */
  watch(onChanged: () => void): Subscription;
  onDropHover(cb: (h: { active: boolean; count?: number }) => void): Subscription;
  onImportRefused(cb: (e: ErrorEnvelope) => void): Subscription;
}

const none = () => subscription(() => {});

export function sourcesFrom(t: CoreTransport): SourcesApi {
  const run = (type: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, null, payload, target));
  return {
    list: () => t.query("assets.list"),
    importTypes: () => t.query("import.types"),
    text: (asset_id) => t.query("asset.text", { asset_id }),
    tasks: () => t.query("tasks.list"),
    search: (text) => t.query("search.query", { text }),
    importDialog: t.importDialog ? () => t.importDialog!() : null,
    // Files belong to the open project; the core checks it again.
    retryExtraction: async (a) => {
      const project = await t.query("project.current");
      if (!project) throw { code: "NOT_FOUND_PROJECT", summary: "Open a project first.", correlation_id: "ui" };
      return t.execute(makeCommand("asset.extract", project, {}, { record_id: a.id, expected_revision: a.revision }));
    },
    cancelTask: (task) => run("task.cancel", {}, { record_id: task.id, expected_revision: task.revision }),
    retryTask: (task) => run("task.retry", {}, { record_id: task.id, expected_revision: task.revision }),
    rebuildSearch: () => run("search.rebuild", {}),
    watch: (onChanged) => {
      if (!t.subscribe) return none();
      const client = new EventClient({
        onEvent: (d) => { if (/^(asset|task)\./.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
    onDropHover: (cb) => (t.onDropHover ? t.onDropHover(cb) : none()),
    onImportRefused: (cb) => (t.onImportRefused ? t.onImportRefused(cb) : none()),
  };
}
