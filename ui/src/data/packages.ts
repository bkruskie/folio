// Packages, backups and the network indicator (ADR-0030). Paths never pass through here: the
// desktop shell opens the system's dialogs and keeps the files; the window sees names only.
import type { BackupEntry } from "../contracts/BackupEntry";
import type { BackupSettings } from "../contracts/BackupSettings";
import type { NetworkStatus } from "../contracts/NetworkStatus";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import { makeCommand } from "./contractCheck.ts";
import { subscription, type BackupDone, type CoreTransport, type PackageExported, type PackageImported, type Subscription } from "./transport.ts";

export interface PackagesApi {
  /** Whether this window can reach the system's file dialogs (desktop only). */
  canUseFiles: boolean;
  exportProject(projectId: string, password: string | null): Promise<void>;
  openPackage(): Promise<void>;
  /** Open a `.folio` file read-only, without adding it to the library (ADR-0054). */
  reviewPackage?: () => Promise<void>;
  unlock(token: string, password: string): Promise<void>;
  cancelUnlock(): Promise<void>;
  duplicate(p: ProjectSummary): Promise<{ project: ProjectSummary }>;
  backups(projectId: string): Promise<BackupEntry[]>;
  verify(projectId: string, file: string): Promise<{ ok: boolean; reason: string | null; events: number | null }>;
  backUpNow(projectId: string): Promise<void>;
  restore(projectId: string, file: string): Promise<void>;
  settings(): Promise<BackupSettings>;
  saveSettings(s: BackupSettings, next: { enabled: boolean; interval_hours: number; keep: number }): Promise<BackupSettings>;
  network(): Promise<NetworkStatus>;
  setStrict(n: NetworkStatus, strict: boolean): Promise<void>;
  onExported(cb: (r: PackageExported) => void): Subscription;
  onImported(cb: (r: PackageImported) => void): Subscription;
  onBackup(cb: (r: BackupDone) => void): Subscription;
}

const none = () => subscription(() => {});
const desktopOnly = () => Promise.reject({ code: "validation.payload", summary: "This needs the Folio desktop app.", retryable: false, correlation_id: "", field_errors: [] });

export function packagesFrom(t: CoreTransport): PackagesApi {
  const run = <T,>(type: string, payload: unknown, tgt: { record_id: string; expected_revision: number | null } | null) =>
    t.execute(makeCommand(type, null, payload, tgt)) as Promise<T>;
  return {
    canUseFiles: !!(t.exportPackageDialog && t.importPackageDialog),
    exportProject: (id, pw) => t.exportPackageDialog ? t.exportPackageDialog(id, pw) : desktopOnly(),
    openPackage: () => t.importPackageDialog ? t.importPackageDialog() : desktopOnly(),
    ...(t.reviewPackageDialog ? { reviewPackage: () => t.reviewPackageDialog!() } : {}),
    unlock: (token, pw) => t.importPackageUnlock ? t.importPackageUnlock(token, pw) : desktopOnly(),
    cancelUnlock: () => t.importPackageCancel ? t.importPackageCancel() : Promise.resolve(),
    duplicate: (p) => run("project.duplicate", {}, { record_id: p.id, expected_revision: p.revision }),
    backups: (id) => t.query("backups.list", { project_id: id }),
    verify: async (id, file) => {
      const v = await t.query("backups.verify", { project_id: id, file });
      return { ok: v.ok, reason: v.reason, events: v.package?.events ?? null };
    },
    backUpNow: (id) => t.backUpNow ? t.backUpNow(id) : desktopOnly(),
    restore: (id, file) => t.restoreBackup ? t.restoreBackup(id, file) : desktopOnly(),
    settings: () => t.query("backups.settings"),
    saveSettings: async (s, next) => {
      await run("settings.backups.set", next, { record_id: "backups", expected_revision: s.revision });
      return t.query("backups.settings");
    },
    network: () => t.query("network.status"),
    setStrict: async (n, strict) => {
      await run("settings.network.set", { strict_isolation: strict }, { record_id: "network", expected_revision: n.revision });
    },
    onExported: (cb) => t.onPackageExported?.(cb) ?? none(),
    onImported: (cb) => t.onPackageImported?.(cb) ?? none(),
    onBackup: (cb) => t.onBackupDone?.(cb) ?? none(),
  };
}
