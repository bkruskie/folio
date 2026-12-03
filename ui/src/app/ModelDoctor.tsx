// "Check readiness" for each registered model: Folio reads the model file's header again, the
// paired vision projector's header and the bundled runtime's files, and says in plain words what
// will and will not work. Nothing is loaded or run; unknown is shown as unknown.
import { useState } from "react";
import type { ModelListing } from "../contracts/ModelListing";
import type { AssistantApi } from "../data/assistant.ts";
import { failureText, type DoctorReport } from "../data/transport.ts";
import { t, useT } from "../i18n/index.ts";

const WORD = { get ok() { return t("assistant.fine"); }, get warn() { return t("assistant.worthKnowing"); }, get fail() { return t("assistant.needsFixing"); }, get unknown() { return t("assistant.notStated"); } } as const;
const TONE = { ok: "ok", warn: "warn", fail: "danger", unknown: "info" } as const;

export function ModelDoctor({ api, models }: { api: AssistantApi; models: ModelListing[] }) {
  const t = useT();
  if (!models.length) return null;
  return (
    <>
      <div className="fo-label">{t("assistant.registeredModels")}</div>
      {models.map((m) => <DoctorRow key={m.model.id} api={api} listing={m} />)}
    </>
  );
}

function DoctorRow({ api, listing }: { api: AssistantApi; listing: ModelListing }) {
  const t = useT();
  const [report, setReport] = useState<DoctorReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const name = listing.appearance.display_name ?? listing.model.name;
  const run = async () => {
    setBusy(true); setProblem(null);
    try { setReport(await api.doctor(listing.model.id)); } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  return (
    <div className="fo-doctor">
      <div className="fo-conn">
        <span>{name}</span>
        <span className="fo-grow" />
        <button type="button" className="fo-secondary" disabled={busy} onClick={() => void run()} aria-label={t("assistant.checkReadiness", { name })}>
          {busy ? t("assistant.checking") : t("assistant.checkReadiness2")}
        </button>
      </div>
      {problem ? <div className="fo-assist-problem" role="alert">{problem}</div> : null}
      {report ? (
        <div role="status" aria-label={t("assistant.readiness", { name })}>
          <p className="fo-doctor-summary">{report.summary}</p>
          {report.works.length ? <><div className="fo-muted">{t("assistant.willWork")}</div><ul>{report.works.map((w) => <li key={w}>{w}</li>)}</ul></> : null}
          {report.wont.length ? <><div className="fo-muted">{t("assistant.willNotWork")}</div><ul>{report.wont.map((w) => <li key={w}>{w}</li>)}</ul></> : null}
          <dl className="fo-doctor-checks">
            {report.checks.map((c) => (
              <div key={c.id}>
                <dt><span className="fo-tag" data-tone={TONE[c.status]}>{WORD[c.status]}</span> {c.title}</dt>
                <dd>{c.detail}</dd>
              </div>
            ))}
          </dl>
        </div>
      ) : null}
    </div>
  );
}
