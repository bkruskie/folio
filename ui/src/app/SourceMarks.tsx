// Cautions on a source (use case R6): "user-generated" (a crowd-written dictionary, a forum, a
// social post) and "contested". Set only by the student, with their reason; shown in the
// references, the citation check, the maps and the reports so such a source is never presented
// as an authority. A social post is always user-generated.
import { useEffect, useState } from "react";
import { Save, TriangleAlert } from "lucide-react";
import type { SourceMark } from "../contracts/SourceMark";
import type { SourceView } from "../contracts/SourceView";
import { Badge } from "../components/guide.tsx";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { t, useT } from "../i18n/index.ts";

export const MARK_WORD: Record<SourceMark, string> = { get user_generated() { return t("marks.userGenerated"); }, get contested() { return t("marks.contested"); } };

export function MarkBadges({ marks }: { marks?: SourceMark[] | undefined }) {
  if (!marks?.length) return null;
  return <>{marks.map((m) => <Badge key={m} kind={m === "contested" ? "contested" : "warn"} icon={TriangleAlert}>{MARK_WORD[m]}</Badge>)}</>;
}

export function SourceMarks({ source, onSave }: { source: SourceView; onSave: (marks: SourceMark[], note: string | null) => Promise<void> }) {
  const t = useT();
  const always = source.kind === "social_post";
  const [ug, setUg] = useState(false);
  const [ct, setCt] = useState(false);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setUg(!!source.marks?.includes("user_generated"));
    setCt(!!source.marks?.includes("contested"));
    setNote(source.mark_note ?? "");
  }, [source]);
  const marks: SourceMark[] = [...(ug || always ? ["user_generated" as const] : []), ...(ct ? ["contested" as const] : [])];
  const changed = JSON.stringify(marks) !== JSON.stringify(source.marks ?? []) || note.trim() !== (source.mark_note ?? "");
  return (
    <fieldset className="fo-sd-marks">
      <legend>{t("marks.legend")}</legend>
      <span className="fo-sd-mark-row">
        <label><input type="checkbox" checked={ug || always} disabled={always} onChange={(e) => setUg(e.target.checked)} /> {always ? t("marks.ugAlways") : t("marks.ugLabel")}</label>
        <InfoTip title={t("marks.ugLabel")} text={t("marks.ugAbout")} anchor="source-details" />
      </span>
      <span className="fo-sd-mark-row">
        <label><input type="checkbox" checked={ct} onChange={(e) => setCt(e.target.checked)} /> {t("marks.contestedLabel")}</label>
        <InfoTip title={t("marks.contestedLabel")} text={t("marks.contestedAbout")} anchor="source-details" />
      </span>
      <label className="fo-sd-marks-note">{t("marks.why")} <input value={note} maxLength={1000} onChange={(e) => setNote(e.target.value)} /></label>
      <button type="button" className="fo-secondary" disabled={!changed || busy} onClick={() => { setBusy(true); void onSave(marks, note.trim() || null).finally(() => setBusy(false)); }}><Save size={14} aria-hidden="true" focusable="false" />{t("marks.save")}</button>
    </fieldset>
  );
}
