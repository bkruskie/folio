// The ribbon (ADR-0065): Word's tabs and named groups at the density of Docs' one toolbar row.
// File opens the File page; the other tabs show one row of grouped tools. The row can collapse
// to the tabs alone (double-click a tab, Ctrl+F1, or the chevron) and a tab then opens over the
// page until a tool is used; the pin keeps it open. In a narrow window the groups at the end fold
// into a button each, which opens the group, as in Word.
//
// Keyboard: the tabs are a tab list (arrow keys choose, Down enters the tools); each tab's tools
// are a toolbar with one Tab stop (arrow keys, Home, End). KeyTips: Alt (or F10) shows a letter
// on each tab, then on each tool. Every tool has a name, a tooltip with its shortcut, and is also
// in the command palette.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { Bot, Ellipsis, ChevronDown, ChevronUp, Maximize, PanelTop, PanelTopClose, Pin, Rows2, Square, SquareArrowOutDownRight, SquareCheck, type LucideIcon } from "lucide-react";
import { inQat, setQatShown, toggleQat, useQat } from "./QuickAccess.tsx";
import { announce } from "../../components/guide.tsx";
import { keyLabel, type Command } from "../commands.ts";
import { assignKeyTips, keyTipChar, matchKeyTip } from "./keytips.ts";
import { RS } from "./ribbonStrings.ts";
import "./chrome.css";

export type RibbonItem =
  /** A command's tool: its icon (the picture does the talking); `big` also shows its word, as
   *  Word's large buttons; `about` is the one short line in its tooltip. */
  | { cmd: string; short?: string | undefined; big?: boolean | undefined; row?: boolean | undefined; check?: boolean | undefined; about?: string | undefined }
  | { custom: string; label: string; edits?: boolean | undefined; big?: boolean | undefined; render: () => ReactNode }
  /** A button with ▾ that opens a short menu, each entry with its own icon and words (Margins, Breaks…). */
  | { menu: string; label: string; short?: string | undefined; icon: LucideIcon; big?: boolean | undefined; edits?: boolean | undefined;
      unavailable?: string | undefined; entries: () => MenuEntry[];
      /** A picture drawn in place of the icon (an equation gallery's button shows its structure). */
      picture?: ReactNode | undefined;
      /** A gallery: entries laid out as tiles in this many columns, each showing its `preview`. */
      grid?: number | undefined };
export interface MenuEntry { label: string; icon?: LucideIcon | undefined; run: () => void; checked?: boolean | undefined; disabled?: boolean | undefined; sep?: boolean | undefined;
  /** In a gallery: what the tile shows (its label is the tile's name and tooltip). */
  preview?: ReactNode | undefined;
  /** A heading line over the entries that follow (not a choice). */
  heading?: boolean | undefined;
  /** Shown at the end of the line, as Ctrl+Z or ⌘Z ("Mod+Z"). */
  shortcut?: string | undefined }
/** `launcher`: the command of the group's dialog launcher (↘), for groups whose dialog does more than their row. */
export interface RibbonGroup { id: string; label: string; icon?: LucideIcon | undefined; items: RibbonItem[]; launcher?: { cmd: string; label: string } | undefined }
export interface RibbonTab { id: string; label: string; tip: string; groups: RibbonGroup[]; contextual?: boolean | undefined }

export interface RibbonProps {
  tabs: RibbonTab[];
  commands: Command[];
  /** Review mode: tools that change the paper or the project are left out. */
  review: boolean;
  onFile: () => void;
  fileOpen?: boolean | undefined;
  /** The Assistant: always there, never pushy. Absent when there is no assistant here. */
  assistant?: { run: () => void; unavailable?: string | undefined; pressed?: boolean | undefined } | undefined;
  /** Ribbon display options › Full-screen writing. */
  onFullScreen?: (() => void) | undefined;
}

const STORE = "folio.ribbon.v1";
function readCollapsed(): boolean {
  try { return JSON.parse(globalThis.localStorage?.getItem(STORE) ?? "{}").collapsed === true; } catch { return false; }
}
function writeCollapsed(collapsed: boolean) {
  try { globalThis.localStorage?.setItem(STORE, JSON.stringify({ collapsed })); } catch { /* a convenience */ }
}

const FOCUSABLE = "button:not([disabled]), select:not([disabled]), input:not([disabled])";

/** The ribbon's items that can be shown: their commands exist, and in review mode they do not edit. */
export function visibleTabs(tabs: RibbonTab[], commands: Command[], review: boolean): RibbonTab[] {
  const byId = new Map(commands.map((c) => [c.id, c]));
  const keep = (it: RibbonItem) => ("cmd" in it ? !!byId.get(it.cmd) && !(review && byId.get(it.cmd)!.edits) : !(review && it.edits));
  return tabs
    .map((t) => ({ ...t, groups: t.groups.map((g) => ({ ...g, items: g.items.filter((it) => !!it).filter(keep) })).filter((g) => g.items.length) }))
    .filter((t) => t.groups.length);
}

export function Ribbon({ tabs: allTabs, commands, review, onFile, fileOpen, assistant, onFullScreen }: RibbonProps) {
  const qat = useQat();
  const tabs = useMemo(() => visibleTabs(allTabs, commands, review), [allTabs, commands, review]);
  const byId = useMemo(() => new Map(commands.map((c) => [c.id, c])), [commands]);
  const [chosen, setChosen] = useState<string>("home");
  const active = tabs.find((t) => t.id === chosen) ?? tabs.find((t) => !t.contextual) ?? tabs[0];
  const [collapsed, setCollapsedState] = useState(readCollapsed);
  const [peek, setPeek] = useState(false);
  const setCollapsed = useCallback((c: boolean) => { setCollapsedState(c); writeCollapsed(c); setPeek(false); }, []);
  const toggleCollapsed = useCallback(() => setCollapsed(!collapsed), [collapsed, setCollapsed]);
  const root = useRef<HTMLDivElement>(null);
  const row = useRef<HTMLDivElement>(null);
  const showRow = !collapsed || peek;

  // A contextual tab (Table) that goes away while chosen returns to Home.
  useEffect(() => { if (!tabs.some((t) => t.id === chosen)) setChosen(tabs.find((t) => !t.contextual)?.id ?? "home"); }, [tabs, chosen]);

  // Ctrl+F1 collapses or shows the ribbon (as in Word).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "F1" && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) { e.preventDefault(); toggleCollapsed(); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleCollapsed]);

  // A peeking row closes on Esc, on a click outside the ribbon, and after a tool is used.
  useEffect(() => {
    if (!peek) return;
    const away = (e: MouseEvent) => { if (!root.current?.contains(e.target as Node)) setPeek(false); };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [peek]);

  // --- shrinking as Word does when the row has no room -----------------------------------------
  // One reduction step at a time, least important groups (the last) first: small tools lose their
  // words, then big tools become small, then the group becomes one button that opens it.
  const [folded, setFolded] = useState(0);
  const groups = active?.groups ?? [];
  useEffect(() => { setFolded(0); }, [active?.id, groups.length]);
  const foldCheck = useCallback(() => {
    const el = row.current;
    if (!el || !el.clientWidth) return;
    if (el.scrollWidth > el.clientWidth + 1) setFolded((f) => Math.min(f + 1, groupCount.current * 4));
  }, []);
  const groupCount = useRef(0);
  groupCount.current = groups.length;
  useEffect(() => {
    const el = row.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let w = el.clientWidth;
    // The row's width (the window) and its groups' widths (a control filling in) both count.
    const ro = new ResizeObserver(() => {
      if (el.clientWidth > w) { w = el.clientWidth; setFolded(0); return; }
      w = el.clientWidth;
      foldCheck();
    });
    ro.observe(el);
    for (const g of el.querySelectorAll(".fo-rb-group")) ro.observe(g);
    return () => ro.disconnect();
  });
  useLayoutEffect(() => { foldCheck(); });
  /** 0 full, 1 small tools without words, 2 big tools small too, 3 one button. */
  const levelOf = (gi: number) => { const n = groups.length, r = n - 1 - gi; return (folded > r ? 1 : 0) + (folded > n + r ? 1 : 0) + (folded > 2 * n + r ? 1 : 0) + (folded > 3 * n + r ? 1 : 0); };
  /** Level 4: no room even for the group's button; it goes under "More" at the row's end. */
  const hidden = groups.filter((_, i) => levelOf(i) === 4);
  const [openGroup, setOpenGroup] = useState<string | null>(null);
  useEffect(() => { setOpenGroup(null); }, [active?.id, folded]);

  // --- KeyTips -----------------------------------------------------------------------------------
  type Mode = null | { level: "tabs"; buffer: string } | { level: "items"; tab: string; buffer: string };
  const [mode, setModeState] = useState<Mode>(null);
  const modeRef = useRef<Mode>(null);
  const before = useRef<HTMLElement | null>(null);
  const setMode = useCallback((m: Mode) => {
    if (m && !modeRef.current) { before.current = document.activeElement as HTMLElement | null; announce(RS.keytips.on); }
    modeRef.current = m;
    setModeState(m);
  }, []);
  const tabTips = useMemo(() => {
    const m = new Map<string, string>();
    m.set(RS.tabs.file.tip, "file");
    for (const t of tabs) m.set(t.tip, t.id);
    if (assistant) m.set(RS.assistantTip, "assistant");
    // The Quick Access Toolbar's tools: 1, 2, 3…
    if (qat.shown) qat.ids.slice(0, 9).forEach((_, i) => m.set(String(i + 1), `qat:${i + 1}`));
    return m;
  }, [tabs, assistant, qat]);
  // Codes for the chosen tab's tools (a folded group is one code).
  const units = useMemo(() => [...groups.flatMap((g, i) => (levelOf(i) === 4 ? [] : levelOf(i) === 3 ? [{ key: `g:${g.id}`, label: g.label }]
    : [...g.items.map((it) => ({ key: itemKey(it), label: "cmd" in it ? it.short ?? byId.get(it.cmd)?.label ?? it.cmd : "menu" in it ? it.short ?? it.label : it.label })),
      ...(g.launcher && byId.get(g.launcher.cmd) ? [{ key: `l:${g.id}`, label: `${g.label} more` }] : [])])), ...(groups.some((_, i) => levelOf(i) === 4) ? [{ key: "g:__more", label: RS.moreShort }] : [])],
  [groups, folded, byId]);
  const unitTips = useMemo(() => {
    const codes = assignKeyTips(units.map((u) => u.label));
    return new Map(units.map((u, i) => [u.key, codes[i]!]));
  }, [units]);

  const chooseTab = useCallback((id: string, focus = false) => {
    setChosen(id);
    if (collapsed) setPeek(true);
    if (focus) setTimeout(() => root.current?.querySelector<HTMLElement>(`#fo-rb-tab-${id}`)?.focus(), 0);
  }, [collapsed]);
  const exitTips = useCallback((restore: boolean) => {
    modeRef.current = null;
    setModeState(null);
    if (restore && before.current?.isConnected) before.current.focus();
  }, []);

  useEffect(() => {
    let armed = false;
    const enterTab = (id: string) => {
      if (id === "file") { exitTips(false); onFile(); return; }
      if (id === "assistant") { exitTips(true); assistant?.run(); return; }
      if (id.startsWith("qat:")) { exitTips(true); document.querySelector<HTMLElement>(`.fo-qat [data-qat="${id.slice(4)}"]`)?.click(); return; }
      chooseTab(id);
      setMode({ level: "items", tab: id, buffer: "" });
    };
    const down = (e: KeyboardEvent) => {
      if (e.key === "Alt") { armed = !e.ctrlKey && !e.metaKey && !e.shiftKey; return; }
      armed = false;
      const m = modeRef.current;
      if (e.key === "F10" && !e.ctrlKey && !e.metaKey && !e.altKey) { e.preventDefault(); if (m) exitTips(true); else setMode({ level: "tabs", buffer: "" }); return; }
      // Alt+letter opens a tab straight away.
      if (!m && e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
        const ch = keyTipChar(e);
        const id = ch ? tabTips.get(ch) : undefined;
        if (id) { e.preventDefault(); before.current = document.activeElement as HTMLElement | null; enterTab(id); }
        return;
      }
      if (!m) return;
      if (e.key === "Escape") {
        e.preventDefault(); e.stopPropagation();
        if (m.level === "items") setMode({ level: "tabs", buffer: "" }); else { exitTips(true); announce(RS.keytips.off); }
        return;
      }
      const ch = keyTipChar(e);
      if (!ch || e.ctrlKey || e.metaKey) { exitTips(false); return; }
      e.preventDefault(); e.stopPropagation();
      const buffer = m.buffer + ch;
      if (m.level === "tabs") {
        const r = matchKeyTip(buffer, [...tabTips.keys()]);
        if ("hit" in r) enterTab(tabTips.get(r.hit)!);
        else setMode({ level: "tabs", buffer: "wait" in r ? buffer : "" });
        return;
      }
      const codes = [...unitTips.values()];
      const r = matchKeyTip(buffer, codes);
      if ("hit" in r) {
        const el = root.current?.querySelector<HTMLElement>(`[data-kt="${r.hit}"]`);
        const target = el?.matches(FOCUSABLE) ? el : el?.querySelector<HTMLElement>(FOCUSABLE);
        exitTips(false);
        if (!target) return;
        if (target.matches("select, input")) { target.focus(); return; }
        if (target.getAttribute("aria-expanded") !== null) { target.focus(); target.click(); return; }
        if (before.current?.isConnected) before.current.focus();
        target.click();
        return;
      }
      setMode({ ...m, buffer: "wait" in r ? buffer : "" });
    };
    const up = (e: KeyboardEvent) => {
      if (e.key !== "Alt" || !armed) return;
      armed = false;
      e.preventDefault();
      if (modeRef.current) { exitTips(true); announce(RS.keytips.off); } else setMode({ level: "tabs", buffer: "" });
    };
    const click = () => { if (modeRef.current) exitTips(false); };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    document.addEventListener("mousedown", click);
    return () => { window.removeEventListener("keydown", down, true); window.removeEventListener("keyup", up, true); document.removeEventListener("mousedown", click); };
  }, [tabTips, unitTips, chooseTab, exitTips, setMode, onFile, assistant]);

  // The Quick Access Toolbar (in the title row) shows its KeyTips with the tabs'.
  useEffect(() => {
    const root = document.documentElement;
    if (mode) root.setAttribute("data-keytips", mode.level); else root.removeAttribute("data-keytips");
    return () => root.removeAttribute("data-keytips");
  }, [mode]);
  // Right-click (or Shift+F10) on a tool: add it to the Quick Access Toolbar, or take it off.
  const [ctx, setCtx] = useState<{ id: string; label: string; x: number; y: number } | null>(null);
  useEffect(() => {
    if (!ctx) return;
    const away = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest?.(".fo-rb-ctx")) setCtx(null); };
    document.addEventListener("mousedown", away);
    setTimeout(() => document.querySelector<HTMLElement>(".fo-rb-ctx button")?.focus(), 0);
    return () => document.removeEventListener("mousedown", away);
  }, [ctx]);
  const onContext = (e: React.MouseEvent) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>(".fo-rb-btn[data-id]");
    const id = b?.dataset.id;
    if (!b || !id || id.startsWith("m:")) return;
    const c = byId.get(id);
    if (!c) return;
    e.preventDefault();
    const r = b.getBoundingClientRect();
    setCtx({ id, label: c.label, x: e.clientX || r.left, y: e.clientY || r.bottom });
  };

  // --- keyboard: tabs and the toolbar's roving Tab stop --------------------------------------
  const tabKeys = (e: ReactKeyboardEvent<HTMLElement>) => {
    const list = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("[role=tab]")];
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    if (e.key === "ArrowDown" || (e.key === "Enter" && collapsed)) {
      e.preventDefault();
      if (collapsed) setPeek(true);
      setTimeout(() => focusRoving(row.current), 0);
      return;
    }
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const next = e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : (at + (e.key === "ArrowRight" ? 1 : -1) + list.length) % list.length;
    list[next]!.focus();
    setChosen(list[next]!.dataset.tab!);
  };

  const used = () => { if (peek) setPeek(false); };
  const renderItem = (it: RibbonItem, inPop: boolean) => {
    const key = itemKey(it);
    const tip = mode?.level === "items" && !inPop ? unitTips.get(key) : undefined;
    if ("menu" in it) {
      return (
        <span key={key} className="fo-rb-item" data-size={it.big ? "big" : "row"} data-kt={inPop ? undefined : unitTips.get(key)}>
          <RibbonMenu item={it} onUsed={() => { used(); setOpenGroup(null); }} />
          {tip ? <span className="fo-keytip" aria-hidden="true">{tip}</span> : null}
        </span>
      );
    }
    if ("custom" in it) {
      return (
        <span key={key} className="fo-rb-item fo-rb-custom" data-size={it.big ? "big" : "tall"} data-kt={inPop ? undefined : unitTips.get(key)}>
          {it.render()}
          {tip ? <span className="fo-keytip" aria-hidden="true">{tip}</span> : null}
        </span>
      );
    }
    const c = byId.get(it.cmd)!;
    const Icon = c.icon;
    const shown = it.short ?? c.label;
    const shortcut = c.shortcut ? keyLabel(c.shortcut) : undefined;
    const kp = active && unitTips.get(key) ? ` · ${keyPath(active.tip, unitTips.get(key)!)}` : "";
    const hint = `${c.label}${shortcut ? ` (${shortcut})` : ""}${kp}${c.unavailable ? ` — ${c.unavailable}` : it.about ? ` — ${it.about}` : ""}`;
    const word = it.big || it.row || it.check || !Icon;
    const size = it.big ? "big" : it.row || it.check ? "row" : "small";
    return (
      <span key={key} className="fo-rb-item" data-size={size} data-kt={inPop ? undefined : unitTips.get(key)}>
        <button type="button" className="fo-rb-btn" data-size={size} data-id={c.id}
          {...(it.check ? { role: "checkbox", "aria-checked": !!c.pressed } : {})}
          aria-label={c.label} data-tip={hint}
          {...(c.pressed !== undefined && !it.check ? { "aria-pressed": c.pressed } : {})}
          {...(c.unavailable ? { "aria-disabled": true } : {})}
          {...(c.shortcut ? { "aria-keyshortcuts": keyLabel(c.shortcut, false).split(" / ")[0]!.replace(/Ctrl/g, "Control") } : {})}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => { if (c.unavailable) { announce(c.unavailable); return; } used(); setOpenGroup(null); c.run(); }}>
          {it.check ? (c.pressed ? <SquareCheck size={15} aria-hidden="true" focusable="false" /> : <Square size={15} aria-hidden="true" focusable="false" />)
            : Icon ? <Icon size={it.big ? 22 : 16} aria-hidden="true" focusable="false" /> : null}
          {word ? <span className="fo-rb-word">{shown}</span> : null}
        </button>
        {tip ? <span className="fo-keytip" aria-hidden="true">{tip}</span> : null}
      </span>
    );
  };

  const tabTip = (t: string) => (mode?.level === "tabs" ? <span className="fo-keytip" aria-hidden="true">{t}</span> : null);
  const CollapseIcon = collapsed ? ChevronDown : ChevronUp;
  return (
    <div className="fo-ribbon fo-chrome" ref={root} data-collapsed={collapsed || undefined} data-peek={peek || undefined} data-keytips={mode ? mode.level : undefined}>
      <div className="fo-rb-tabrow">
        <span className="fo-rb-tabwrap">
          <button type="button" className="fo-rb-file" aria-haspopup="dialog" aria-expanded={!!fileOpen} aria-keyshortcuts="Alt+F" data-tip={`${RS.tabs.file.label} · ${keyPath(RS.tabs.file.tip)}`} onClick={onFile}>
            {RS.tabs.file.label}{tabTip(RS.tabs.file.tip)}
          </button>
        </span>
        <div role="tablist" aria-label={RS.tabsLabel} className="fo-rb-tabs" onKeyDown={tabKeys}>
          {tabs.map((t) => (
            <button key={t.id} id={`fo-rb-tab-${t.id}`} role="tab" type="button" data-tab={t.id} data-contextual={t.contextual || undefined}
              aria-selected={t.id === active?.id} aria-controls={showRow ? "fo-rb-panel" : undefined} tabIndex={t.id === active?.id ? 0 : -1}
              aria-keyshortcuts={`Alt+${t.tip}`} data-tip={`${t.contextual ? RS.contextual : t.label} · ${keyPath(t.tip)}`}
              onClick={() => { if (collapsed && peek && t.id === active?.id) setPeek(false); else chooseTab(t.id); }}
              onDoubleClick={() => setCollapsed(!collapsed)}>
              <span className="fo-rb-tablabel">{t.label}</span>{tabTip(t.tip)}
            </button>
          ))}
        </div>
        <span className="fo-grow" />
        {assistant ? (
          <span className="fo-rb-tabwrap">
            <button type="button" className="fo-rb-assistant" data-tip={assistant.unavailable ? `${RS.assistantWhy} — ${assistant.unavailable}` : RS.assistantWhy}
              aria-keyshortcuts={`Alt+${RS.assistantTip}`} {...(assistant.unavailable ? { "aria-disabled": true } : {})}
              {...(assistant.pressed !== undefined ? { "aria-pressed": assistant.pressed } : {})}
              onClick={() => { if (assistant.unavailable) announce(assistant.unavailable); else assistant.run(); }}>
              <Bot size={15} aria-hidden="true" focusable="false" /><span className="fo-rb-tablabel">{RS.assistant}</span>{tabTip(RS.assistantTip)}
            </button>
          </span>
        ) : null}
<span className="fo-rb-display">
          <RibbonMenu onUsed={() => {}} item={{ menu: "display", label: `${RS.display.label} (${RS.collapseKey})`, short: "", icon: collapsed ? ChevronDown : ChevronUp, entries: () => [
            ...(onFullScreen ? [{ label: RS.display.fullScreen, icon: Maximize, run: onFullScreen }] : []),
            { label: RS.display.tabsOnly, icon: PanelTopClose, checked: collapsed, run: () => setCollapsed(true) },
            { label: RS.display.always, icon: PanelTop, checked: !collapsed, run: () => setCollapsed(false) },
            { sep: true, label: "", run: () => {} },
            { label: qat.shown ? RS.display.hideQat : RS.display.showQat, icon: Rows2, run: () => setQatShown(!qat.shown) },
          ] }} />
        </span>
      </div>
      {showRow && active ? (
        <div role="tabpanel" id="fo-rb-panel" aria-labelledby={`fo-rb-tab-${active.id}`} className="fo-rb-panel"
          onKeyDown={(e) => { if (e.key === "Escape" && peek) { e.preventDefault(); setPeek(false); root.current?.querySelector<HTMLElement>(`#fo-rb-tab-${active.id}`)?.focus(); } }}>
          <div role="toolbar" aria-label={RS.toolbarLabel(active.label)} className="fo-rb-row" ref={row} data-roving="" onContextMenu={onContext}
            onKeyDown={(e) => rovingKeys(e)} onFocus={(e) => markCurrent(e.currentTarget, e.target as HTMLElement)}>
            {groups.map((g, gi) => {
              const level = levelOf(gi);
              if (level === 4) return null;
              const fold = level === 3;
              const GIcon = g.icon;
              return (
                <div key={g.id} className="fo-rb-group" role="group" aria-label={g.label} data-folded={fold || undefined} data-level={level}>
                  {fold ? (
                    <span className="fo-rb-item" data-size="big" data-kt={unitTips.get(`g:${g.id}`)}>
                      <button type="button" className="fo-rb-btn fo-rb-foldbtn" data-size="big" aria-expanded={openGroup === g.id} aria-haspopup="true"
                        aria-label={RS.more(g.label)} data-tip={RS.more(g.label)}
                        onClick={() => setOpenGroup(openGroup === g.id ? null : g.id)}>
                        {GIcon ? <GIcon size={22} aria-hidden="true" focusable="false" /> : null}
                        <span className="fo-rb-word">{g.label}<ChevronDown size={11} aria-hidden="true" focusable="false" /></span>
                      </button>
                      {mode?.level === "items" && unitTips.get(`g:${g.id}`) ? <span className="fo-keytip" aria-hidden="true">{unitTips.get(`g:${g.id}`)}</span> : null}
                      {openGroup === g.id ? (
                        <div className="fo-rb-pop" role="group" aria-label={g.label} data-roving=""
                          onKeyDown={(e) => {
                            e.stopPropagation();
                            if (e.key === "Escape") { e.preventDefault(); setOpenGroup(null); (e.currentTarget.previousElementSibling as HTMLElement | null)?.focus(); return; }
                            rovingKeys(e, true);
                          }}>
                          {g.items.map((it) => renderItem(it, true))}
                        </div>
                      ) : null}
                    </span>
                  ) : <div className="fo-rb-items">{g.items.map((it) => renderItem(it, false))}</div>}
                  {fold ? null : <span className="fo-rb-glabel" aria-hidden="true">{g.label}</span>}
                  {!fold && g.launcher && byId.get(g.launcher.cmd) ? (() => {
                    const lc = byId.get(g.launcher.cmd)!;
                    const kt = unitTips.get(`l:${g.id}`);
                    return (
                      <span className="fo-rb-launchwrap" data-kt={kt}>
                        <button type="button" className="fo-rb-launch" aria-label={g.launcher.label} data-tip={g.launcher.label}
                          {...(lc.unavailable ? { "aria-disabled": true } : {})}
                          onClick={() => { if (lc.unavailable) { announce(lc.unavailable); return; } used(); lc.run(); }}>
                          <SquareArrowOutDownRight size={12} aria-hidden="true" focusable="false" />
                        </button>
                        {mode?.level === "items" && kt ? <span className="fo-keytip" aria-hidden="true">{kt}</span> : null}
                      </span>
                    );
                  })() : null}
                </div>
              );
            })}
            {hidden.length ? (
              <div className="fo-rb-group" role="group" aria-label={RS.moreGroups} data-folded="">
                <span className="fo-rb-item" data-size="big" data-kt={unitTips.get("g:__more")}>
                  <button type="button" className="fo-rb-btn fo-rb-foldbtn" data-size="big" aria-expanded={openGroup === "__more"} aria-haspopup="true"
                    aria-label={RS.moreGroups} data-tip={RS.moreGroups} onClick={() => setOpenGroup(openGroup === "__more" ? null : "__more")}>
                    <Ellipsis size={22} aria-hidden="true" focusable="false" />
                    <span className="fo-rb-word">{RS.moreShort}<ChevronDown size={11} aria-hidden="true" focusable="false" /></span>
                  </button>
                  {mode?.level === "items" && unitTips.get("g:__more") ? <span className="fo-keytip" aria-hidden="true">{unitTips.get("g:__more")}</span> : null}
                  {openGroup === "__more" ? (
                    <div className="fo-rb-pop fo-rb-pop-more" role="group" aria-label={RS.moreGroups} data-roving=""
                      onKeyDown={(e) => {
                        e.stopPropagation();
                        if (e.key === "Escape") { e.preventDefault(); setOpenGroup(null); (e.currentTarget.previousElementSibling as HTMLElement | null)?.focus(); return; }
                        rovingKeys(e, true);
                      }}>
                      {hidden.map((g) => (
                        <div key={g.id} className="fo-rb-popgroup" role="group" aria-label={g.label}>
                          <span className="fo-rb-poplabel" aria-hidden="true">{g.label}</span>
                          {g.items.map((it) => renderItem(it, true))}
                        </div>
                      ))}
                    </div>
                  ) : null}
                </span>
              </div>
            ) : null}
            {collapsed ? (
              <button type="button" className="fo-iconbtn fo-rb-pin" aria-label={RS.pin} data-tip={RS.pin} onClick={() => setCollapsed(false)}>
                <Pin size={14} aria-hidden="true" focusable="false" />
              </button>
            ) : null}
          </div>
          <RovingSync row={row} deps={[active.id, folded, groups]} />
        </div>
      ) : null}
      {ctx ? (
        <div className="fo-rb-ctx fo-rb-menu" role="menu" aria-label={ctx.label} ref={(el) => { if (el) { el.style.left = `${Math.min(ctx.x, window.innerWidth - 260)}px`; el.style.top = `${ctx.y}px`; } }}
          onKeyDown={(e) => { if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); setCtx(null); } }}>
          <button type="button" role="menuitem" onClick={() => { toggleQat(ctx.id, ctx.label); setCtx(null); }}>
            <Rows2 size={15} aria-hidden="true" focusable="false" /><span>{inQat(ctx.id) ? RS.qat.remove : RS.qat.add}</span>
          </button>
        </div>
      ) : null}
    </div>
  );
}

/** Keep one Tab stop in the toolbar: the control last focused there, else the first. */
function RovingSync({ row, deps }: { row: React.RefObject<HTMLDivElement | null>; deps: unknown[] }) {
  useEffect(() => { syncRoving(row.current); });
  void deps;
  return null;
}

function items(el: HTMLElement, includePop = false): HTMLElement[] {
  // Pop-ups inside a tool (colours, the table grid) keep their own keys.
  return [...el.querySelectorAll<HTMLElement>(FOCUSABLE)]
    .filter((x) => !x.closest("[role=grid], .fo-swatch-pop, .fo-eqref-pick") && (includePop || !x.closest(".fo-rb-pop") || x.closest(".fo-rb-pop") === el));
}
export function syncRoving(el: HTMLElement | null) {
  if (!el) return;
  const list = items(el);
  if (!list.length) return;
  const current = list.find((x) => x.dataset.rovingCurrent !== undefined) ?? list.find((x) => x.getAttribute("aria-disabled") !== "true") ?? list[0]!;
  for (const x of list) x.tabIndex = x === current ? 0 : -1;
}
function markCurrent(el: HTMLElement, target: HTMLElement) {
  if (target.closest(".fo-rb-pop")) return;
  const list = items(el);
  if (!list.includes(target)) return;
  for (const x of list) { delete x.dataset.rovingCurrent; x.tabIndex = -1; }
  target.dataset.rovingCurrent = "";
  target.tabIndex = 0;
}
export function focusRoving(el: HTMLElement | null) {
  if (!el) return;
  syncRoving(el);
  items(el).find((x) => x.tabIndex === 0)?.focus();
}
function rovingKeys(e: ReactKeyboardEvent<HTMLElement>, inPop = false) {
  const t = e.target as HTMLElement;
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
  // A text field keeps its arrows until the caret is at its end.
  if (t instanceof HTMLInputElement && t.type !== "color" && t.type !== "checkbox") {
    const at = t.selectionStart ?? 0;
    if (e.key === "ArrowLeft" && at > 0) return;
    if (e.key === "ArrowRight" && at < t.value.length) return;
    if (e.key === "Home" || e.key === "End") return;
  }
  if (t.closest("[role=grid]")) return;
  const scope = e.currentTarget;
  const list = items(scope, inPop);
  const at = list.indexOf(t);
  if (at < 0) return;
  e.preventDefault();
  const next = e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : (at + (e.key === "ArrowRight" ? 1 : -1) + list.length) % list.length;
  if (!inPop) markCurrent(scope, list[next]!);
  list[next]!.focus();
}

function itemKey(it: RibbonItem): string {
  return "cmd" in it ? `c:${it.cmd}` : "menu" in it ? `m:${it.menu}` : `x:${it.custom}`;
}

/** A ▾ button and its menu: arrow keys move, Enter chooses, Esc closes and returns to the button. */
export function RibbonMenu({ item, onUsed }: { item: Extract<RibbonItem, { menu: string }>; onUsed: () => void }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!root.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("mousedown", away);
    setTimeout(() => root.current?.querySelector<HTMLElement>(".fo-rb-menu [role^=menuitem]:not([disabled])")?.focus(), 0);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  const Icon = item.icon;
  const entries = open ? item.entries() : [];
  const back = () => root.current?.querySelector<HTMLElement>(".fo-rb-btn")?.focus();
  return (
    <span className="fo-rb-menuwrap" ref={root}>
      <button type="button" className="fo-rb-btn" data-size={item.big ? "big" : "row"} data-id={`m:${item.menu}`} aria-haspopup="menu" aria-expanded={open}
        aria-label={item.label} data-tip={item.unavailable ? `${item.label} — ${item.unavailable}` : item.label}
        {...(item.unavailable ? { "aria-disabled": true } : {})}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => { if (item.unavailable) { announce(item.unavailable); return; } setOpen(!open); }}>
        {item.picture ? <span className="fo-rb-picture" aria-hidden="true">{item.picture}</span> : <Icon size={item.big ? 22 : 16} aria-hidden="true" focusable="false" />}
        {item.short === "" ? null : <span className="fo-rb-word">{item.short ?? item.label}<ChevronDown size={11} aria-hidden="true" focusable="false" /></span>}
      </button>
      {open ? (
        <span className={item.grid ? "fo-rb-menu fo-rb-gallery" : "fo-rb-menu"} role="menu" aria-label={item.label}
          style={item.grid ? ({ "--fo-gallery-cols": item.grid } as CSSProperties) : undefined}
          onKeyDown={(e) => {
            const els = [...e.currentTarget.querySelectorAll<HTMLElement>("[role^=menuitem]:not([disabled])")];
            const at = els.indexOf(document.activeElement as HTMLElement);
            // A gallery moves by tile with ←/→ and by row with ↑/↓.
            if (item.grid && (e.key === "ArrowRight" || e.key === "ArrowLeft")) { e.preventDefault(); els[(at + (e.key === "ArrowRight" ? 1 : -1) + els.length) % els.length]?.focus(); }
            else if (item.grid && e.key === "ArrowDown") { e.preventDefault(); els[Math.min(at + item.grid, els.length - 1)]?.focus(); }
            else if (item.grid && e.key === "ArrowUp") { e.preventDefault(); els[Math.max(at - item.grid, 0)]?.focus(); }
            else if (e.key === "ArrowDown") { e.preventDefault(); els[(at + 1) % els.length]?.focus(); }
            else if (e.key === "ArrowUp") { e.preventDefault(); els[(at - 1 + els.length) % els.length]?.focus(); }
            else if (e.key === "Home") { e.preventDefault(); els[0]?.focus(); }
            else if (e.key === "End") { e.preventDefault(); els[els.length - 1]?.focus(); }
            else if (e.key === "Escape" || e.key === "Tab") { if (e.key === "Escape") e.preventDefault(); e.stopPropagation(); setOpen(false); if (e.key === "Escape") back(); }
          }}>
          {entries.map((en, i) => en.sep ? <span key={i} role="separator" className="fo-rb-menu-sep" /> : en.heading ? (
            <span key={i} role="presentation" className="fo-rb-menu-head">{en.label}</span>
          ) : en.preview ? (
            <button key={i} type="button" role="menuitem" className="fo-rb-tile" aria-label={en.label} data-tip={en.label}
              disabled={en.disabled} tabIndex={-1} onMouseDown={(e) => e.preventDefault()}
              onClick={() => { setOpen(false); onUsed(); en.run(); }}>
              <span className="fo-rb-tile-pic" aria-hidden="true">{en.preview}</span>
            </button>
          ) : (
            <button key={i} type="button" role={en.checked === undefined ? "menuitem" : "menuitemradio"} aria-checked={en.checked}
              disabled={en.disabled} tabIndex={-1} onMouseDown={(e) => e.preventDefault()}
              {...(en.shortcut ? { "aria-keyshortcuts": keyLabel(en.shortcut, false).split(" / ")[0]!.replace(/Ctrl/g, "Control") } : {})}
              onClick={() => { setOpen(false); onUsed(); en.run(); }}>
              {en.icon ? <en.icon size={15} aria-hidden="true" focusable="false" /> : <span className="fo-rb-menu-gap" aria-hidden="true" />}
              <span>{en.label}</span>
              {en.shortcut ? <kbd className="fo-rb-menu-key" aria-hidden="true">{keyLabel(en.shortcut)}</kbd> : null}
              {en.checked ? <span className="fo-rb-menu-check" aria-hidden="true">✓</span> : null}
            </button>
          ))}
        </span>
      ) : null}
    </span>
  );
}

/** How a KeyTip is typed, as shown in tooltips: "Alt, N" or "Alt, N, T". */
export function keyPath(tab: string, tool?: string): string {
  return ["Alt", tab, ...(tool ? [tool.split("").join(", ")] : [])].join(", ");
}

/** Every tab's and tool's KeyTips at full width, for the Help tab's list. */
export function allKeyPaths(tabs: RibbonTab[], commands: Command[]): { tab: string; tip: string; tools: { label: string; path: string }[] }[] {
  const byId = new Map(commands.map((c) => [c.id, c]));
  return tabs.map((t) => {
    // The same words the ribbon assigns its codes from (Ribbon's `units`), so the codes agree.
    const units = t.groups.flatMap((g) => [
      ...g.items.map((it) => ({ name: "cmd" in it ? byId.get(it.cmd)?.label ?? it.cmd : it.label, key: "cmd" in it ? it.short ?? byId.get(it.cmd)?.label ?? it.cmd : "menu" in it ? it.short ?? it.label : it.label })),
      ...(g.launcher && byId.get(g.launcher.cmd) ? [{ name: g.launcher.label, key: `${g.label} more` }] : [])]);
    const codes = assignKeyTips(units.map((u) => u.key));
    return { tab: t.label, tip: t.tip, tools: units.map((u, i) => ({ label: u.name, path: keyPath(t.tip, codes[i]) })) };
  });
}
