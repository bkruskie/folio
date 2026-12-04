// How the Group dialog and replay join the window (ADR-0069): their command palette entries and
// ribbon tools. Kept here so App.tsx only mounts the dialogs.
import { GraduationCap, KeyRound, PlayCircle, TriangleAlert } from "lucide-react";
import type { GroupworkApi } from "../../data/groupwork.ts";
import type { Command } from "../commands.ts";
import type { GroupTab } from "./GroupDetails.tsx";
import { t } from "../../i18n/index.ts";

export function groupworkCommands({ api, needProject, hasPaper, openDetails, openReplay }: {
  api: GroupworkApi | null; needProject: string | undefined; hasPaper: boolean;
  openDetails: (tab: GroupTab) => void; openReplay: () => void;
}): Command[] {
  const here = api ? undefined : t("people.notAvailableHere");
  return [
    { id: "group-details", group: t("people.project"), label: t("gw.cmd.details"), icon: KeyRound, keywords: t("gw.cmd.detailsKw"),
      unavailable: needProject ?? here, run: () => openDetails("keys") },
    { id: "group-problems", group: t("people.project"), label: t("gw.cmd.problems"), icon: TriangleAlert, keywords: t("gw.cmd.problemsKw"),
      unavailable: needProject ?? here, run: () => openDetails("problems") },
    { id: "group-instructor", group: t("people.project"), label: t("gw.cmd.instructor"), icon: GraduationCap, keywords: t("gw.cmd.instructorKw"),
      unavailable: needProject ?? here, run: () => openDetails("instructor") },
    { id: "replay", group: t("people.project"), label: t("replay.cmd"), icon: PlayCircle, keywords: t("replay.cmdKw"),
      unavailable: needProject ?? here ?? (hasPaper ? undefined : t("replay.needPaper")), run: openReplay },
  ];
}
