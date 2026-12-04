// Files that were chosen but not imported, with the core's reason ("larger than 256 MB", "named
// .pdf but is not a PDF", a type Folio cannot read yet). Before this, such a file simply never
// appeared in the list and the student was left guessing. Each notice stays until dismissed
// (remembered on this computer, per project); nothing here changes the project.
import { useCallback, useEffect, useState } from "react";
import type { TaskSummary } from "../contracts/TaskSummary";
import type { SourcesApi } from "../data/sources.ts";
import { t, useT } from "../i18n/index.ts";

const key = (projectId: string) => `folio.import-problems.dismissed.${projectId}`;

function dismissed(projectId: string): Set<string> {
  try { return new Set(JSON.parse(localStorage.getItem(key(projectId)) ?? "[]") as string[]); } catch { return new Set(); }
}

/** The file name in a task label such as "Import notes.md". */
export function fileOf(tx: TaskSummary): string {
  return tx.label.replace(/^Import /, "");
}

/** Failed imports of this project that the student has not dismissed, newest first. */
export function importProblems(tasks: TaskSummary[], projectId: string, hidden: Set<string>): TaskSummary[] {
  return tasks
    .filter((tx) => tx.project_id === projectId && tx.kind === "asset.import" && tx.state === "failed" && !hidden.has(tx.id))
    .sort((a, b) => b.created_at - a.created_at);
}

export function ImportProblems({ api, projectId }: { api: SourcesApi; projectId: string }) {
  const t = useT();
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
    <div className="fo-import-problems" role="region" aria-label={t("shell.filesNotImported")}>
      <div className="fo-label">{t("shell.notImported")}</div>
      <ul>
        {list.map((tx) => (
          <li key={tx.id}>
            <strong>{fileOf(tx)}</strong>: {tx.error ?? t("shell.folioCouldNotImportThis")}
            {" "}<button className="fo-quiet" aria-label={t("shell.dismissTheNoticeAbout", { fileOfTx: fileOf(tx) })} onClick={() => dismiss([tx.id])}>{t("shell.dismiss")}</button>
          </li>
        ))}
      </ul>
      {list.length > 1 ? <button className="fo-quiet" onClick={() => dismiss(list.map((tx) => tx.id))}>{t("shell.dismissAll")}</button> : null}
    </div>
  );
}
