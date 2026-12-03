// What Folio can import, listed from the core's one list (`assets::IMPORTABLE`, use case R9), so
// the empty state, the import dialog's filter and the refusal message can never disagree.
import { useEffect, useState } from "react";
import type { SourcesApi } from "../data/sources.ts";
import { t, useT } from "../i18n/index.ts";

export function ImportTypes({ api }: { api?: SourcesApi | null | undefined }) {
  const t = useT();
  const [types, setTypes] = useState<{ label: string; extensions: string[] }[] | null>(null);
  useEffect(() => {
    let live = true;
    api?.importTypes?.().then((tx) => { if (live) setTypes(tx); }, () => {});
    return () => { live = false; };
  }, [api]);
  if (!types?.length) return null;
  return (
    <p className="fo-muted" data-import-types="">
      {t("shell.folioImports", { typesMapTx: types.map((tx) => `${tx.label} (${tx.extensions.map((e) => `.${e}`).join(", ")})`).join(", ") })}</p>
  );
}
