// Edit a source's details from the Source Manager (ADR-0067), for any source, with or without a
// file. A changed value becomes "typed by you" and unchecked (`source.update`); a checked value
// cannot change until its check is taken back (the core refuses it in words).
import { useState } from "react";
import type { Author } from "../../contracts/Author";
import type { SourceFields } from "../../contracts/SourceFields";
import type { SourceKind } from "../../contracts/SourceKind";
import type { SourceView } from "../../contracts/SourceView";
import type { ResearchApi } from "../../data/research.ts";
import { failureText } from "../../data/transport.ts";
import { useT } from "../../i18n/index.ts";
import { Dialog } from "../paper/LayoutBar.tsx";
import { titleOf } from "./words.ts";

const TEXT: (Exclude<keyof SourceFields, "authors">)[] = ["title", "issued", "container_title", "publisher", "volume", "issue", "pages", "edition", "doi", "isbn", "url", "retrieved"];
const KINDS: SourceKind[] = ["journal_article", "book", "book_chapter", "report", "web_page", "image", "personal", "dictionary_entry", "encyclopedia_entry", "social_post", "other"];

/** "Family, Given; Organisation" ⇄ authors. */
export const authorsText = (a: Author[]): string => a.map((x) => (x.given ? `${x.family}, ${x.given}` : x.family)).join("; ");
export function parseAuthors(s: string): Author[] {
  return s.split(";").map((p) => p.trim()).filter(Boolean).map((p) => {
    const [family, ...rest] = p.split(",");
    const given = rest.join(",").trim();
    return { family: family!.trim(), given: given || null };
  });
}

export function EditDialog({ research, projectId, source, onClose, onDone }: {
  research: ResearchApi; projectId: string; source: SourceView; onClose: () => void; onDone: (message: string) => void;
}) {
  const t = useT();
  const [kind, setKind] = useState<SourceKind>(source.kind);
  const [fields, setFields] = useState<SourceFields>({ ...source.fields });
  const [authors, setAuthors] = useState(authorsText(source.fields.authors));
  const [problem, setProblem] = useState<string | null>(null);
  const checked = new Set(source.field_states.filter((s) => s.verified).map((s) => s.field));
  const submit = async () => {
    try {
      const next: SourceFields = { ...fields, authors: parseAuthors(authors) };
      for (const k of TEXT) { const v = next[k]; if (typeof v === "string" && !v.trim()) (next as Record<string, unknown>)[k] = null; }
      await research.updateSource(projectId, source, kind, next);
      onDone(t("srcmgr.saved", { title: titleOf(source) }));
    } catch (e) { setProblem(failureText(e)); }
  };
  return (
    <Dialog title={t("srcmgr.editTitle", { title: titleOf(source) })} onClose={onClose} onSubmit={submit} submit={t("srcmgr.save")} error={problem}>
      <div className="fo-sm-edit">
        <label className="fo-field"><span>{t("srcmgr.colKind")}</span>
          <select value={kind} onChange={(e) => setKind(e.target.value as SourceKind)} autoFocus>
            {KINDS.map((k) => <option key={k} value={k}>{t("srcmgr.kind", { kind: k })}</option>)}
          </select></label>
        <label className="fo-field"><span>{t("srcmgr.fieldName", { field: "authors" })}{checked.has("authors") ? ` · ${t("srcmgr.isChecked")}` : ""}</span>
          <input value={authors} readOnly={checked.has("authors")} onChange={(e) => setAuthors(e.target.value)} placeholder={t("srcmgr.authorsHint")} /></label>
        {TEXT.map((k) => (
          <label key={k} className="fo-field"><span>{t("srcmgr.fieldName", { field: k })}{checked.has(k) ? ` · ${t("srcmgr.isChecked")}` : ""}</span>
            <input value={(fields[k] as string | null | undefined) ?? ""} readOnly={checked.has(k)} maxLength={1000}
              onChange={(e) => setFields((f) => ({ ...f, [k]: e.target.value }))} /></label>
        ))}
      </div>
      <p className="fo-muted">{t("srcmgr.editNote")}</p>
    </Dialog>
  );
}
