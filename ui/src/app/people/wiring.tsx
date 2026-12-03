// How group work joins the window (ADR-0059): its command palette entries. Kept here so App.tsx
// only mounts the dialogs.
import { FolderInput, GitMerge, KeyRound, Send, UserMinus, Users } from "lucide-react";
import type { PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import type { Command } from "../commands.ts";

export function groupCommands({ people, needProject, openGroup, onProblem }: {
  people: PeopleApi | null | undefined;
  needProject: string | undefined;
  /** `true`: on the pass-it-on form; `"key"`: asking to make a new key (ADR-0060). */
  openGroup: (mode: boolean | "key") => void;
  onProblem: (t: string) => void;
}): Command[] {
  const here = people ? undefined : "Not available here.";
  const files = people?.canUseFiles ? undefined : "Hand-offs need the Folio desktop app.";
  return [
    { id: "group", group: "Project", label: "Group: members and hand-offs", icon: Users, keywords: "team members collaborate partner fingerprint key who did what",
      unavailable: needProject ?? here, run: () => openGroup(false) },
    { id: "pass-on", group: "Project", label: "Pass this project to a group member…", icon: Send, keywords: "hand off give send group partner share team",
      unavailable: needProject ?? here ?? files, run: () => openGroup(true) },
    { id: "receive", group: "Project", label: "Receive a project from a group member…", icon: FolderInput, keywords: "hand off take continue group partner import team",
      unavailable: here ?? files, run: () => { people?.receive().catch((e) => onProblem(failureText(e))); } },
    { id: "new-key", group: "Project", label: "Make a new key for group projects…", icon: KeyRound, keywords: "key rotate fingerprint security signature lost stolen compromised",
      unavailable: needProject ?? here ?? files, run: () => openGroup("key") },
    { id: "lost-key", group: "Project", label: "I lost my old key: continue as a member…", icon: KeyRound, keywords: "new laptop computer lost key replace stolen reinstall",
      unavailable: needProject ?? here ?? files, run: () => openGroup("key") },
    { id: "member-left", group: "Project", label: "Record that a group member left…", icon: UserMinus, keywords: "remove member left dropped leave group owner",
      unavailable: needProject ?? here, run: () => openGroup(false) },
    { id: "combine", group: "Project", label: "Combine a copy that changed at the same time as yours…", icon: GitMerge, keywords: "merge combine conflict both changed concurrent copies group",
      unavailable: here ?? files, run: () => { people?.receive().catch((e) => onProblem(failureText(e))); } },
  ];
}
