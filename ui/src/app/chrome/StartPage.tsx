// The start page when no project is open (ADR-0065), as Word's File › Home: new papers as tiles
// (blank, or set up for a citation style), the projects on this computer, opening and reviewing
// .folio files and receiving a project as buttons, Folio Capture's switch, and a compact welcome.
// No permanent sidebar and no ribbon: there is no paper yet.
import { cloneElement, isValidElement, useRef, useState, type ReactElement, type ReactNode } from "react";
import { BookOpen, FileText, FolderInput, FolderOpen, FolderSearch, GraduationCap, Microscope, Plus, ScrollText } from "lucide-react";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import { EmptyState, useRovingFocus } from "../../components/guide.tsx";
import { MoreMenu } from "../MoreMenu.tsx";
import { InfoTip } from "./InfoTip.tsx";
import { formatDate, t } from "../../i18n/index.ts";
import { RS } from "./ribbonStrings.ts";

export type StartStyle = "apa7" | "mla9" | "chicago17" | "ieee" | null;
const S = RS.start;

export interface StartPageProps {
  projects: ProjectSummary[];
  onOpen: (id: string) => void;
  onReview?: ((id: string) => void) | undefined;
  onCreate: (name: string, style: StartStyle) => Promise<void>;
  onOpenFile?: (() => void) | undefined;
  onReviewFile?: (() => void) | undefined;
  /** Review several .folio files: the class review (ADR-0071). */
  onReviewSeveral?: (() => void) | undefined;
  onReceive?: (() => void) | undefined;
  /** Save as .folio, duplicate, backups: File › Files and backups. */
  onFiles?: (() => void) | undefined;
  welcome: ReactNode;
  capture?: ReactNode;
  /** Kept mounted: it answers what opening a .folio file brings back (and asks for a password). */
  files?: ReactNode;
  /** Search across the projects the student has opted in (library search). */
  search?: ReactNode;
}

export function StartPage(p: StartPageProps) {
  const [name, setName] = useState("");
  const list = useRef<HTMLUListElement>(null);
  const keys = useRovingFocus(list, ".fo-nav");
  const active = p.projects.filter((x) => x.status === "active");
  const tiles: [StartStyle, string, string, typeof FileText][] = [
    [null, S.blank, S.blankWhy, Plus], ["apa7", "APA 7", S.apaWhy, GraduationCap], ["mla9", "MLA 9", S.mlaWhy, BookOpen],
    ["chicago17", "Chicago 17", S.chicagoWhy, ScrollText], ["ieee", "IEEE", S.ieeeWhy, Microscope],
  ];
  const when = (ms: number | null) => (ms ? formatDate(ms) : null);
  return (
    <div className="fo-start">
      {p.welcome}
      <section className="fo-start-sec" aria-labelledby="fo-start-new">
        <h2 id="fo-start-new">{S.new}</h2>
        <form className="fo-start-name" onSubmit={(e) => { e.preventDefault(); if (name.trim()) void p.onCreate(name.trim(), null).then(() => setName("")); }}>
          <label htmlFor="fo-new-name">{RS.rb.newProject}</label>
          <input id="fo-new-name" value={name} onChange={(e) => setName(e.target.value)} placeholder={S.titlePlaceholder} maxLength={200} />
          <button type="submit" className="fo-primary" disabled={!name.trim()} aria-describedby={name.trim() ? undefined : "fo-new-why"}><Plus size={14} aria-hidden="true" />{RS.rb.create}</button>
          {name.trim() ? null : <span id="fo-new-why" className="fo-muted">{S.typeTitle}</span>}
        </form>
        <ul className="fo-start-tiles" aria-label={S.templates}>
          {tiles.map(([style, label, why, Icon]) => (
            <li key={label}>
              <button type="button" className="fo-start-tile" aria-describedby={`fo-tile-${label.replace(/\W/g, "")}`}
                onClick={() => void p.onCreate(name.trim() || S.untitled, style).then(() => setName(""))}>
                <span className="fo-start-tile-page" aria-hidden="true"><Icon size={26} focusable="false" /></span>
                <span className="fo-start-tile-label" translate={style ? "no" : undefined}>{label}</span>
                <span id={`fo-tile-${label.replace(/\W/g, "")}`} className="fo-muted fo-start-tile-why">{why}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section className="fo-start-sec" aria-labelledby="fo-start-recent">
        <h2 id="fo-start-recent">{S.recent}</h2>
        {active.length === 0 ? <EmptyState icon={FolderOpen} title={RS.empty.noProjects} /> : (
          <ul className="fo-list fo-start-list" ref={list} onKeyDown={keys} aria-label={RS.rb.projects}>
            {active.map((x) => (
              <li key={x.id} className="fo-project-item">
                <button className="fo-nav" onClick={() => p.onOpen(x.id)} title={x.name} aria-describedby={`fo-when-${x.id}`}>
                  <FileText size={18} aria-hidden="true" />
                  <span className="fo-nav-name">{x.name}</span>
                </button>
                <span id={`fo-when-${x.id}`} className="fo-muted fo-start-when">{when(x.last_opened_at ?? x.updated_at) ? S.lastOpened(when(x.last_opened_at ?? x.updated_at)!) : ""}</span>
                <MoreMenu label={S.options(x.name)} items={[
                  ...(p.onReview ? [{ label: RS.rb.openForReview, onSelect: () => p.onReview!(x.id) }] : []),
                  ...(p.onFiles ? [{ label: S.files, onSelect: p.onFiles }] : []),
                ]} />
              </li>
            ))}
          </ul>
        )}
      </section>
      <section className="fo-start-sec" aria-labelledby="fo-start-more">
        <h2 id="fo-start-more">{S.more}</h2>
        <div className="fo-start-actions">
          {p.onOpenFile ? <button type="button" className="fo-secondary" onClick={p.onOpenFile}><FolderOpen size={15} aria-hidden="true" />{S.openFile}</button> : null}
          {p.onReviewFile ? <button type="button" className="fo-secondary" onClick={p.onReviewFile}><FolderSearch size={15} aria-hidden="true" />{S.reviewFile}</button> : null}
          {p.onReviewSeveral ? <button type="button" className="fo-secondary" onClick={p.onReviewSeveral}><FolderSearch size={15} aria-hidden="true" />{t("insight.rb.reviewSeveral")}</button> : null}
          {p.onReceive ? <button type="button" className="fo-secondary" onClick={p.onReceive}><FolderInput size={15} aria-hidden="true" />{S.receive}</button> : null}
        </div>
        {p.capture ? <div className="fo-start-capture">{isValidElement(p.capture)
          // The ⓘ goes beside the "Folio Capture" heading, not after the whole block.
          ? cloneElement(p.capture as ReactElement<{ info?: ReactNode }>, { info: <InfoTip title={S.capture} text={S.captureWhy} anchor="sources" /> })
          : <>{p.capture}<InfoTip title={S.capture} text={S.captureWhy} anchor="sources" /></>}</div> : null}
      </section>
      {p.search ? <section className="fo-start-search">{p.search}</section> : null}
      {p.files ? <div className="fo-start-files">{p.files}</div> : null}
    </div>
  );
}
