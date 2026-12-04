// Mounting statistics, the overview and the class review in the window (ADR-0071): the commands
// (palette and ribbon) and the views shown in the middle. App.tsx keeps which one is showing.
import { BarChart3, FolderSearch, LayoutDashboard } from "lucide-react";
import type { Command } from "../commands.ts";
import type { InsightApi } from "../../data/insight.ts";
import { t } from "../../i18n/index.ts";

export type InsightView = "overview" | "statistics" | "class" | null;

export function insightCommands({ api, needProject, review, view, show, reviewSeveral }: {
  api: InsightApi | null; needProject: string | undefined; review: boolean; view: InsightView;
  show: (v: InsightView) => void; reviewSeveral: () => void;
}): Command[] {
  const none = api ? undefined : t("app.notAvailableHere");
  return [
    { id: "statistics", group: t("app.goTo"), label: t("insight.cmd.statistics"), icon: BarChart3, keywords: t("insight.cmd.statisticsKw"),
      pressed: view === "statistics", unavailable: needProject ?? none, run: () => show(view === "statistics" ? null : "statistics") },
    { id: "overview", group: t("app.goTo"), label: review ? t("insight.cmd.overviewReview") : t("insight.cmd.overview"), icon: LayoutDashboard, keywords: t("insight.cmd.overviewKw"),
      pressed: view === "overview", unavailable: needProject ?? none, run: () => show(view === "overview" ? null : "overview") },
    { id: "review-several", group: t("app.project"), label: t("insight.cmd.reviewSeveral"), icon: FolderSearch, keywords: t("insight.cmd.reviewSeveralKw"),
      unavailable: api?.reviewSeveral ? undefined : t("app.reviewingAProjectFileNeeds"), run: reviewSeveral },
  ];
}
