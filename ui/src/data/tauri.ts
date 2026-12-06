// The desktop transport: the UI's only route to the trusted core inside the Tauri window.
// Each call maps to one command granted in app/capabilities/main.json.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { EventDelivery } from "../contracts/EventDelivery";
import { subscription, type CoreTransport } from "./transport.ts";
import { reportLang } from "../i18n/index.ts";

export const CORE_EVENT = "core://event";

export const tauriTransport: CoreTransport = {
  execute: (command) => invoke("execute_command", { command }),
  query: (name, ...args) => invoke("query", { name, args: args[0] ?? null }),
  importDialog: () => invoke<void>("import_dialog"),
  onDropHover: (cb) => listenTo<{ active: boolean; count?: number }>("import://hover", cb),
  onImportRefused: (cb) => listenTo<import("../contracts/ErrorEnvelope").ErrorEnvelope>("import://refused", cb),
  addModelDialog: () => invoke<void>("add_model_dialog"),
  identifyFileDialog: () => invoke<void>("identify_file_dialog"),
  insertPictureDialog: () => invoke<void>("insert_picture_dialog"),
  onPictureImported: (cb) => listenTo<import("./transport.ts").PictureImported>("paper://picture", cb),
  checkSubmittedFileDialog: () => invoke<void>("check_submitted_file_dialog"),
  onSubmittedChecked: (cb) => listenTo<import("./integrity.ts").SubmittedResult>("review://submitted-checked", cb),
  onFileIdentified: (cb) => listenTo<{ ok: true; identity: import("../contracts/FileIdentity").FileIdentity } | { ok: false; summary: string }>("intake://identified", cb),
  exportSourceJsonDialog: (assetId) => invoke<void>("export_source_json_dialog", { assetId }),
  exportSourcesDialog: (format, style, ids) => invoke<void>("export_sources_dialog", { format, style, ids }),
  onSourcesExported: (cb) => listenTo<{ ok: true; file_name: string; bytes: number } | { ok: false; summary: string }>("sources://exported", cb),
  exportDocumentDialog: (documentId, format, comments) => invoke<void>("export_document_dialog", { documentId, format, lang: reportLang(), comments: comments ?? null }),
  onDocumentExported: (cb) => listenTo<{ ok: true; file_name: string; bytes: number; format: string } | { ok: false; summary: string }>("document://exported", cb),
  onSourceExported: (cb) => listenTo<{ ok: true; file_name: string; bytes: number } | { ok: false; summary: string }>("source://exported", cb),
  exportPackageDialog: (projectId, password) => invoke<void>("export_package_dialog", { projectId, password }),
  onPackageExported: (cb) => listenTo<import("./transport.ts").PackageExported>("package://exported", cb),
  importPackageDialog: () => invoke<void>("import_package_dialog"),
  reviewPackageDialog: () => invoke<void>("review_package_dialog"),
  documentPages: (documentId, body) => invoke<import("../contracts/PageLayout").PageLayout>("document_pages", { documentId, body }),
  importPackageUnlock: (token, password) => invoke<void>("import_package_unlock", { token, password }),
  importPackageCancel: () => invoke<void>("import_package_cancel"),
  onPackageImported: (cb) => listenTo<import("./transport.ts").PackageImported>("package://imported", cb),
  backUpNow: (projectId) => invoke<void>("back_up_now", { projectId }),
  restoreBackup: (projectId, file) => invoke<void>("restore_backup", { projectId, file }),
  onBackupDone: (cb) => listenTo<import("./transport.ts").BackupDone>("backup://done", cb),
  openModelsFolder: () => invoke<void>("open_models_folder"),
  pickLabelImage: (modelId) => invoke<void>("pick_label_image", { modelId }),
  pickProjectorDialog: (modelId) => invoke<void>("pick_projector_dialog", { modelId }),
  onModelDropped: (cb) => listenTo<{ ids: string[] }>("model://dropped", cb),
  onModelRefused: (cb) => listenTo<import("../contracts/ErrorEnvelope").ErrorEnvelope>("model://refused", cb),
  onModelCopy: (cb) => listenTo<import("./transport.ts").ModelCopy>("model://copy", cb),
  captureSetEnabled: (enabled) => invoke("capture_set_enabled", { enabled }),
  capturePairingCode: () => invoke<import("./capture.ts").PairingCode>("capture_pairing_code"),
  onCaptureShow: (cb) => listenTo<import("./capture.ts").CaptureShow>("capture://show", cb),
  assistantAsk: (command) => invoke("assistant_ask", { command }),
  codeRun: (command) => invoke("code_run", { command }),
  chooseLakeProject: (clear) => invoke<void>("choose_lake_project", { clear }),
  onAssistantDelta: (cb) => listenTo<import("../contracts/AssistDelta").AssistDelta>("assistant://delta", cb),
  testModelRole: (role) => invoke<import("../contracts/ModelTestReport").ModelTestReport>("test_model_role", { role }),
  pickReferencePack: () => invoke<void>("pick_reference_pack"),
  onReferencePack: (cb) => listenTo<import("./reference.ts").PackProgress>("reference://pack", cb),
  referenceCite: (entry) => invoke("reference_cite", { entry }),
  handoffPassDialog: (projectId, toPerson, toName, note, password) => invoke<void>("handoff_pass_dialog", { projectId, toPerson, toName, note, password }),
  onHandoffPassed: (cb) => listenTo<import("./transport.ts").HandoffPassedEvent>("handoff://passed", cb),
  handoffReceiveDialog: () => invoke<void>("handoff_receive_dialog"),
  handoffReceiveUnlock: (token, password) => invoke<void>("handoff_receive_unlock", { token, password }),
  onHandoffInspected: (cb) => listenTo<import("./transport.ts").HandoffInspected>("handoff://inspected", cb),
  handoffDecide: (token, separate) => invoke<void>("handoff_decide", { token, separate }),
  handoffCancel: () => invoke<void>("handoff_cancel"),
  onHandoffReceived: (cb) => listenTo<import("./transport.ts").HandoffReceived>("handoff://received", cb),
  personNewKey: () => invoke("person_new_key"),
  memberReplaceKey: (personId) => invoke("member_replace_key", { personId }),
  groupAct: (action, args) => invoke("group_act", { action, args }),
  handoffMergePlan: (token) => invoke("handoff_merge_plan", { token }),
  handoffMerge: (token, decisions) => invoke("handoff_merge", { token, decisions }),
  writingCheck: (request) => invoke<import("../contracts/WritingReport").WritingReport>("writing_check", { request }),
  onRuntimeStatus: (cb) => listenTo<import("../contracts/RuntimeStatus").RuntimeStatus>("runtime://status", cb),
  subscribe: (onDelivery) => {
    let stop: (() => void) | null = null;
    let cancelled = false;
    const ready = listen<EventDelivery>(CORE_EVENT, (e) => onDelivery(e.payload)).then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return subscription(() => { cancelled = true; stop?.(); }, ready);
  },
};

function listenTo<T>(event: string, cb: (payload: T) => void) {
  let stop: (() => void) | null = null;
  let cancelled = false;
  const ready = listen<T>(event, (e) => cb(e.payload)).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return subscription(() => { cancelled = true; stop?.(); }, ready);
}

/** Tell the shell the UI has rendered, so it shows the window. */
export const appReady = () => invoke<{ smoke: boolean }>("app_ready");

/** Self-test only: the shell imports a fixture file it wrote itself (refused outside self-test). */
export const smokeImportFixture = () => invoke<void>("smoke_import_fixture");

/** The UI half of the start-up self-test. */
export const smokeReport = (ui: unknown) => invoke<void>("smoke_report", { ui });
