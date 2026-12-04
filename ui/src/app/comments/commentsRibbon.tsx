// Review › Comments › Show comments ▾ (ADR-0066): where comments are shown (margin, side panel,
// hidden), how they are coloured (by author or by kind), which side the margin is on, and whether
// resolved comments are shown. Presentation only; kept per user.
import { ArrowLeftToLine, ArrowRightToLine, CheckCheck, EyeOff, Highlighter, MessagesSquare, PanelRight, PanelRightOpen, Tags, UserRound } from "lucide-react";
import { t } from "../../i18n/index.ts";
import type { RibbonItem } from "../chrome/Ribbon.tsx";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import { commentPrefs, setCommentPrefs } from "./prefs.ts";

export function commentsMenu(paper: PaperChrome | null): RibbonItem {
  return {
    menu: "showComments", label: t("comments.menu.label"), short: t("comments.ribbon.show"), icon: MessagesSquare,
    unavailable: paper ? undefined : t("comments.why.noPaper"),
    entries: () => {
      const p = commentPrefs();
      const mode = (m: "margin" | "panel" | "hidden") => () => {
        setCommentPrefs({ mode: m });
        if (m === "panel") paper?.setPanel("comments");
        else if (paper?.panel === "comments") paper.setPanel(null);
      };
      return [
        { label: t("comments.menu.margin"), icon: PanelRight, checked: p.mode === "margin", run: mode("margin") },
        { label: t("comments.menu.panel"), icon: PanelRightOpen, checked: p.mode === "panel", run: mode("panel") },
        { label: t("comments.menu.hidden"), icon: EyeOff, checked: p.mode === "hidden", run: mode("hidden") },
        { label: t("comments.menu.highlights"), icon: Highlighter, checked: p.highlights, disabled: p.mode !== "hidden", run: () => setCommentPrefs({ highlights: !p.highlights }) },
        { sep: true, label: "", run: () => {} },
        { label: t("comments.menu.byAuthor"), icon: UserRound, checked: p.colourBy === "author", run: () => setCommentPrefs({ colourBy: "author" }) },
        { label: t("comments.menu.byKind"), icon: Tags, checked: p.colourBy === "kind", run: () => setCommentPrefs({ colourBy: "kind" }) },
        { sep: true, label: "", run: () => {} },
        { label: t("comments.menu.right"), icon: ArrowRightToLine, checked: p.side === "right", run: () => setCommentPrefs({ side: "right" }) },
        { label: t("comments.menu.left"), icon: ArrowLeftToLine, checked: p.side === "left", run: () => setCommentPrefs({ side: "left" }) },
        { label: t("comments.menu.resolved"), icon: CheckCheck, checked: p.resolved, run: () => setCommentPrefs({ resolved: !p.resolved }) },
      ];
    },
  };
}
