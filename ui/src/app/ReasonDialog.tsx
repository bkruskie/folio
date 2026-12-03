// An accessible dialog asking for a short reason (replaces window.prompt, which screen readers
// and keyboard users meet as a bare browser box). Focus is trapped, Escape cancels, focus returns.
import { useState } from "react";
import { Button, Dialog, TextField } from "../components/index.tsx";
import { t, useT } from "../i18n/index.ts";

export function ReasonDialog({ title, label, description, confirm, required, isOpen, onCancel, onConfirm }: {
  title: string; label: string; description?: string; confirm: string; required: boolean;
  isOpen: boolean; onCancel: () => void; onConfirm: (reason: string) => void;
}) {
  const t = useT();
  const [text, setText] = useState("");
  const [tried, setTried] = useState(false);
  const missing = required && !text.trim();
  const done = () => { if (missing) { setTried(true); return; } const r = text.trim(); setText(""); setTried(false); onConfirm(r); };
  const cancel = () => { setText(""); setTried(false); onCancel(); };
  return (
    <Dialog title={title} isOpen={isOpen} onClose={cancel}
      actions={<><Button onPress={cancel}>{t("shell.cancel")}</Button><Button variant="primary" onPress={done}>{confirm}</Button></>}>
      <TextField label={label} value={text} onChange={setText} maxLength={500} autoFocus onSubmit={done}
        {...(description ? { description } : {})} error={tried && missing ? t("shell.giveAReasonSoThe") : null} />
    </Dialog>
  );
}
