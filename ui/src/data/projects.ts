// Projects client (M2). The core's `project` module owns projects; this only asks it.
import type { DeletedProjectBackup } from "../contracts/DeletedProjectBackup";
import type { ProjectActivity } from "../contracts/ProjectActivity";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export const CLOSE_PROJECT = "session.close_project";

export interface ProjectsApi {
  list(): Promise<ProjectSummary[]>;
  deleted(): Promise<DeletedProjectBackup[]>;
  current(): Promise<string | null>;
  activity(): Promise<ProjectActivity>;
  create(name: string): Promise<ProjectSummary>;
  rename(p: ProjectSummary, name: string): Promise<ProjectSummary>;
  archive(p: ProjectSummary): Promise<ProjectSummary>;
  unarchive(p: ProjectSummary): Promise<ProjectSummary>;
  open(id: string): Promise<ProjectSummary>;
  /** Open read-only, to review it (an instructor): the core refuses every change and records nothing. */
  review?(id: string): Promise<ProjectSummary>;
  /** Whether the open project is open for review. */
  reviewState?(): Promise<{ review: boolean; project_id: string | null; package?: ProjectSummary | null }>;
  close(): Promise<void>;
  /** `confirmName` must equal the project's name exactly; the core checks it again. */
  remove(p: ProjectSummary, confirmName: string): Promise<{ backup_id: string }>;
  restore(backupId: string): Promise<ProjectSummary>;
  /** Called when projects may have changed (any project event, or missed events). */
  watch(onChanged: () => void): Subscription;
}

export type ProjectsSource =
  | ({ kind: "core" } & ProjectsApi)
  | { kind: "unavailable"; reason: string };

const target = (p: ProjectSummary) => ({ record_id: p.id, expected_revision: p.revision });

export function projectsFrom(t: CoreTransport): ProjectsSource {
  const run = <T,>(type: string, payload: unknown, tgt: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, null, payload, tgt)) as Promise<T>;
  return {
    kind: "core",
    list: () => t.query("projects.list"),
    deleted: () => t.query("projects.deleted"),
    current: () => t.query("project.current"),
    activity: () => t.query("project.activity"),
    create: (name) => run("project.create", { name }),
    rename: (p, name) => run("project.rename", { name }, target(p)),
    archive: (p) => run("project.archive", {}, target(p)),
    unarchive: (p) => run("project.unarchive", {}, target(p)),
    open: (id) => run("project.open", {}, { record_id: id, expected_revision: null }),
    review: (id) => run("session.review_project", {}, { record_id: id, expected_revision: null }),
    reviewState: () => t.query("session.review"),
    close: async () => { await run(CLOSE_PROJECT, {}); },
    remove: (p, confirmName) => run("project.delete", { confirm_name: confirmName }, target(p)),
    restore: (backupId) => run("project.restore", { backup_id: backupId }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (d.event.event_type.startsWith("project.")) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}
