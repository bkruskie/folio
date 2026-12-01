// The task queue as the status bar shows it: what is running and waiting, in any project.
// Re-read whenever a task event arrives, so it never shows a guessed count.
import { useCallback, useEffect, useState } from "react";
import type { TaskSummary } from "../contracts/TaskSummary";
import type { CoreTransport } from "./transport.ts";

export function useQueue(t: CoreTransport | null): TaskSummary[] | null {
  const [active, setActive] = useState<TaskSummary[] | null>(null);
  const reload = useCallback(() => {
    if (!t) return;
    t.query("tasks.active").then(setActive, () => setActive(null));
  }, [t]);
  useEffect(() => {
    if (!t) return;
    reload();
    const stop = t.subscribe?.((d) => { if (d.event.event_type.startsWith("task.")) reload(); });
    return () => stop?.();
  }, [t, reload]);
  return active;
}

export function queueLine(active: TaskSummary[] | null): string {
  if (active === null) return "Queue: unknown";
  const running = active.filter((x) => x.state === "running").length;
  const waiting = active.length - running;
  if (!active.length) return "Queue: idle";
  return `Queue: ${running} running${waiting ? `, ${waiting} waiting` : ""}`;
}
