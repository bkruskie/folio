// "Test the selected model" for one role: a tiny request to the model assigned to it (saved
// roles), with the time Folio measured and the context and token figures exactly as the runtime
// reports them ("not reported" otherwise).
import { useState } from "react";
import type { ModelRoles } from "../contracts/ModelRoles";
import type { ModelTestReport } from "../contracts/ModelTestReport";
import { BACKEND_WORD, type AssistantApi } from "../data/assistant.ts";
import { failureText } from "../data/transport.ts";
import { formatNumber, t, useT } from "../i18n/index.ts";
import { FlaskConical } from "lucide-react";
import "./assist.css";

const n = (v: number | null) => (v == null ? t("roletest.notReported") : formatNumber(v));

export function RoleTest({ api, role, dirty }: { api: AssistantApi; role: keyof ModelRoles; dirty: boolean }) {
  const t = useT();
  const [report, setReport] = useState<ModelTestReport | null>(null);
  const [testing, setTesting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const run = async () => {
    setTesting(true); setProblem(null); setReport(null);
    try { setReport(await api.testRole(role)); } catch (e) { setProblem(failureText(e)); } finally { setTesting(false); }
  };
  return (
    <div className="fo-role-test">
      <div className="fo-composer-row">
        <button type="button" className="fo-secondary" disabled={testing} aria-label={t("roletest.testLong")} data-tip={t("roletest.testLong")} onClick={() => void run()}>
          <FlaskConical size={14} aria-hidden="true" focusable="false" />{testing ? t("roletest.testing") : t("roletest.test")}
        </button>
        {dirty ? <span className="fo-muted">{t("roletest.savedOnly")}</span> : null}
      </div>
      {problem ? <div className="fo-assist-problem" role="alert">{problem}</div> : null}
      {report ? (
        <div role="status" aria-label={t("roletest.result", { role })}>
          <span className="fo-tag" data-tone={report.ok ? "ok" : "warn"}>{report.ok ? t("roletest.answered") : t("roletest.noAnswer")}</span>
          {report.problem ? <p className="fo-muted">{report.problem}</p> : null}
          <dl>
            {report.model ? <><dt>{t("roletest.model")}</dt><dd>{report.model}{report.backend ? ` · ${BACKEND_WORD[report.backend]}` : ""}</dd></> : null}
            <dt>{t("roletest.time")}</dt><dd>{report.latency_ms == null ? t("roletest.notMeasured") : t("roletest.ms", { ms: report.latency_ms })}</dd>
            <dt>{t("roletest.context")}</dt><dd>{report.context == null ? t("roletest.notReported") : t("roletest.contextValue", { tokens: report.context, note: report.context_note })}</dd>
            {role === "embeddings"
              ? <><dt>{t("roletest.vector")}</dt><dd>{n(report.dimensions)}</dd></>
              : <><dt>{t("roletest.tokens")}</dt><dd>{t("roletest.inOut", { input: n(report.prompt_tokens), output: n(report.completion_tokens) })}</dd>
                  {report.reply != null ? <><dt>{t("roletest.reply")}</dt><dd>“{report.reply}”</dd></> : null}</>}
          </dl>
        </div>
      ) : null}
    </div>
  );
}
