// Settings › Language (ADR-0063): the language Folio speaks to the student in. It is kept on this
// computer (like the accessibility settings) and follows the system's language until one is
// chosen. The paper's own language, which drives spelling and grammar, is a separate setting of
// each paper (Writing check › English); Folio's grammar engine checks English only today.
import { useId, useSyncExternalStore } from "react";
import { announce } from "../components/guide.tsx";
import { LOCALES, localeChoice, setLocale, subscribeLocale, systemLocale, t, useLocale } from "../i18n/index.ts";

export const LANGUAGE_SELECT_ID = "fo-interface-language";

/** `selectId`: the field's id (File › Options › Language uses its own, so the two never clash);
 *  `heading`: false where the page already names the section. */
export function LanguageSettings({ selectId = LANGUAGE_SELECT_ID, heading = true }: { selectId?: string; heading?: boolean } = {}) {
  const current = useLocale();
  const choice = useSyncExternalStore(subscribeLocale, localeChoice, localeChoice);
  const hint = useId();
  const system = LOCALES.find((l) => l.id === systemLocale())!;
  const shown = LOCALES.filter((l) => !l.testing || import.meta.env.DEV || l.id === current.id);
  return (
    <section className="fo-a11y-lang" {...(heading ? { "aria-labelledby": `${hint}-h` } : { "aria-label": t("settings.language") })}>
      {heading ? <h3 className="fo-a11y-head" id={`${hint}-h`}>{t("settings.language")}</h3> : null}
      <div className="fo-a11y-row">
        <label htmlFor={selectId}>{t("settings.interfaceLanguage")}</label>
        <select id={selectId} value={choice} aria-describedby={hint}
          onChange={(e) => { setLocale(e.target.value); announce(t("settings.saidLanguage", { name: LOCALES.find((l) => l.id === (e.target.value === "system" ? systemLocale() : e.target.value))!.name })); }}>
          <option value="system">{t("settings.languageSystem", { name: system.name })}</option>
          {shown.map((l) => <option key={l.id} value={l.id} lang={l.testing ? undefined : l.intl}>{l.name}</option>)}
        </select>
      </div>
      <p className="fo-muted" id={hint}>{t("settings.languageHint")}</p>
    </section>
  );
}
