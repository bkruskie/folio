// The instructor's feedback bar above the paper in review mode (ADR-0069): highlight the selected
// words with a meaning (strong, unclear, needs a source, check this — the instructor's own list),
// or comment on them in the margin. Everything goes to the instructor's own store; the student's
// paper and record are never touched.
import type { Editor } from "@tiptap/core";
import { MessageSquarePlus } from "lucide-react";
import type { Meaning } from "../../data/feedback.ts";
import { useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { KIND_ICON } from "../comments/colours.ts";
import { selectedRange, type Selected } from "../paper/review.ts";
import { meaningLabel } from "./paperFeedback.ts";
import "./feedback.css";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;

export function HighlightBar({ editor, meanings, onHighlight, onComment, onNotice }: {
  editor: Editor; meanings: Meaning[];
  onHighlight: (sel: Selected, meaning: string) => Promise<void>;
  onComment: () => void;
  onNotice: (text: string) => void;
}) {
  const t = useT();
  const mark = (m: Meaning) => {
    const sel = selectedRange(editor.state.doc, editor.state.selection.from, editor.state.selection.to);
    if (typeof sel === "string") { onNotice(t("feedback.selectFirst")); return; }
    void onHighlight(sel, m.id);
  };
  return (
    <div className="fo-fbbar" role="toolbar" aria-label={t("feedback.barLabel")}>
      <span className="fo-fbbar-title">{t("feedback.barTitle")}</span>
      {meanings.map((m) => {
        const Icon = KIND_ICON[m.tone];
        return (
          <button key={m.id} type="button" className="fo-secondary fo-fbbar-meaning" data-tone={m.tone}
            data-tip={t("feedback.highlightTip", { meaning: meaningLabel(m) })}
            // Keep the paper's selection: act on mouse down without taking focus from it.
            onMouseDown={(e) => e.preventDefault()} onClick={() => mark(m)}>
            <Icon {...I} />{meaningLabel(m)}
          </button>
        );
      })}
      <button type="button" className="fo-secondary" data-tip={t("feedback.commentTip")} onMouseDown={(e) => e.preventDefault()} onClick={onComment}>
        <MessageSquarePlus {...I} />{t("feedback.comment")}
      </button>
      <InfoTip title={t("feedback.barTitle")} text={t("feedback.barInfo")} anchor="feedback-comments" />
    </div>
  );
}
