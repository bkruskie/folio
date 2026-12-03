// The theme choice (Match system / Light / Dark). The core saves it; the window applies what the
// core saved. Shown only when a core is connected that can save it.
import { useId, useSyncExternalStore } from "react";
import { appearanceSnapshot, chooseTheme, subscribeAppearance, type ThemePreference } from "./appearance.ts";
import { t, useT } from "../i18n/index.ts";
import "./layout.css";

const CHOICES: { value: ThemePreference; label: string }[] = [
  { value: "system", get label() { return t("shell.matchSystem"); } },
  { value: "light", get label() { return t("shell.light"); } },
  { value: "dark", get label() { return t("shell.dark"); } },
];

export function AppearanceMenu() {
  const t = useT();
  const s = useSyncExternalStore(subscribeAppearance, appearanceSnapshot, appearanceSnapshot);
  const id = useId();
  if (!s.canSave || !s.saved) return null;
  return (
    <span className="fo-appearance">
      <label htmlFor={id} className="fo-muted">{t("shell.theme")}</label>
      <select id={id} value={s.saved.theme} onChange={(e) => void chooseTheme(e.target.value as ThemePreference)}>
        {CHOICES.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}
      </select>
      {s.problem ? <span role="alert" className="fo-appearance-problem">{s.problem}</span> : null}
    </span>
  );
}
