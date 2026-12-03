// Review mode, "Check a submitted file" (audit 2026-12, O4): the instructor picks the file the
// student handed in, in the system's dialog; Folio hashes it and says whether it is exactly an
// export this project recorded (which paper, when, which format), or not. Reads only.
import { useEffect, useState } from "react";
import { FileCheck2 } from "lucide-react";
import type { IntegrityApi, SubmittedResult } from "../../data/integrity.ts";
import { failureText } from "../../data/transport.ts";
import "./integrity.css";

const FORMAT: Record<string, string> = { docx: "Word (.docx)", pdf: "PDF", html: "HTML", md: "Markdown", txt: "plain text", instructor: "instructor report (PDF)" };

function when(t: number): string {
  return new Date(t).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function SubmittedFileCheck({ api }: { api: IntegrityApi }) {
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
      <button className="fo-link" onClick={pick}><FileCheck2 size={14} aria-hidden="true" /> Check a submitted file…</button>
      {result ? (
        <span role="status">
          {!result.ok ? result.summary
            : result.check.matches.length ? (
              <>
                <strong>{result.check.file_name}</strong> is exactly {result.check.matches.length === 1 ? "an export" : `${result.check.matches.length} exports`} this project recorded:
                <ul>
                  {result.check.matches.map((m, i) => (
                    <li key={i}>“{m.paper ?? "a paper no longer in the project"}”, {FORMAT[m.format] ?? m.format}, exported {when(m.at)}
                      {m.revision != null ? ` (version ${m.revision}${m.words != null ? `, ${m.words} words` : ""})` : ""} as “{m.file_name}”
                      {m.before_any_break ? null : <strong> — after the point where the record was altered</strong>}</li>
                  ))}
                </ul>
              </>
            ) : (
              <>
                <strong>{result.check.file_name}</strong> does not match any of the {result.check.exports_recorded} export{result.check.exports_recorded === 1 ? "" : "s"} this
                project recorded. It may have been changed after exporting (even opening and saving it again changes the file), or made outside Folio.
              </>
            )}
        </span>
      ) : null}
    </div>
  );
}
