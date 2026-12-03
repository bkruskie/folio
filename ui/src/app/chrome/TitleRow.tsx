// The title row (ADR-0062): Folio, the project's name (click to rename it) and the open paper,
// whether the paper is saved, the offline badge, the record as a small icon, search for any action,
// accessibility, and the sharing actions (Export, Pass to a group member). One row, quiet.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Accessibility, Check, ChevronDown, Command as CommandIcon, Eye, FilePlus2, ShieldAlert, ShieldCheck } from "lucide-react";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import { IconButton } from "../../components/guide.tsx";
import { keyLabel, type Command } from "../commands.ts";
import { usePaperChrome, usePaperList, type PaperList } from "./paperBridge.ts";
import { RS } from "./ribbonStrings.ts";

export interface TitleRowProps {
  project: ProjectSummary | null;
  onRename?: ((name: string) => void) | undefined;
  review: boolean;
  record: { events: number; broken_at: number | null } | null;
  commands: Command[];
  onPalette: () => void;
  onA11y: () => void;
  /** Show the record (Project insights). */
  onRecord?: (() => void) | undefined;
  /** The offline badge, Capture's badge and the writing-mode switch, drawn by the window. */
  end?: ReactNode;
  /** The Quick Access Toolbar. */
  qat?: ReactNode;
}

export function TitleRow({ project, onRename, review, record, commands, onPalette, onA11y, onRecord, end, qat }: TitleRowProps) {
  const paper = usePaperChrome();
  const papers = usePaperList();
  const [renaming, setRenaming] = useState(false);
  const [renamingPaper, setRenamingPaper] = useState(false);
  const cmd = (id: string, label: string, primary = false) => {
    const c = commands.find((x) => x.id === id);
    if (!c || c.unavailable) return null;
    const Icon = c.icon;
    return (
      <button type="button" className={primary ? "fo-primary fo-title-action" : "fo-secondary fo-title-action"} data-tip={c.label} aria-label={c.label === label ? undefined : c.label} onClick={c.run}>
        {Icon ? <Icon size={14} aria-hidden="true" focusable="false" /> : null}<span>{label}</span>
      </button>
    );
  };
  return (
    <>
      <h1 className="fo-wordmark">Folio</h1>
      {qat}
      {project ? (
        <span className="fo-title-doc">
          {renaming && onRename ? (
            <input className="fo-title-input" aria-label={RS.title.projectName} defaultValue={project.name} autoFocus maxLength={200}
              onBlur={(e) => { setRenaming(false); const v = e.currentTarget.value.trim(); if (v && v !== project.name) onRename(v); }}
              onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { e.preventDefault(); setRenaming(false); } }} />
          ) : (
            <button type="button" className="fo-title-name fo-top-project" dir="auto" title={project.name} disabled={!onRename || review}
              aria-label={`${RS.title.project}: ${project.name}${onRename && !review ? `. ${RS.title.renameProject}` : ""}`}
              onClick={() => setRenaming(true)}>{project.name}</button>
          )}
          {paper ? <span className="fo-muted fo-title-paper" aria-hidden="true">›</span> : null}
          {paper && renamingPaper && papers ? (
            <input className="fo-title-input fo-title-input-paper" aria-label={RS.title.paperName} defaultValue={paper.name} autoFocus maxLength={200}
              onBlur={(e) => { setRenamingPaper(false); const v = e.currentTarget.value.trim(); if (v && v !== paper.name) papers.rename(v); }}
              onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { e.preventDefault(); setRenamingPaper(false); } }} />
          ) : paper ? (
            <button type="button" className="fo-title-name fo-title-paper" dir="auto" title={paper.name} disabled={!papers || papers.readOnly}
              aria-label={`${RS.title.paperName}: ${paper.name}${papers && !papers.readOnly ? `. ${RS.title.renamePaper}` : ""}`}
              onClick={() => setRenamingPaper(true)}>{paper.name}</button>
          ) : null}
          {paper && papers ? <PaperSwitcher papers={papers} /> : null}
          {review ? <span className="fo-tag" data-tone="info"><Eye size={12} aria-hidden="true" focusable="false" />{RS.title.reviewing}</span> : null}
        </span>
      ) : <span className="fo-muted fo-tagline">{RS.rb.tagline}</span>}
      <span className="fo-grow" />
      <span data-tour="palette">
        <button type="button" className="fo-title-search" aria-label={RS.searchActions} onClick={onPalette} aria-keyshortcuts="Control+K" data-tip={`${RS.searchActions} (${keyLabel("Mod+K")})`}>
          <CommandIcon size={14} aria-hidden="true" focusable="false" /><span>{RS.searchActions}</span><kbd aria-hidden="true">{keyLabel("Mod+K")}</kbd>
        </button>
      </span>
      {record ? (
        <button type="button" className="fo-iconbtn fo-title-record" onClick={onRecord} data-broken={record.broken_at != null || undefined}
          aria-label={record.broken_at == null ? RS.title.recordOk(record.events) : RS.title.recordBroken(record.broken_at)}
          data-tip={record.broken_at == null ? RS.title.recordOk(record.events) : RS.title.recordBroken(record.broken_at)}>
          {record.broken_at == null ? <ShieldCheck size={16} aria-hidden="true" focusable="false" /> : <ShieldAlert size={16} aria-hidden="true" focusable="false" />}
        </button>
      ) : null}
      <span data-tour="a11y"><IconButton icon={Accessibility} label={RS.rb.a11y} shortcut={keyLabel("Mod+,")} onClick={onA11y} /></span>
      {end}
      {project && !review ? cmd("pass-on", RS.title.pass) : null}
      {project ? cmd("export", RS.title.export, true) : null}
    </>
  );
}

/** The small menu beside the paper's name: the project's papers, and a new one (as Docs' title area). */
function PaperSwitcher({ papers }: { papers: PaperList }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!root.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("mousedown", away);
    setTimeout(() => root.current?.querySelector<HTMLElement>(".fo-switch-list button")?.focus(), 0);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  if (!papers.create && papers.list.length < 2) return null;
  return (
    <span className="fo-switch" ref={root} onKeyDown={(e) => {
      if (e.key === "Escape" && open) { e.preventDefault(); e.stopPropagation(); setOpen(false); root.current?.querySelector<HTMLElement>("button")?.focus(); }
      if (open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        const items = [...(root.current?.querySelectorAll<HTMLElement>(".fo-switch-list button") ?? [])];
        const at = items.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
      }
    }}>
      <button type="button" className="fo-iconbtn" aria-label={RS.title.papers} data-tip={RS.title.papers} aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronDown size={14} aria-hidden="true" focusable="false" />
      </button>
      {open ? (
        <span className="fo-switch-list fo-more-list fo-more-list-right" role="group" aria-label={RS.title.papers}>
          {papers.list.map((d) => (
            <button key={d.id} type="button" className="fo-more-item" aria-current={d.active ? "true" : undefined} onClick={() => { setOpen(false); papers.switchTo(d.id); }}>
              {d.active ? <Check size={14} aria-hidden="true" focusable="false" /> : <span className="fo-switch-gap" aria-hidden="true" />}{d.name}
            </button>
          ))}
          {papers.create ? <button type="button" className="fo-more-item" onClick={() => { setOpen(false); papers.create!(); }}>
            <FilePlus2 size={14} aria-hidden="true" focusable="false" />{RS.file.newPaper}</button> : null}
        </span>
      ) : null}
    </span>
  );
}
