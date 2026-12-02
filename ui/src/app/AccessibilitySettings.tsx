// Settings › Accessibility: text size (interface and paper view), contrast, theme, motion, an
// easier-to-read typeface, underlined links and larger click targets. Each change applies at once
// and is announced; nothing here changes a paper or an export. Theme and motion are saved by the
// core (appearance.ts); the rest is this window's presentation (a11y.ts).
import { useId, useSyncExternalStore, type ReactNode } from "react";
import { Dialog as AriaDialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { A11Y_DEFAULTS, PAPER_SCALES, UI_SCALES, resetA11y, setA11y, useA11y, type A11yPrefs } from "./a11y.ts";
import { appearanceSnapshot, chooseMotion, chooseTheme, subscribeAppearance, type MotionPreference, type ThemePreference } from "./appearance.ts";
import { announce } from "../components/guide.tsx";
import "./guide.css";
// The easier-to-read typeface ships with Folio (OFL-1.1); the browser loads a file only when the
// typeface is chosen.
import "@fontsource/atkinson-hyperlegible/400.css";
import "@fontsource/atkinson-hyperlegible/700.css";

const pct = (v: number) => `${Math.round(v * 100)}%`;

export function AccessibilitySettings({ open, onClose }: { open: boolean; onClose: () => void }) {
  const p = useA11y();
  const look = useSyncExternalStore(subscribeAppearance, appearanceSnapshot, appearanceSnapshot);
  const change = (next: Partial<A11yPrefs>, said: string) => { setA11y(next); announce(said); };
  return (
    <ModalOverlay className="bp-modal-overlay" isOpen={open} isDismissable onOpenChange={(o) => { if (!o) onClose(); }}>
      <Modal className="bp-modal">
        <AriaDialog className="bp-dialog fo-a11y">
          <div className="bp-dialog-plate"><Heading slot="title">Accessibility</Heading></div>
          <div className="bp-dialog-body fo-a11y-body">
            <p className="fo-muted">These change how Folio looks on this computer only. Your paper and its exports keep their own fonts and sizes.</p>

            <Choice legend="Interface text size" value={String(p.uiScale)}
              options={UI_SCALES.map((v) => [String(v), v === 1 ? "100% (as designed)" : pct(v)])}
              onChange={(v) => change({ uiScale: Number(v) }, `Interface text size ${pct(Number(v))}.`)} />
            <Choice legend="Paper and source page text size (on screen)" value={String(p.paperScale)}
              options={PAPER_SCALES.map((v) => [String(v), v === 1 ? "100%" : pct(v)])}
              onChange={(v) => change({ paperScale: Number(v) }, `Page text size ${pct(Number(v))}.`)} />

            <Radios legend="Contrast" value={p.contrast} onChange={(v) => change({ contrast: v as A11yPrefs["contrast"] }, v === "high" ? "High contrast on." : v === "standard" ? "Standard contrast." : "Contrast follows your system.")}
              options={[["system", "Match system", "High contrast when your system asks for more contrast"], ["standard", "Standard", ""], ["high", "High contrast", "Black on white (or white on black in the dark theme); all text at 7:1 or more"]]} />

            {look.canSave && look.saved ? <>
              <Radios legend="Theme" value={look.saved.theme} onChange={(v) => { void chooseTheme(v as ThemePreference); announce(`Theme: ${v === "system" ? "match system" : v}.`); }}
                options={[["system", "Match system", ""], ["light", "Light", ""], ["dark", "Dark", ""]]} />
              <Radios legend="Motion" value={look.saved.motion} onChange={(v) => { void chooseMotion(v as MotionPreference); announce(`Motion: ${v}.`); }}
                options={[["system", "Match system", "Reduced when your system asks for less motion"], ["full", "Full", ""], ["reduced", "Reduced", "Only small changes of state"], ["off", "Off", "Nothing moves"]]} />
              {look.problem ? <p role="alert" className="fo-appearance-problem">{look.problem}</p> : null}
            </> : <p className="fo-muted">Theme and motion follow your system here (they are saved by the Folio core, which is not connected).</p>}

            <Radios legend="Typeface" value={p.font} onChange={(v) => change({ font: v as A11yPrefs["font"] }, v === "hyperlegible" ? "Atkinson Hyperlegible typeface on." : "Standard typeface.")}
              options={[["standard", "Standard", ""], ["hyperlegible", "Atkinson Hyperlegible", "Designed for low vision; letters that are easy to tell apart (b d p q, I l 1, O 0). Many dyslexic readers find it easier"]]} />
            <Check label="Use it on the paper and source pages too (on screen only; exports keep the paper's fonts)" checked={p.fontInPaper}
              disabled={p.font !== "hyperlegible"} why="Choose Atkinson Hyperlegible first."
              onChange={(v) => change({ fontInPaper: v }, v ? "Pages use the easier typeface on screen." : "Pages use their own fonts.")} />
            <Check label="Underline every link" checked={p.underlineLinks} onChange={(v) => change({ underlineLinks: v }, v ? "Links underlined." : "Links as designed.")} />
            <Check label="Larger click targets (at least 44 pixels)" checked={p.largeTargets} onChange={(v) => change({ largeTargets: v }, v ? "Larger click targets." : "Standard click targets.")} />
          </div>
          <div className="bp-dialog-actions">
            <button type="button" className="fo-secondary" disabled={JSON.stringify(p) === JSON.stringify(A11Y_DEFAULTS)}
              onClick={() => { resetA11y(); announce("Accessibility settings back to their defaults."); }}>Reset to defaults</button>
            <button type="button" className="fo-primary" onClick={onClose}>Done</button>
          </div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

function Choice({ legend, value, options, onChange }: { legend: string; value: string; options: [string, string][]; onChange: (v: string) => void }) {
  const id = useId();
  return (
    <div className="fo-a11y-row">
      <label htmlFor={id}>{legend}</label>
      <select id={id} value={value} onChange={(e) => onChange(e.target.value)}>
        {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
    </div>
  );
}

function Radios({ legend, value, options, onChange }: { legend: string; value: string; options: [string, string, string][]; onChange: (v: string) => void }) {
  const name = useId();
  return (
    <fieldset className="fo-a11y-set">
      <legend>{legend}</legend>
      {options.map(([v, l, hint]) => (
        <label key={v} className="fo-a11y-radio">
          <input type="radio" name={name} value={v} checked={value === v} onChange={() => onChange(v)} />
          <span>{l}{hint ? <span className="fo-muted"> — {hint}</span> : null}</span>
        </label>
      ))}
    </fieldset>
  );
}

function Check({ label, checked, onChange, disabled, why }: { label: ReactNode; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; why?: string }) {
  const id = useId();
  return (
    <div className="fo-a11y-check">
      <input id={id} type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)}
        {...(disabled && why ? { "aria-describedby": `${id}-why` } : {})} />
      <label htmlFor={id}>{label}</label>
      {disabled && why ? <span id={`${id}-why`} className="fo-muted"> ({why})</span> : null}
    </div>
  );
}
