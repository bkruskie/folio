// How checkpoints join the window (audit 2026-12, O3): the command palette entry. App.tsx only
// mounts the dialog.
import { Stamp } from "lucide-react";
import type { IntegrityApi } from "../../data/integrity.ts";
import type { Command } from "../commands.ts";
import { t, useT } from "../../i18n/index.ts";

export function checkpointCommands({ integrity, needProject, open }: {
  integrity: IntegrityApi | null | undefined;
  needProject: string | undefined;
  open: () => void;
}): Command[] {
  return [
    { id: "checkpoint", group: t("integrity.project"), label: t("integrity.checkpointForMyInstructor2"), icon: Stamp,
      keywords: t("integrity.fingerprintRecordHandInProof"),
      unavailable: needProject ?? (integrity ? undefined : t("integrity.notAvailableHere")), run: open },
  ];
}
