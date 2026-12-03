// Review mode, "Check a submitted file" (audit 2026-12, O4): the instructor picks the file the
// student handed in, in the system's dialog; Folio hashes it and says whether it is exactly an
// export this project recorded (which paper, when, which format), or not. Reads only.
import { useEffect, useState } from "react";
import { FileCheck2 } from "lucide-react";
import type { IntegrityApi, SubmittedResult } from "../../data/integrity.ts";
import { failureText } from "../../data/transport.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";
import "./integrity.css";

const FORMAT: Record<string, string> = { docx: "Word (.docx)", pdf: "PDF", html: "HTML", get md() { return t("integrity.markdown"); } };
const formatWord = (f: string) => (f === "txt" ? t("integrity.formatPlainText") : f === "instructor" ? t("integrity.formatInstructor") : FORMAT[f] ?? f);

function when(tx: number): string {
  return formatDate(new Date(tx), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function SubmittedFileCheck({ api }: { api: IntegrityApi }) {
  const t = useT();
  const [result, setResult] = useState<SubmittedResult | null>(null);
  useEffect(() => {
    if (!api.onSubmittedChecked) return;
    const sub = api.onSubmittedChecked(setResult);
    return () => sub();
  }, [api]);
  if (!api.checkSubmittedFile) return null;
  const pick = () => { setResult(null); api.checkSubmittedFile!().catch((e) => setResult({ ok: false, summary: failureText(e) })); };
  return (
    <div className="fo-submitted">
      <button className="fo-link" onClick={pick}><FileCheck2 size={14} aria-hidden="true" />{" "}{t("integrity.checkASubmittedFile")}</button>
      {result ? (
        <span role="status">
          {!result.ok ? result.summary
            : result.check.matches.length ? (
              <>
                <strong>{result.check.file_name}</strong>{" "}{t("integrity.isExactly")}{" "}{result.check.matches.length === 1 ? t("integrity.anExport") : t("integrity.exports", { matchesCount: result.check.matches.length })}{" "}{t("integrity.thisProjectRecorded")}
                <ul>
                  {result.check.matches.map((m, i) => (
                    <li key={i}>{t("integrity.exported", { paper: m.paper ?? t("integrity.aPaperNoLongerInProject"), format: formatWord(m.format), when: when(m.at) })}
                      {m.revision != null ? (m.words != null ? t("integrity.versionWords", { revision: m.revision, words: m.words }) : t("integrity.version", { revision: m.revision })) : ""} {" "}{t("integrity.as", { file_name: m.file_name })}{m.before_any_break ? null : <strong>{" "}{t("integrity.afterThePointWhereThe")}</strong>}</li>
                  ))}
                </ul>
              </>
            ) : (
              <>
                <strong>{result.check.file_name}</strong> {" "}{t("integrity.doesNotMatchAnyOf", { exports_recorded: result.check.exports_recorded })}{" "}{t("integrity.thisProjectRecordedItMay")}
              </>
            )}
        </span>
      ) : null}
    </div>
  );
}
