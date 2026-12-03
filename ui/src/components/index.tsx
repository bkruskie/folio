// Core component library, first set (T1.9). Built on React Aria for keyboard, focus and
// screen-reader behaviour; styled only with tokens; no motion except through the motion manager.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Button as AriaButton, Dialog as AriaDialog, Heading, Input, Label, Modal, ModalOverlay, Text, TextField as AriaTextField } from "react-aria-components";
import { AlertOctagon, AlertTriangle, CheckCircle2, CircleDashed, Info, X } from "lucide-react";
import { motion } from "../motion/manager.ts";
import { t, useT } from "../i18n/index.ts";
import "./components.css";

/* ------------------------------------------------------------------ Button */

export interface ButtonProps {
  children: ReactNode;
  onPress?: () => void;
  variant?: "primary" | "secondary" | "ghost" | "danger";
  /** Disabled controls must say why (Stage 2: "no inert UI"). */
  disabledReason?: string | undefined;
  isPending?: boolean;
  "aria-label"?: string;
}

export function Button({ children, onPress, variant = "secondary", disabledReason, isPending, ...rest }: ButtonProps) {
  const t = useT();
  const reasonId = useId();
  const disabled = Boolean(disabledReason) || Boolean(isPending);
  return (
    <span className="bp-button-wrap" {...(disabledReason ? { title: disabledReason } : {})}>
      <AriaButton
        className={`bp-button bp-button--${variant}`}
        isDisabled={disabled}
        {...(onPress ? { onPress } : {})}
        {...(disabledReason ? { "aria-describedby": reasonId } : {})}
        {...(rest["aria-label"] ? { "aria-label": rest["aria-label"] } : {})}
      >
        <span className="bp-button-content">{isPending ? t("ui.working") : children}</span>
      </AriaButton>
      {disabledReason ? (
        <span id={reasonId} className="bp-sr-only">{disabledReason}</span>
      ) : null}
    </span>
  );
}

/* -------------------------------------------------------------- StatusChip */

export type Status = "success" | "warning" | "danger" | "info" | "neutral" | "proposed";
const statusIcon: Record<Status, ReactNode> = {
  success: <CheckCircle2 size={12} aria-hidden />,
  warning: <AlertTriangle size={12} aria-hidden />,
  danger: <AlertOctagon size={12} aria-hidden />,
  info: <Info size={12} aria-hidden />,
  neutral: null,
  proposed: <CircleDashed size={12} aria-hidden />,
};

/** Status is always icon + text, never colour alone. */
export function StatusChip({ status, label }: { status: Status; label: string }) {
  const t = useT();
  return (
    <span className={`bp-chip bp-chip--${status}`}>
      {statusIcon[status]}
      {label}
    </span>
  );
}

/* --------------------------------------------------------- ActivityIndicator */

export interface ActivityIndicatorProps {
  label: string;
  /** Determinate only when a real total exists. */
  done?: number;
  total?: number;
  /** Increments when a real event arrives (e.g. a token batch). The tick never moves on its own. */
  eventCount?: number;
}

const TICKS = 6;

export function ActivityIndicator({ label, done, total, eventCount = 0 }: ActivityIndicatorProps) {
  const t = useT();
  const tickRef = useRef<HTMLSpanElement>(null);
  const last = useRef(eventCount);
  useEffect(() => {
    if (eventCount !== last.current && tickRef.current) motion.play(tickRef.current, "activity.tick");
    last.current = eventCount;
  }, [eventCount]);

  if (typeof total === "number" && total > 0 && typeof done === "number") {
    const pct = Math.min(100, Math.round((done / total) * 100));
    return (
      <span className="bp-activity">
        <span role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={total} aria-valuenow={done}
          aria-valuetext={t("ui.of", { done, total })} className="bp-activity-bar">
          <span className="bp-activity-fill" style={{ width: `${pct}%` }} />
        </span>
        <span>{label} · {t("ui.of", { done, total })}</span>
      </span>
    );
  }
  const on = eventCount % TICKS;
  return (
    <span className="bp-activity" role="status" aria-label={t("ui.working2", { label })}>
      <span className="bp-activity-ticks" ref={tickRef} aria-hidden>
        {Array.from({ length: TICKS }, (_, i) => (
          <span key={i} className="bp-activity-tick" {...(i === on ? { "data-on": "" } : {})} />
        ))}
      </span>
      <span>{t("ui.working3", { label })}</span>
    </span>
  );
}

/* ------------------------------------------------------------------- Toasts */

export type ToastKind = "confirmation" | "outcome" | "failure";
export interface ToastItem { id: string; kind: ToastKind; title: string; detail?: string }

/** Confirmations auto-dismiss after 4 s (paused while hovered or focused); failures stay until dismissed. */
export function ToastStack({ toasts, onDismiss }: { toasts: ToastItem[]; onDismiss: (id: string) => void }) {
  return (
    <div className="bp-toasts">
      {toasts.map((tx) => <Toast key={tx.id} toast={tx} onDismiss={onDismiss} />)}
    </div>
  );
}

const TOAST_WORD: Record<ToastKind, string> = { get confirmation() { return t("ui.done"); }, get outcome() { return t("ui.result"); }, get failure() { return t("ui.problem"); } };

/** A short word on a tinted tag. The word carries the meaning; the tint only repeats it. */
export function Tag({ tone = "neutral", children, className }: { tone?: "ok" | "warn" | "danger" | "info" | "neutral"; children: ReactNode; className?: string }) {
  return <span className={`fo-tag ${className ?? ""}`.trim()} data-tone={tone}>{children}</span>;
}

function Toast({ toast, onDismiss }: { toast: ToastItem; onDismiss: (id: string) => void }) {
  const t = useT();
  const ref = useRef<HTMLDivElement>(null);
  const [paused, setPaused] = useState(false);
  useEffect(() => { if (ref.current) motion.play(ref.current, "toast.enter"); }, []);
  useEffect(() => {
    if (toast.kind !== "confirmation" || paused) return;
    const tx = setTimeout(() => onDismiss(toast.id), 4000);
    return () => clearTimeout(tx);
  }, [toast, paused, onDismiss]);
  // The tag says what kind of message this is in a word; the title says what happened.
  const word = TOAST_WORD[toast.kind];
  const tone = toast.kind === "failure" ? "danger" : toast.kind === "confirmation" ? "ok" : "info";
  return (
    <div ref={ref} className="bp-toast" data-kind={toast.kind} role={toast.kind === "failure" ? "alert" : "status"}
      onMouseEnter={() => setPaused(true)} onMouseLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)} onBlur={() => setPaused(false)}>
      <Tag tone={tone} className="bp-toast-lamp">{word}</Tag>
      <div className="bp-toast-body">
        <div className="bp-toast-title">{toast.title}</div>
        {toast.detail ? <div className="bp-toast-detail">{toast.detail}</div> : null}
      </div>
      <AriaButton className="bp-button bp-button--ghost bp-toast-dismiss" aria-label={t("ui.dismissNotification")} onPress={() => onDismiss(toast.id)}>
        <X size={14} aria-hidden />
      </AriaButton>
    </div>
  );
}

/* ------------------------------------------------------------------- Dialog */

export interface DialogProps {
  title: string;
  isOpen: boolean;
  onClose: () => void;
  children: ReactNode;
  actions: ReactNode;
  /** For a dialog whose main action removes or overwrites something: what it does, in words.
   *  Shown as a tag in the header, so the danger is never carried by colour alone. */
  caution?: string;
}

/** Modal dialog: focus is trapped, Escape closes, focus returns to the trigger. One housing for
 *  every dialog: a header plate with the title, the body in a well, the actions on a bottom plate. */
export function Dialog({ title, isOpen, onClose, children, actions, caution }: DialogProps) {
  const t = useT();
  return (
    <ModalOverlay className="bp-modal-overlay" isOpen={isOpen} onOpenChange={(o) => { if (!o) onClose(); }} isDismissable>
      <Modal className="bp-modal">
        <AriaDialog className="bp-dialog" {...(caution ? { "data-tone": "danger" } : {})}>
          <div className="bp-dialog-plate">
            <Heading slot="title">{title}</Heading>
            {caution ? <Tag tone="danger" className="bp-dialog-caution">{caution}</Tag> : null}
          </div>
          <div className="bp-dialog-body">{children}</div>
          <div className="bp-dialog-actions">
            <span className="bp-dialog-hint" aria-hidden><kbd className="bp-keycap">Esc</kbd> {t("ui.closes")}</span>
            {actions}
          </div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

/** A key on the keyboard, drawn as a key cap. */
export function KeyHint({ children }: { children: ReactNode }) {
  return <kbd className="bp-keycap">{children}</kbd>;
}

/* ---------------------------------------------------------------- TextField */

export interface TextFieldProps {
  label: string;
  value: string;
  onChange: (v: string) => void;
  description?: string;
  /** Shown and announced when set; the field is marked invalid. */
  error?: string | null;
  maxLength?: number;
  autoFocus?: boolean;
  /** Enter key submits (single-line fields in dialogs). */
  onSubmit?: () => void;
}

export function TextField({ label, value, onChange, description, error, maxLength, autoFocus, onSubmit }: TextFieldProps) {
  return (
    <AriaTextField className="bp-field" value={value} onChange={onChange} isInvalid={Boolean(error)}
      {...(maxLength ? { maxLength } : {})} {...(autoFocus ? { autoFocus } : {})}>
      <Label className="bp-field-label">{label}</Label>
      <Input className="bp-field-input" onKeyDown={(e) => { if (e.key === "Enter" && onSubmit) { e.preventDefault(); onSubmit(); } }} />
      {description ? <Text slot="description" className="bp-field-description">{description}</Text> : null}
      {error ? <Text slot="errorMessage" className="bp-field-error">{error}</Text> : null}
    </AriaTextField>
  );
}

/* ------------------------------------------------------- RegistrationMarks */

/** Four corner ticks marking focus or selection. Decorative; state is also exposed semantically. */
export function RegistrationMarks() {
  return <span className="bp-marks" aria-hidden><i /><i /><i /><i /></span>;
}


