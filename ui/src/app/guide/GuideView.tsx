// The guide inside Folio (ADR-0068): a full page over the window, like the File page, with the
// chapters on the side, a search box and the chapter itself. Opened by Help › Guide, by every ⓘ
// "Read more in the guide" (at its anchor) and from the palette. Esc closes it and the focus goes
// back where it was. Everything is bundled: no network, ever.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent } from "react";
import { ArrowLeft, ArrowRight, BookOpen, Languages, Search, X } from "lucide-react";
import { chapterOf, guideChapters, renderChapter, searchGuide, type GuideChapter } from "./content.ts";
import { KeyTable } from "../CommandPalette.tsx";
import { generalKeys, keyLabel, type Command } from "../commands.ts";
import { shortcuts as paperShortcuts } from "../paper/LayoutBar.tsx";
import { useLocale, useT } from "../../i18n/index.ts";
import "./guidebook.css";

export interface GuideViewProps {
  open: boolean;
  /** `guide://<id>` or a bare anchor; null opens at the last chapter read (or Start here). */
  anchor: string | null;
  onClose: () => void;
  /** The window's commands with the student's own keys, for the shortcut tables. */
  commands: Command[];
}

let lastChapter: string | null = null;

export default function GuideView(p: GuideViewProps) {
  const t = useT();
  const loc = useLocale();
  const lang = loc.testing ? "en" : loc.id;
  const chapters = useMemo(() => guideChapters(lang), [lang]);
  const [chapterId, setChapterId] = useState<string>(chapters[0]?.id ?? "");
  const [target, setTarget] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const root = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLElement>(null);
  const before = useRef<HTMLElement | null>(null);

  // Opening: at the anchor asked for, else where the student was.
  useEffect(() => {
    if (!p.open) return;
    before.current = document.activeElement as HTMLElement | null;
    const id = p.anchor?.replace(/^guide:\/\//, "") ?? null;
    const at = id ? chapterOf(id, lang) : null;
    const ch = at ?? chapters.find((c) => c.id === lastChapter) ?? chapters[0];
    setQuery("");
    if (ch) setChapterId(ch.id);
    setTarget(at && id !== at.id ? id : at ? at.id : null);
    if (!at) setTimeout(() => root.current?.querySelector<HTMLElement>(".fo-guide-search input")?.focus(), 0);
    return () => { const b = before.current; setTimeout(() => { if (b?.isConnected && (!document.activeElement || document.activeElement === document.body || !document.activeElement.isConnected)) b.focus(); }, 0); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.open, p.anchor]);
  useEffect(() => { if (p.open && chapterId) lastChapter = chapterId; }, [p.open, chapterId]);

  // After a chapter is drawn, go to the anchor (or the chapter's top) and put the focus there.
  useEffect(() => {
    if (!p.open || query) return;
    const el = target && /^[a-z0-9-]+$/.test(target) ? page.current?.querySelector<HTMLElement>(`#guide-${target}`) : null;
    if (el) { el.scrollIntoView?.({ block: "start" }); el.focus({ preventScroll: true }); setTarget(null); }
    else if (target === null) page.current?.scrollTo?.({ top: 0 });
  }, [p.open, chapterId, target, query]);

  const chapter = chapters.find((c) => c.id === chapterId) ?? chapters[0];
  // The HTML objects are kept between draws so React never writes the chapter again (which would
  // take the focus off the heading the student was sent to).
  const parts = useMemo(() => (chapter ? renderChapter(chapter).map((x) => ("html" in x ? { inner: { __html: x.html } } : x)) : []), [chapter]);
  const hits = useMemo(() => (query.trim() ? searchGuide(query, lang) : []), [query, lang]);
  if (!p.open || !chapter) return null;
  const at = chapters.indexOf(chapter);
  const go = (c: GuideChapter, anchor?: string) => { setQuery(""); setChapterId(c.id); setTarget(anchor ?? c.id); };

  const onPageClick = (e: ReactMouseEvent<HTMLElement>) => {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    e.preventDefault();
    const anchor = a.getAttribute("data-anchor");
    if (!anchor) return;
    const c = chapterOf(anchor, lang);
    if (c) go(c, anchor);
  };
  const keys = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape" && !e.defaultPrevented) {
      if (query && (e.target as HTMLElement).closest(".fo-guide-search")) { e.preventDefault(); setQuery(""); return; }
      e.preventDefault(); p.onClose(); return;
    }
    if (e.key !== "Tab") return;
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), [tabindex]:not([tabindex='-1'])")]
      .filter((x) => x.offsetParent !== null || x === document.activeElement);
    if (!all.length) return;
    const first = all[0]!, last = all[all.length - 1]!;
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  };

  return (
    <div className="fo-guide fo-chrome" role="dialog" aria-modal="true" aria-labelledby="fo-guide-title" ref={root} onKeyDown={keys} data-testid="guide">
      <div className="fo-guide-top">
        <BookOpen size={18} aria-hidden="true" focusable="false" />
        <h2 id="fo-guide-title">{t("guidebook.title")}</h2>
        <label className="fo-guide-search">
          <Search size={15} aria-hidden="true" focusable="false" />
          <span className="fo-sr-only">{t("guidebook.search")}</span>
          <input type="search" value={query} placeholder={t("guidebook.searchPlaceholder")} onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => { if (e.key === "ArrowDown" && hits.length) { e.preventDefault(); root.current?.querySelector<HTMLElement>(".fo-guide-hit")?.focus(); } }} />
        </label>
        <button type="button" className="fo-iconbtn fo-guide-close" aria-label={t("guidebook.close")} data-tip={t("guidebook.closeTip")} onClick={p.onClose}>
          <X size={18} aria-hidden="true" focusable="false" />
        </button>
      </div>
      <nav className="fo-guide-nav" aria-label={t("guidebook.chapters")}>
        <ol>
          {chapters.map((c) => (
            <li key={c.id}>
              <button type="button" className="fo-guide-chapter" aria-current={c === chapter && !query ? "page" : undefined} onClick={() => go(c)}>
                <span className="fo-guide-num" aria-hidden="true">{c.order}</span>{c.title}
              </button>
              {c === chapter && !query ? (
                <ol className="fo-guide-sections">
                  {c.sections.filter((s) => s.level === 2).map((s) => (
                    <li key={s.id}><button type="button" className="fo-guide-section" onClick={() => go(c, s.id)}>{s.title}</button></li>
                  ))}
                </ol>
              ) : null}
            </li>
          ))}
        </ol>
      </nav>
      {query.trim() ? (
        <section className="fo-guide-page fo-guide-results" aria-label={t("guidebook.results")} ref={page}>
          <p role="status" className="fo-muted">{t("guidebook.found", { count: hits.length })}</p>
          <ul>
            {hits.map((h) => (
              <li key={`${h.chapter.id}/${h.section.id}`}>
                <button type="button" className="fo-guide-hit" onClick={() => go(h.chapter, h.section.id)}
                  onKeyDown={(e) => {
                    const all = [...(root.current?.querySelectorAll<HTMLElement>(".fo-guide-hit") ?? [])];
                    const i = all.indexOf(e.currentTarget);
                    if (e.key === "ArrowDown") { e.preventDefault(); all[Math.min(i + 1, all.length - 1)]?.focus(); }
                    if (e.key === "ArrowUp") { e.preventDefault(); if (i === 0) root.current?.querySelector<HTMLElement>(".fo-guide-search input")?.focus(); else all[i - 1]?.focus(); }
                  }}>
                  <span className="fo-guide-hit-title">{h.section.title}</span>
                  <span className="fo-muted fo-guide-hit-where">{h.chapter.title}</span>
                  <span className="fo-guide-hit-text">{h.snippet}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ) : (
        <article className="fo-guide-page" aria-labelledby={`guide-${chapter.id}`} ref={page} onClick={onPageClick} lang={chapter.lang}>
          {chapter.fallback ? (
            <p className="fo-guide-notice" lang={loc.intl}><Languages size={15} aria-hidden="true" focusable="false" />{t("guidebook.notTranslated")}</p>
          ) : null}
          {parts.map((part, i) => "inner" in part
            ? <div key={i} className="fo-guide-text" dangerouslySetInnerHTML={part.inner} />
            : <ShortcutTables key={i} commands={p.commands} />)}
          <div className="fo-guide-pager">
            {at > 0 ? <button type="button" className="fo-secondary" onClick={() => go(chapters[at - 1]!)}><ArrowLeft size={14} aria-hidden="true" focusable="false" />{chapters[at - 1]!.title}</button> : <span />}
            {at < chapters.length - 1 ? <button type="button" className="fo-secondary" onClick={() => go(chapters[at + 1]!)}>{chapters[at + 1]!.title}<ArrowRight size={14} aria-hidden="true" focusable="false" /></button> : null}
          </div>
        </article>
      )}
    </div>
  );
}

/** The keyboard shortcuts from the real command list, with the student's own keys. */
export function ShortcutTables({ commands }: { commands: Command[] }) {
  const t = useT();
  const groups = new Map<string, [string, string][]>();
  for (const c of commands) {
    if (!c.shortcut) continue;
    const rows = groups.get(c.group) ?? [];
    rows.push([c.label, keyLabel(c.shortcut)]);
    groups.set(c.group, rows);
  }
  return (
    <div className="fo-guide-keys" data-testid="guide-shortcuts">
      {[...groups].map(([g, rows]) => <KeyTable key={g} caption={g} rows={rows} />)}
      <KeyTable caption={t("palette.movingAround")} rows={generalKeys()} />
      <KeyTable caption={t("palette.inThePaper")} rows={paperShortcuts().map(([what, k]) => [what, keyLabel(k)])} />
    </div>
  );
}
