// Small shared readings of sources for the Source Manager and the style-change preview.
import type { Author } from "../../contracts/Author";
import type { HighlightColour } from "../../contracts/HighlightColour";
import type { HighlightMeaning } from "../../contracts/HighlightMeaning";
import type { ManagedSource } from "../../contracts/ManagedSource";
import type { SourceView } from "../../contracts/SourceView";
import { useEffect, useState } from "react";
import { sourceMgrApi } from "../../data/sourcemgr.ts";
import { formatList, t } from "../../i18n/index.ts";

/** A source's title, or the catalogue's "[no title]". */
export const titleOf = (s: SourceView | null | undefined): string => s?.fields.title?.trim() || t("srcmgr.noTitle");

/** "Lindqvist", "Lindqvist and Okafor", "Lindqvist et al." */
export function authorsShort(a: Author[]): string {
  if (!a.length) return "";
  if (a.length > 2) return t("srcmgr.etAl", { name: a[0]!.family });
  return formatList(a.map((x) => x.family));
}

/** How many of the six steps are done. */
export const stepsDone = (m: ManagedSource): number => m.steps.filter((s) => s.status === "done").length;

export const COLOURS: HighlightColour[] = ["gold", "sage", "sky", "rose", "lilac"];

/** What a colour means: the student's name for it, or Folio's default in the interface language. */
export function meaningOf(meanings: HighlightMeaning[], c: HighlightColour): string {
  const m = meanings.find((x) => x.colour === c);
  return m?.name || t("srcmgr.meaningDefault", { key: m?.default_key ?? DEFAULT_KEY[c] });
}
const DEFAULT_KEY: Record<HighlightColour, string> = { gold: "key_point", sage: "agree", sky: "question", rose: "disagree", lilac: "definition" };

/** The project's highlight meanings, kept up to date (empty where the Source Manager's core is not
 *  available; colours then go by Folio's default meanings). */
export function useMeanings(): HighlightMeaning[] {
  const [m, setM] = useState<HighlightMeaning[]>([]);
  useEffect(() => {
    const api = sourceMgrApi();
    if (!api) return;
    const load = () => { api.meanings().then(setM, () => {}); };
    load();
    const stop = api.watch(load);
    return () => stop();
  }, []);
  return m;
}
