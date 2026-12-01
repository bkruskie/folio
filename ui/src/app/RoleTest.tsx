// "Test the selected model" for one role: a tiny request to the model assigned to it (saved
// roles), with the time Folio measured and the context and token figures exactly as the runtime
// reports them ("not reported" otherwise).
import { useState } from "react";
import type { ModelRoles } from "../contracts/ModelRoles";
import type { ModelTestReport } from "../contracts/ModelTestReport";
import { BACKEND_WORD, type AssistantApi } from "../data/assistant.ts";
import { failureText } from "../data/transport.ts";
import "./assist.css";

const n = (v: number | null) => (v == null ? "not reported" : v.toLocaleString("en"));

export function RoleTest({ api, role, dirty }: { api: AssistantApi; role: keyof ModelRoles; dirty: boolean }) {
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
        <button type="button" className="fo-secondary" disabled={testing} onClick={() => void run()}>
          {testing ? "Testing…" : "Test the selected model"}
        </button>
        {dirty ? <span className="fo-muted">Tests the saved assignment.</span> : null}
      </div>
      {problem ? <div className="fo-assist-problem" role="alert">{problem}</div> : null}
      {report ? (
        <div role="status" aria-label={`Test result: ${role}`}>
          <span className="fo-tag" data-tone={report.ok ? "ok" : "warn"}>{report.ok ? "Answered" : "Did not answer"}</span>
          {report.problem ? <p className="fo-muted">{report.problem}</p> : null}
          <dl>
            {report.model ? <><dt>Model</dt><dd>{report.model}{report.backend ? ` · ${BACKEND_WORD[report.backend]}` : ""}</dd></> : null}
            <dt>Time</dt><dd>{report.latency_ms == null ? "not measured" : `${report.latency_ms.toLocaleString("en")} ms (measured by Folio)`}</dd>
            <dt>Context</dt><dd>{report.context == null ? "not reported" : `${report.context.toLocaleString("en")} tokens: ${report.context_note}`}</dd>
            {role === "embeddings"
              ? <><dt>Vector length</dt><dd>{n(report.dimensions)}</dd></>
              : <><dt>Tokens</dt><dd>in: {n(report.prompt_tokens)} · out: {n(report.completion_tokens)}</dd>
                  {report.reply != null ? <><dt>Reply</dt><dd>“{report.reply}”</dd></> : null}</>}
          </dl>
        </div>
      ) : null}
    </div>
  );
}
