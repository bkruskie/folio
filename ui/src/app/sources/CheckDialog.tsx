// Check several sources at once (ADR-0066): for each chosen source, the details not checked yet,
// each a box the student ticks after comparing it with the original. Nothing is ticked for them;
// each source is marked with `source.verify` (recorded), one after another.
import { useState } from "react";
import type { SourceView } from "../../contracts/SourceView";
import type { ResearchApi } from "../../data/research.ts";
import { failureText } from "../../data/transport.ts";
import { useT } from "../../i18n/index.ts";
import { Dialog } from "../paper/LayoutBar.tsx";
import { authorsShort, titleOf } from "./words.ts";

const value = (s: SourceView, f: string): string => {
  if (f === "authors") return authorsShort(s.fields.authors);
  const v = (s.fields as Record<string, unknown>)[f];
  return typeof v === "string" ? v : "";
};

export function CheckDialog({ research, projectId, sources, onClose, onDone }: {
  research: ResearchApi; projectId: string; sources: SourceView[]; onClose: () => void; onDone: (message: string) => void;
}) {
  const t = useT();
  const open = sources.map((s) => ({ s, fields: s.field_states.filter((x) => !x.verified).map((x) => x.field) }));
  const [ticked, setTicked] = useState<Record<string, Set<string>>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const total = Object.values(ticked).reduce((n, x) => n + x.size, 0);
  const tick = (id: string, f: string, on: boolean) => setTicked((m) => { const n = new Set(m[id] ?? []); if (on) n.add(f); else n.delete(f); return { ...m, [id]: n }; });
  const submit = async () => {
    if (!total) { setProblem(t("srcmgr.checkNothing")); return; }
    let done = 0;
    try {
      for (const { s } of open) {
        const f = [...(ticked[s.id] ?? [])];
        if (f.length) { await research.verifySource(projectId, s, f, true); done += f.length; }
      }
      onDone(t("srcmgr.checkedN", { count: done }));
    } catch (e) { setProblem(`${failureText(e)} ${t("srcmgr.checkedSoFar", { count: done })}`); }
  };
  return (
    <Dialog title={t("srcmgr.checkTitle")} onClose={onClose} onSubmit={submit} submit={t("srcmgr.markChecked", { count: total })} error={problem}>
      <p className="fo-muted">{t("srcmgr.checkIntro")}</p>
      <div className="fo-sm-checklist">
        {open.map(({ s, fields }) => (
          <fieldset key={s.id}><legend>{titleOf(s)}</legend>
            {fields.length ? fields.map((f) => (
              <label key={f} className="fo-check"><input type="checkbox" checked={ticked[s.id]?.has(f) ?? false} onChange={(e) => tick(s.id, f, e.target.checked)} />
                <span><strong>{t("srcmgr.fieldName", { field: f })}</strong> {value(s, f)}</span></label>
            )) : <p className="fo-muted">{t("srcmgr.allChecked")}</p>}
            {fields.length > 1 ? <button type="button" className="fo-quiet" onClick={() => setTicked((m) => ({ ...m, [s.id]: new Set(fields) }))}>{t("srcmgr.tickAll")}</button> : null}
          </fieldset>
        ))}
      </div>
    </Dialog>
  );
}
