// How checkpoints join the window (audit 2026-12, O3): the command palette entry. App.tsx only
// mounts the dialog.
import { Stamp } from "lucide-react";
import type { IntegrityApi } from "../../data/integrity.ts";
import type { Command } from "../commands.ts";

export function checkpointCommands({ integrity, needProject, open }: {
  integrity: IntegrityApi | null | undefined;
  needProject: string | undefined;
  open: () => void;
}): Command[] {
  return [
    { id: "checkpoint", group: "Project", label: "Checkpoint for my instructor…", icon: Stamp,
      keywords: "fingerprint record hand in proof integrity milestone anchor",
      unavailable: needProject ?? (integrity ? undefined : "Not available here."), run: open },
  ];
}
