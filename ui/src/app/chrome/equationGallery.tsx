// The Equation tab's galleries, as Word's Structures: each kind of structure is a button showing
// its picture, opening tiles drawn by the equation renderer (KaTeX, the same as the paper), plus
// common equations, chemistry (mhchem's \ce, ADR-0072) and quantities with SI units (siunitx's
// \SI, \num). The LaTeX of every tile is in equationGallery.json, which the Rust tests also read
// to prove each one exports to Word, PDF and the web.
import { Atom, Ruler, Sigma, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import gallery from "./equationGallery.json";
import { renderTex } from "../paper/mathcode.ts";
import type { MenuEntry, RibbonItem } from "./Ribbon.tsx";
import { t, type MessageId } from "../../i18n/index.ts";
import "./gallery.css";

export interface GalleryGroup { id: string; icon: string; entries: { id: string; tex: string }[] }

export const STRUCTURES: GalleryGroup[] = gallery.structures;
export const COMMON: GalleryGroup = gallery.common;
export const CHEMISTRY: GalleryGroup = gallery.chemistry;
export const UNITS: GalleryGroup = gallery.units;

const cache = new Map<string, string>();
/** A small picture of some LaTeX, drawn as the paper draws it. */
export function TexPicture({ tex }: { tex: string }): ReactNode {
  let html = cache.get(tex);
  if (html === undefined) {
    html = renderTex(tex, false).html;
    cache.set(tex, html);
  }
  return <span className="fo-texpic" dangerouslySetInnerHTML={{ __html: html }} />;
}

const name = (group: string, entry?: string) => t((entry ? `mathsci.g.${group}.${entry}` : `mathsci.g.${group}`) as MessageId);

/** One gallery button: its picture, and its tiles (columns as Word's galleries). */
export function galleryMenu(g: GalleryGroup, use: (tex: string) => void, opts: { icon?: LucideIcon; columns?: number; picture?: boolean } = {}): RibbonItem {
  const entries = (): MenuEntry[] => g.entries.map((e) => ({ label: name(g.id, e.id), preview: <TexPicture tex={e.tex} />, run: () => use(e.tex) }));
  return {
    menu: `eq-g-${g.id}`, label: name(g.id), short: name(g.id), icon: opts.icon ?? Sigma, big: true, edits: true,
    ...(opts.picture === false ? {} : { picture: <TexPicture tex={g.icon} /> }),
    grid: opts.columns ?? (g.entries.length > 8 ? 4 : 3), entries,
  };
}

export const CHEM_ICON = Atom;
export const UNITS_ICON = Ruler;
