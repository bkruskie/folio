// Files that were chosen but not imported, with the core's reason ("larger than 256 MB", "named
// .pdf but is not a PDF", a type Folio cannot read yet). Before this, such a file simply never
// appeared in the list and the student was left guessing. Each notice stays until dismissed
// (remembered on this computer, per project); nothing here changes the project.
import { useCallback, useEffect, useState } from "react";
import type { TaskSummary } from "../contracts/TaskSummary";
import type { SourcesApi } from "../data/sources.ts";

const key = (projectId: string) => `folio.import-problems.dismissed.${projectId}`;

function dismissed(projectId: string): Set<string> {
  try { return new Set(JSON.parse(localStorage.getItem(key(projectId)) ?? "[]") as string[]); } catch { return new Set(); }
}

/** The file name in a task label such as "Import notes.md". */
export function fileOf(t: TaskSummary): string {
  return t.label.replace(/^Import /, "");
}

/** Failed imports of this project that the student has not dismissed, newest first. */
export function importProblems(tasks: TaskSummary[], projectId: string, hidden: Set<string>): TaskSummary[] {
  return tasks
    .filter((t) => t.project_id === projectId && t.kind === "asset.import" && t.state === "failed" && !hidden.has(t.id))
    .sort((a, b) => b.created_at - a.created_at);
}

export function ImportProblems({ api, projectId }: { api: SourcesApi; projectId: string }) {
  const [list, setList] = useState<TaskSummary[]>([]);
  const load = useCallback(() => {
    api.tasks().then((all) => setList(importProblems(all, projectId, dismissed(projectId))), () => {});
  }, [api, projectId]);
  useEffect(() => {
    load();
    const sub = api.watch(load);
    return () => sub();
  }, [api, load]);
  if (!list.length) return null;
  const dismiss = (ids: string[]) => {
    const d = dismissed(projectId);
    for (const id of ids) d.add(id);
    try { localStorage.setItem(key(projectId), JSON.stringify([...d])); } catch { /* not remembered */ }
    load();
  };
  return (
    <div className="fo-import-problems" role="region" aria-label="Files not imported">
      <div className="fo-label">Not imported</div>
      <ul>
        {list.map((t) => (
          <li key={t.id}>
            <strong>{fileOf(t)}</strong>: {t.error ?? "Folio could not import this file."}
            {" "}<button className="fo-link" aria-label={`Dismiss the notice about ${fileOf(t)}`} onClick={() => dismiss([t.id])}>Dismiss</button>
          </li>
        ))}
      </ul>
      {list.length > 1 ? <button className="fo-link" onClick={() => dismiss(list.map((t) => t.id))}>Dismiss all</button> : null}
    </div>
  );
}
