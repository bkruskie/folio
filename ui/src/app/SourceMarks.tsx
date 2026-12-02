// Cautions on a source (use case R6): "user-generated" (a crowd-written dictionary, a forum, a
// social post) and "contested". Set only by the student, with their reason; shown in the
// references, the citation check, the maps and the reports so such a source is never presented
// as an authority. A social post is always user-generated.
import { useEffect, useState } from "react";
import { TriangleAlert } from "lucide-react";
import type { SourceMark } from "../contracts/SourceMark";
import type { SourceView } from "../contracts/SourceView";
import { Badge } from "../components/guide.tsx";

export const MARK_WORD: Record<SourceMark, string> = { user_generated: "User-generated", contested: "Contested" };

export function MarkBadges({ marks }: { marks?: SourceMark[] | undefined }) {
  if (!marks?.length) return null;
  return <>{marks.map((m) => <Badge key={m} kind={m === "contested" ? "contested" : "warn"} icon={TriangleAlert}>{MARK_WORD[m]}</Badge>)}</>;
}

export function SourceMarks({ source, onSave }: { source: SourceView; onSave: (marks: SourceMark[], note: string | null) => Promise<void> }) {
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
      <legend>Cautions</legend>
      <label><input type="checkbox" checked={ug || always} disabled={always} onChange={(e) => setUg(e.target.checked)} />
        User-generated{always ? " (every social-media post is)" : ""}: written by users of a site, so it shows what people say, not established fact</label>
      <label><input type="checkbox" checked={ct} onChange={(e) => setCt(e.target.checked)} /> Contested: its claims are disputed</label>
      <label className="fo-sd-marks-note">Why (optional) <input value={note} maxLength={1000} onChange={(e) => setNote(e.target.value)} /></label>
      <button type="button" disabled={!changed || busy} onClick={() => { setBusy(true); void onSave(marks, note.trim() || null).finally(() => setBusy(false)); }}>Save cautions</button>
    </fieldset>
  );
}
