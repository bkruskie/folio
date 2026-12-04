// Highlight meanings (ADR-0067): what each of the five colours means in this project. Folio's
// defaults are key point, agree, disagree, question and definition; the student renames any of
// them (kept per project, recorded). An empty name goes back to the default.
import { useEffect, useState } from "react";
import type { HighlightColour } from "../../contracts/HighlightColour";
import type { HighlightMeaning } from "../../contracts/HighlightMeaning";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { failureText } from "../../data/transport.ts";
import { useT } from "../../i18n/index.ts";
import { Dialog } from "../paper/LayoutBar.tsx";
import { COLOURS } from "./words.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";

export function MeaningsDialog({ api, projectId, onClose, onSaved }: {
  api: SourceMgrApi; projectId: string; onClose: () => void; onSaved?: (m: HighlightMeaning[]) => void;
}) {
  const t = useT();
  const [list, setList] = useState<HighlightMeaning[] | null>(null);
  const [names, setNames] = useState<Record<HighlightColour, string>>({ gold: "", sage: "", sky: "", rose: "", lilac: "" });
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    api.meanings().then((m) => { setList(m); setNames(Object.fromEntries(m.map((x) => [x.colour, x.name])) as Record<HighlightColour, string>); }, (e) => setProblem(failureText(e)));
  }, [api]);
  const submit = async () => {
    try {
      const saved = await api.setMeanings(projectId, COLOURS.map((c) => ({ colour: c, name: names[c].trim() })));
      onSaved?.(saved);
      onClose();
    } catch (e) { setProblem(failureText(e)); }
  };
  return (
    <Dialog title={t("srcmgr.meaningsTitle")} onClose={onClose} onSubmit={submit} submit={t("srcmgr.save")} error={problem}>
      <p className="fo-muted">{t("srcmgr.meaningsIntro")} <InfoTip title={t("srcmgr.meaningsTitle")} text={t("srcmgr.meaningsIntro")} anchor="highlight-meanings" /></p>
      {list ? (
        <div className="fo-sm-meanings">
          {COLOURS.map((c, i) => {
            const d = list.find((x) => x.colour === c)?.default_key ?? "";
            return (
              <label key={c} className="fo-field fo-field-inline">
                <span><span className="fo-swatch" data-colour={c} aria-hidden="true" /> {t("srcmgr.colour", { colour: c })}</span>
                <input value={names[c]} maxLength={40} autoFocus={i === 0} placeholder={t("srcmgr.meaningDefault", { key: d })}
                  aria-label={t("srcmgr.meaningFor", { colour: t("srcmgr.colour", { colour: c }) })}
                  onChange={(e) => setNames((n) => ({ ...n, [c]: e.target.value }))} />
              </label>
            );
          })}
        </div>
      ) : <p className="fo-muted">{t("srcmgr.loading")}</p>}
    </Dialog>
  );
}
