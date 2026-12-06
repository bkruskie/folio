// Project files, backups and the offline indicator against a fake core: the window sends names
// and tokens, never folders; passwords are typed twice, sent once and not kept; every answer
// shown is the core's.
import { describe, expect, test, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { ProjectActions } from "./ProjectActions.tsx";
import { BackupsPanel } from "./BackupsPanel.tsx";
import { OfflineIndicator } from "./OfflineIndicator.tsx";
import { packagesFrom } from "../data/packages.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { BackupDone, CoreTransport, PackageExported, PackageImported } from "../data/transport.ts";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { NetworkStatus } from "../contracts/NetworkStatus";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const project: ProjectSummary = {
  id: PID, name: "River Study", status: "active", revision: 3, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true,
} as ProjectSummary;

function fake() {
  const sent: CommandEnvelope[] = [];
  const calls: { name: string; args: unknown[] }[] = [];
  let exported: ((r: PackageExported) => void) | null = null;
  let imported: ((r: PackageImported) => void) | null = null;
  let backup: ((r: BackupDone) => void) | null = null;
  let net: NetworkStatus = { strict_isolation: true, outbound_requests: 0, loopback_services: [], capture_listening: false, capture_port: null, summary: "Offline. Strict isolation is on; nothing is running on the network.", revision: 0 };
  const backups = [
    { file: "1700000000000.folio", project_id: PID, created_at: 1_700_000_000_000, bytes: 52_000 },
    { file: "1690000000000.folio", project_id: PID, created_at: 1_690_000_000_000, bytes: 2_400_000 },
  ];
  const sub = () => Object.assign(() => {}, { ready: Promise.resolve() });
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      if (cmd.command_type === "project.duplicate") return { project: { ...project, id: "prj_01a232ba910774afa1d223b5757c9ffe", name: "River Study (copy)" } };
      if (cmd.command_type === "settings.network.set") { net = { ...net, strict_isolation: (cmd.payload as { strict_isolation: boolean }).strict_isolation, revision: net.revision + 1 }; return {}; }
      return {};
    },
    query: (async (name: string) => {
      if (name === "backups.list") return backups;
      if (name === "backups.settings") return { enabled: true, interval_hours: 24, keep: 7, revision: 0 };
      if (name === "backups.verify") return { ok: true, reason: null, package: { events: 42 } };
      if (name === "network.status") return net;
      throw new Error(name);
    }) as CoreTransport["query"],
    exportPackageDialog: async (...args) => { calls.push({ name: "export", args }); },
    importPackageDialog: async () => { calls.push({ name: "import", args: [] }); },
    importPackageUnlock: async (...args) => { calls.push({ name: "unlock", args }); },
    importPackageCancel: async () => { calls.push({ name: "cancel", args: [] }); },
    reviewPackageDialog: async () => { calls.push({ name: "review", args: [] }); },
    backUpNow: async (...args) => { calls.push({ name: "backup", args }); },
    restoreBackup: async (...args) => { calls.push({ name: "restore", args }); },
    onPackageExported: (cb) => { exported = cb; return sub(); },
    onPackageImported: (cb) => { imported = cb; return sub(); },
    onBackupDone: (cb) => { backup = cb; return sub(); },
  };
  return {
    api: packagesFrom(t), sent, calls,
    emitExported: (r: PackageExported) => act(() => exported?.(r)),
    emitImported: (r: PackageImported) => act(() => imported?.(r)),
    emitBackup: (r: BackupDone) => act(() => backup?.(r)),
    setNet: (n: Partial<NetworkStatus>) => { net = { ...net, ...n }; },
  };
}

function actions(f: ReturnType<typeof fake>) {
  const onProblem = vi.fn(), onNotice = vi.fn(), onChanged = vi.fn();
  const view = render(<ProjectActions projects={[project]} api={f.api} onChanged={onChanged} onProblem={onProblem} onNotice={onNotice} />);
  return { ...view, onProblem, onNotice, onChanged };
}

describe("project files", () => {
  test("a .folio file can be reviewed read-only without adding it: the window sends nothing but the request", async () => {
    const f = fake();
    const v = actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Review a .folio file (read-only)…" }));
    expect(f.calls).toEqual([{ name: "review", args: [] }]);
    expect(f.sent).toEqual([]);
    f.emitImported({ ok: true, file_name: "River Study.folio", project, review: true });
    expect(v.onNotice).toHaveBeenCalledWith(expect.stringMatching(/Reviewing River Study.folio .*read-only: nothing was added to your projects/));
    expect(v.onChanged).toHaveBeenCalled();
    // Sealed: the password is asked for as when bringing a file in.
    f.emitImported({ ok: false, summary: "This file is sealed.", password: "needed", token: "tok", file_name: "River Study.folio", review: true });
    expect(await screen.findByLabelText(/password/i, { selector: "input" })).toBeInTheDocument();
  });

  test("saving without a password sends only the project; the core's answer is reported", async () => {
    const f = fake();
    const v = actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Save as .folio…" }));
    await userEvent.click(screen.getByRole("button", { name: "Choose where to save…" }));
    expect(f.calls).toEqual([{ name: "export", args: [PID, null] }]);
    f.emitExported({ ok: true, file_name: "River Study.folio", package: { format: "folio.package/1", project_id: PID, name: "River Study", exported_at: 0, encrypted: false, entries: 3, bytes: 10, events: 9, fingerprint: "ab", record_intact: true } });
    expect(v.onNotice).toHaveBeenCalledWith("Saved River Study.folio. 3 files, record intact: yes.");
  });

  test("a password must be typed twice alike, is sent once, and is cleared from the form", async () => {
    const f = fake();
    actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Save as .folio…" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Protect it with a password" }));
    const save = screen.getByRole("button", { name: "Choose where to save…" });
    await userEvent.type(screen.getByLabelText("Password (at least 8 characters)"), "kingfisher");
    await userEvent.type(screen.getByLabelText("Type it again"), "kingfishe");
    expect(save).toBeDisabled();
    expect(screen.getByText("The two passwords are different.")).toBeTruthy();
    await userEvent.type(screen.getByLabelText("Type it again"), "r");
    await userEvent.click(save);
    expect(f.calls).toEqual([{ name: "export", args: [PID, "kingfisher"] }]);
    expect(screen.queryByLabelText("Password (at least 8 characters)")).toBeNull();
  });

  test("a sealed file asks for its password by token; a wrong one asks again", async () => {
    const f = fake();
    const v = actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Open a .folio file…" }));
    expect(f.calls).toEqual([{ name: "import", args: [] }]);
    f.emitImported({ ok: false, summary: "This package needs its password.", password: "needed", token: "tok1", file_name: "secret.folio" });
    const form = await screen.findByRole("form", { name: "Password for a sealed Folio file" });
    expect(within(form).getByText("secret.folio is sealed with a password.")).toBeTruthy();
    await userEvent.type(within(form).getByLabelText("Password"), "heron");
    await userEvent.click(within(form).getByRole("button", { name: "Open" }));
    expect(f.calls.at(-1)).toEqual({ name: "unlock", args: ["tok1", "heron"] });
    f.emitImported({ ok: false, summary: "That password does not open this package.", password: "wrong", token: "tok2", file_name: "secret.folio" });
    expect(await screen.findByRole("alert")).toHaveTextContent("That password does not open it.");
    expect((screen.getByLabelText("Password") as HTMLInputElement).value).toBe("");
    f.emitImported({ ok: true, file_name: "secret.folio", project: { ...project, name: "River Study (imported)" } });
    expect(v.onNotice).toHaveBeenCalledWith("Opened secret.folio as “River Study (imported)”.");
    expect(v.onChanged).toHaveBeenCalled();
    expect(screen.queryByRole("form", { name: "Password for a sealed Folio file" })).toBeNull();
  });

  test("a refused package says why and adds nothing", async () => {
    const f = fake();
    const v = actions(f);
    f.emitImported({ ok: false, summary: "This package was altered after it was made. Nothing was changed." });
    expect(v.onProblem).toHaveBeenCalledWith("This package was altered after it was made. Nothing was changed.");
    expect(v.onChanged).not.toHaveBeenCalled();
  });

  test("duplicate sends the revision the student saw", async () => {
    const f = fake();
    const v = actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Duplicate" }));
    expect(f.sent[0]!.command_type).toBe("project.duplicate");
    expect(f.sent[0]!.target).toEqual({ record_id: PID, expected_revision: 3 });
    await waitFor(() => expect(v.onNotice).toHaveBeenCalledWith("Made “River Study (copy)”, a full copy with its own record."));
  });

  test("has no serious accessibility problems", async () => {
    const f = fake();
    const { container } = actions(f);
    await userEvent.click(screen.getByRole("button", { name: "Save as .folio…" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Protect it with a password" }));
    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((x) => x.impact === "serious" || x.impact === "critical")).toEqual([]);
  });
});

describe("backups", () => {
  test("lists newest first, checks one, restores as a new project, and saves the schedule", async () => {
    const f = fake();
    const onNotice = vi.fn(), onProblem = vi.fn(), onChanged = vi.fn();
    render(<BackupsPanel project={project} api={f.api} onChanged={onChanged} onProblem={onProblem} onNotice={onNotice} />);
    const rows = await screen.findAllByRole("button", { name: "Check" });
    expect(rows).toHaveLength(2);
    expect(screen.getByText("51 KB")).toBeTruthy();
    expect(screen.getByText("2.3 MB")).toBeTruthy();
    await userEvent.click(rows[0]!);
    expect(await screen.findByText("Verified: every file matches and the record is intact (42 events).")).toBeTruthy();
    await userEvent.click(screen.getAllByRole("button", { name: "Restore as a new project" })[1]!);
    expect(f.calls.at(-1)).toEqual({ name: "restore", args: [PID, "1690000000000.folio"] });
    f.emitBackup({ ok: true, action: "restore", project: { ...project, name: "River Study (restored)" } });
    expect(onNotice).toHaveBeenCalledWith("Restored as “River Study (restored)”. Your current project was not changed.");
    expect(onChanged).toHaveBeenCalled();

    const save = screen.getByRole("button", { name: "Save schedule" });
    expect(save).toBeDisabled();
    const hours = screen.getByLabelText("Hours between backups of a changed project");
    await userEvent.clear(hours);
    await userEvent.type(hours, "0");
    expect(screen.getByRole("alert")).toHaveTextContent("Use 1 to 720 hours");
    await userEvent.clear(hours);
    await userEvent.type(hours, "6");
    await userEvent.click(save);
    const cmd = f.sent.at(-1)!;
    expect(cmd.command_type).toBe("settings.backups.set");
    expect(cmd.payload).toEqual({ enabled: true, interval_hours: 6, keep: 7 });
    expect(cmd.target).toEqual({ record_id: "backups", expected_revision: 0 });
  });
});

describe("offline indicator", () => {
  test("shows the core's status and turns strict isolation off only when asked", async () => {
    const f = fake();
    render(<OfflineIndicator api={f.api} />);
    const button = await screen.findByRole("button", { name: "Offline · Strict isolation" });
    // "Offline" and the mode are separate pieces, so a narrow title bar can drop the mode whole
    // instead of cutting it off mid-word.
    expect(button.querySelector(".fo-offline-more")?.textContent).toBe("· Strict isolation");
    await userEvent.click(button);
    const dialog = screen.getByRole("dialog", { name: "Network" });
    expect(within(dialog).getByText("Requests to the internet this session: 0")).toBeTruthy();
    expect(within(dialog).getByText("Nothing is listening for connections.")).toBeTruthy();
    await userEvent.click(within(dialog).getByRole("checkbox", { name: "Strict network isolation" }));
    expect(f.sent.at(-1)!.payload).toEqual({ strict_isolation: false });
    expect(f.sent.at(-1)!.target).toEqual({ record_id: "network", expected_revision: 0 });
    expect(await screen.findByRole("button", { name: "Offline · Local only" })).toBeTruthy();
  });

  test("shows whether Folio Capture's receiver is listening, and on which port", async () => {
    const f = fake();
    render(<OfflineIndicator api={f.api} />);
    const button = await screen.findByRole("button", { name: "Offline · Strict isolation" });
    await userEvent.click(button);
    expect(within(screen.getByRole("dialog", { name: "Network" })).getByTestId("net-capture").textContent)
      .toBe("Folio Capture receiver: off.");
    await userEvent.click(button);
    f.setNet({
      capture_listening: true, capture_port: 47615, loopback_services: ["Folio Capture receiver on 127.0.0.1:47615"],
      summary: "Offline. Strict isolation is on; what is listening accepts connections from this computer only.",
    });
    await userEvent.click(button);
    const dialog = screen.getByRole("dialog", { name: "Network" });
    await waitFor(() => expect(within(dialog).getByTestId("net-capture").textContent)
      .toBe("Folio Capture receiver: listening on 127.0.0.1:47615, for this computer only."));
    expect(within(dialog).getByText("Running on this computer only: Folio Capture receiver on 127.0.0.1:47615")).toBeTruthy();
  });

  test("without a core it states the fact and offers nothing to change", () => {
    render(<OfflineIndicator api={null} />);
    expect(screen.getByText("Offline · Local only")).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
  });
});
