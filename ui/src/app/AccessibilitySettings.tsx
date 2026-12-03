// Settings: the interface language (LanguageSettings.tsx), then accessibility: text size (interface and paper view), contrast, theme, motion, an
// easier-to-read typeface, underlined links and larger click targets. Each change applies at once
// and is announced; nothing here changes a paper or an export. Theme and motion are saved by the
// core (appearance.ts); the rest is this window's presentation (a11y.ts).
import { useId, useSyncExternalStore, type ReactNode } from "react";
import { Dialog as AriaDialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { A11Y_DEFAULTS, PAPER_SCALES, UI_SCALES, resetA11y, setA11y, useA11y, type A11yPrefs } from "./a11y.ts";
import { appearanceSnapshot, chooseMotion, chooseTheme, subscribeAppearance, type MotionPreference, type ThemePreference } from "./appearance.ts";
import { announce } from "../components/guide.tsx";
import { useT } from "../i18n/index.ts";
import { LanguageSettings } from "./LanguageSettings.tsx";
import "./guide.css";
// The easier-to-read typeface ships with Folio (OFL-1.1); the browser loads a file only when the
// typeface is chosen.
import "@fontsource/atkinson-hyperlegible/400.css";
import "@fontsource/atkinson-hyperlegible/700.css";

const pct = (v: number) => `${Math.round(v * 100)}%`;

export function AccessibilitySettings({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const p = useA11y();
  const look = useSyncExternalStore(subscribeAppearance, appearanceSnapshot, appearanceSnapshot);
  const change = (next: Partial<A11yPrefs>, said: string) => { setA11y(next); announce(said); };
  return (
    <ModalOverlay className="bp-modal-overlay" isOpen={open} isDismissable onOpenChange={(o) => { if (!o) onClose(); }}>
      <Modal className="bp-modal">
        <AriaDialog className="bp-dialog fo-a11y">
          <div className="bp-dialog-plate"><Heading slot="title">{t("settings.accessibility")}</Heading></div>
          <div className="bp-dialog-body fo-a11y-body">
            <LanguageSettings />
            <h3 className="fo-a11y-head">{t("settings.lookAndFeel")}</h3>
            <p className="fo-muted">{t("settings.theseChangeHowFolioLooks")}</p>

            <Choice legend={t("settings.interfaceTextSize")} value={String(p.uiScale)}
              options={UI_SCALES.map((v) => [String(v), v === 1 ? t("settings.asDesigned") : pct(v)])}
              onChange={(v) => change({ uiScale: Number(v) }, t("settings.saidInterfaceSize", { size: pct(Number(v)) }))} />
            <Choice legend={t("settings.paperAndSourcePageText")} value={String(p.paperScale)}
              options={PAPER_SCALES.map((v) => [String(v), pct(v)])}
              onChange={(v) => change({ paperScale: Number(v) }, t("settings.saidPageSize", { size: pct(Number(v)) }))} />

            <Radios legend={t("settings.contrast")} value={p.contrast} onChange={(v) => change({ contrast: v as A11yPrefs["contrast"] }, t("settings.saidContrast", { contrast: v }))}
              options={[["system", t("settings.matchSystem"), t("settings.contrastSystemHint")], ["standard", t("settings.standard"), ""], ["high", t("settings.highContrast"), t("settings.highContrastHint")]]} />

            {look.canSave && look.saved ? <>
              <Radios legend={t("settings.themeLegend")} value={look.saved.theme} onChange={(v) => { void chooseTheme(v as ThemePreference); announce(t("settings.theme", { theme: v })); }}
                options={[["system", t("settings.matchSystem"), ""], ["light", t("settings.light"), ""], ["dark", t("settings.dark"), ""]]} />
              <Radios legend={t("settings.motionLegend")} value={look.saved.motion} onChange={(v) => { void chooseMotion(v as MotionPreference); announce(t("settings.motion", { motion: v })); }}
                options={[["system", t("settings.matchSystem"), t("settings.motionSystemHint")], ["full", t("settings.motionFull"), ""], ["reduced", t("settings.motionReduced"), t("settings.motionReducedHint")], ["off", t("settings.motionOff"), t("settings.motionOffHint")]]} />
              {look.problem ? <p role="alert" className="fo-appearance-problem">{look.problem}</p> : null}
            </> : <p className="fo-muted">{t("settings.themeAndMotionFollowYour")}</p>}

            <Radios legend={t("settings.typeface")} value={p.font} onChange={(v) => change({ font: v as A11yPrefs["font"] }, v === "hyperlegible" ? t("settings.saidHyperlegible") : t("settings.saidStandardTypeface"))}
              options={[["standard", t("settings.standard"), ""], ["hyperlegible", t("settings.atkinsonHyperlegible"), t("settings.hyperlegibleHint")]]} />
            <Check label={t("settings.useItOnThePaper")} checked={p.fontInPaper}
              disabled={p.font !== "hyperlegible"} why={t("settings.chooseAtkinsonHyperlegibleFirst")}
              onChange={(v) => change({ fontInPaper: v }, v ? t("settings.saidPagesEasier") : t("settings.saidPagesOwn"))} />
            <Check label={t("settings.underlineEveryLink")} checked={p.underlineLinks} onChange={(v) => change({ underlineLinks: v }, v ? t("settings.saidLinksUnderlined") : t("settings.saidLinksAsDesigned"))} />
            <Check label={t("settings.largerClickTargetsAtLeast")} checked={p.largeTargets} onChange={(v) => change({ largeTargets: v }, v ? t("settings.saidLargerTargets") : t("settings.saidStandardTargets"))} />
          </div>
          <div className="bp-dialog-actions">
            <button type="button" className="fo-secondary" disabled={JSON.stringify(p) === JSON.stringify(A11Y_DEFAULTS)}
              onClick={() => { resetA11y(); announce(t("settings.accessibilitySettingsBackToTheir")); }}>{t("settings.resetToDefaults")}</button>
            <button type="button" className="fo-primary" onClick={onClose}>{t("settings.done")}</button>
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
