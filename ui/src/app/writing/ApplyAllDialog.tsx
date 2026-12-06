// "Apply all" for findings that make the same change (ADR-0073): the same rule, the same words,
// the same fix. The student sees every change in its sentence and can untick any; nothing changes
// until they apply. The chosen fixes go in as one undo step, each recorded on its own as a
// writing-check change (never as typing).
import { useState } from "react";
import { CheckCheck } from "lucide-react";
import type { WritingIssue } from "../../contracts/WritingIssue";
import { Button, Dialog } from "../../components/index.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { useT } from "../../i18n/index.ts";
import { shownText } from "./writingText.ts";

export function ApplyAllDialog({ issues, onApply, onCancel }: {
  issues: WritingIssue[];
  onApply: (chosen: WritingIssue[]) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const [off, setOff] = useState<Set<string>>(new Set());
  const first = issues[0];
  if (!first) return null;
  const chosen = issues.filter((i) => !off.has(i.key));
  const fix = first.suggestions[0] ?? "";
  const toggle = (k: string) => setOff((s) => { const n = new Set(s); if (n.has(k)) n.delete(k); else n.add(k); return n; });
  return (
    <Dialog title={t("writing.applyAllTitle", { count: issues.length })} isOpen onClose={onCancel}
      actions={<>
        <Button onPress={onCancel}>{t("writing.close")}</Button>
        <Button variant="primary" onPress={() => onApply(chosen)} disabledReason={chosen.length ? undefined : t("writing.applyAllNone")}>
          <CheckCheck size={14} aria-hidden="true" />{" "}{t("writing.applyAllDo", { count: chosen.length })}
        </Button>
      </>}>
      <div className="fo-wc-applyall">
        <p>
          {fix ? t("writing.applyAllLead", { flagged: shownText(first.flagged), fix }) : t("writing.applyAllLeadRemove", { flagged: shownText(first.flagged) })}{" "}
          <InfoTip title={t("writing.applyAllTitle", { count: issues.length })} text={t("writing.applyAllTip")} anchor="writing-check-apply-all" />
        </p>
        <fieldset>
          <legend className="fo-sr-only">{t("writing.applyAllList")}</legend>
          <ol className="fo-wc-applyall-list">
            {issues.map((i) => (
              <li key={i.key}>
                <label className="fo-check">
                  <input type="checkbox" checked={!off.has(i.key)} onChange={() => toggle(i.key)} />
                  <span>{shownText(i.previews?.[0] ?? `${i.flagged} → ${fix || t("ribbon.writing.remove")}`)}</span>
                </label>
              </li>
            ))}
          </ol>
        </fieldset>
        <p className="fo-muted">{t("writing.applyAllUndo")}</p>
      </div>
    </Dialog>
  );
}
