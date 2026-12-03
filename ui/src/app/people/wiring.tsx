// How group work joins the window (ADR-0059): its command palette entries. Kept here so App.tsx
// only mounts the dialogs.
import { FolderInput, GitMerge, KeyRound, Send, UserMinus, Users } from "lucide-react";
import type { PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import type { Command } from "../commands.ts";
import { t, useT } from "../../i18n/index.ts";

export function groupCommands({ people, needProject, openGroup, onProblem }: {
  people: PeopleApi | null | undefined;
  needProject: string | undefined;
  /** `true`: on the pass-it-on form; `"key"`: asking to make a new key (ADR-0060). */
  openGroup: (mode: boolean | "key") => void;
  onProblem: (tx: string) => void;
}): Command[] {
  const here = people ? undefined : t("people.notAvailableHere");
  const files = people?.canUseFiles ? undefined : t("people.handOffsNeedTheFolio");
  return [
    { id: "group", group: t("people.project"), label: t("people.groupMembersAndHandOffs"), icon: Users, keywords: t("people.teamMembersCollaboratePartnerFingerprint"),
      unavailable: needProject ?? here, run: () => openGroup(false) },
    { id: "pass-on", group: t("people.project"), label: t("people.passThisProjectToA2"), icon: Send, keywords: t("people.handOffGiveSendGroup"),
      unavailable: needProject ?? here ?? files, run: () => openGroup(true) },
    { id: "receive", group: t("people.project"), label: t("people.receiveAProjectFromA"), icon: FolderInput, keywords: t("people.handOffTakeContinueGroup"),
      unavailable: here ?? files, run: () => { people?.receive().catch((e) => onProblem(failureText(e))); } },
    { id: "new-key", group: t("people.project"), label: t("people.makeANewKeyFor"), icon: KeyRound, keywords: t("people.keyRotateFingerprintSecuritySignature"),
      unavailable: needProject ?? here ?? files, run: () => openGroup("key") },
    { id: "lost-key", group: t("people.project"), label: t("people.iLostMyOldKey"), icon: KeyRound, keywords: t("people.newLaptopComputerLostKey"),
      unavailable: needProject ?? here ?? files, run: () => openGroup("key") },
    { id: "member-left", group: t("people.project"), label: t("people.recordThatAGroupMember"), icon: UserMinus, keywords: t("people.removeMemberLeftDroppedLeave"),
      unavailable: needProject ?? here, run: () => openGroup(false) },
    { id: "combine", group: t("people.project"), label: t("people.combineACopyThatChanged"), icon: GitMerge, keywords: t("people.mergeCombineConflictBothChanged"),
      unavailable: here ?? files, run: () => { people?.receive().catch((e) => onProblem(failureText(e))); } },
  ];
}
