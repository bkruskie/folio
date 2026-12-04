// The command palette (Ctrl/⌘+K, or Ctrl/⌘+Shift+K anywhere, including inside the paper where
// Ctrl/⌘+K inserts a link as in Word and Docs) and the keyboard shortcut sheet (Ctrl/⌘+/).
// Every action of the window is listed, searchable, with its shortcut; an action that cannot run
// now says why instead of disappearing.
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Dialog as AriaDialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { Search, X } from "lucide-react";
import { filterCommands, generalKeys, keyLabel, matchesShortcut, type Command } from "./commands.ts";
import { shortcuts as paperShortcuts } from "./paper/LayoutBar.tsx";
import { t, useT } from "../i18n/index.ts";
import "./guide.css";

/** Run the commands' global shortcuts from anywhere in the window. A key the focused control has
 *  already used (the paper's own shortcuts, a menu) is left alone. */
export function useGlobalShortcuts(commands: Command[]) {
  const ref = useRef(commands);
  ref.current = commands;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      for (const c of ref.current) {
        if (!c.global || !c.shortcut || !matchesShortcut(e, c.shortcut)) continue;
        e.preventDefault();
        if (!c.unavailable) c.run();
        return;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

export function CommandPalette({ commands, open, onClose }: { commands: Command[]; open: boolean; onClose: () => void }) {
  const t = useT();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listId = useId();
  const hintId = useId();
  const listRef = useRef<HTMLUListElement>(null);
  const shown = useMemo(() => filterCommands(commands, query), [commands, query]);
  useEffect(() => { if (open) { setQuery(""); setActive(0); } }, [open]);
  useEffect(() => { setActive(0); }, [query]);
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [active]);
  const run = (c: Command | undefined) => {
    if (!c || c.unavailable) return;
    onClose();
    // After the palette has closed and given focus back, so the command can move focus itself.
    setTimeout(() => c.run(), 0);
  };
  const optId = (i: number) => `${listId}-${i}`;
  let lastGroup = "";
  return (
    <ModalOverlay className="bp-modal-overlay fo-palette-overlay" isOpen={open} isDismissable onOpenChange={(o) => { if (!o) onClose(); }}>
      <Modal className="fo-palette-modal">
        <AriaDialog className="fo-palette" aria-label={t("palette.commandPalette")}>
          <div className="fo-palette-search">
            <Search size={16} aria-hidden="true" focusable="false" />
            <input autoFocus role="combobox" aria-expanded="true" aria-controls={listId} aria-autocomplete="list"
              aria-activedescendant={shown.length ? optId(active) : undefined} aria-describedby={hintId}
              aria-label={t("palette.searchActions")} placeholder={t("palette.typeAnActionImportCite")} value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "ArrowDown") { e.preventDefault(); setActive((a) => Math.min(shown.length - 1, a + 1)); }
                else if (e.key === "ArrowUp") { e.preventDefault(); setActive((a) => Math.max(0, a - 1)); }
                else if (e.key === "Home" && e.ctrlKey) { e.preventDefault(); setActive(0); }
                else if (e.key === "End" && e.ctrlKey) { e.preventDefault(); setActive(shown.length - 1); }
                else if (e.key === "Enter") { e.preventDefault(); run(shown[active]); }
              }} />
            <button type="button" className="fo-iconbtn" aria-label={t("palette.closeTheCommandPalette")} onClick={onClose}><X size={15} aria-hidden="true" /></button>
          </div>
          <p id={hintId} className="fo-sr-only">{t("palette.useTheUpAndDown", { shownCount: shown.length })}</p>
          <ul className="fo-palette-list" role="listbox" id={listId} aria-label={t("palette.actions")} ref={listRef}>
            {shown.map((c, i) => {
              const Icon = c.icon;
              const head = c.group !== lastGroup && !query ? c.group : null;
              lastGroup = c.group;
              return (
                <li key={c.id} id={optId(i)} role="option" data-index={i} aria-selected={i === active} aria-disabled={c.unavailable ? true : undefined}
                  className="fo-palette-item" data-group-start={head ? "" : undefined} data-group={head ?? undefined}
                  onMouseMove={() => setActive(i)} onClick={() => run(c)}>
                  <span className="fo-palette-icon" aria-hidden="true">{Icon ? <Icon size={15} focusable="false" /> : null}</span>
                  <span className="fo-palette-label">
                    {c.label}
                    {query ? <span className="fo-muted"> · {c.group}</span> : null}
                    {c.unavailable ? <span className="fo-palette-why">{c.unavailable}</span> : null}
                  </span>
                  {c.shortcut ? <kbd className="fo-kbd">{keyLabel(c.shortcut)}</kbd> : null}
                </li>
              );
            })}
            {shown.length === 0 ? <li className="fo-palette-none" role="option" aria-selected="false" aria-disabled="true">{t("palette.noActionMatchesTryFewer", { query })}</li> : null}
          </ul>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

/** Every shortcut: the window's commands, keys that work everywhere, and the paper's. */
export function ShortcutSheet({ commands, open, onClose, onTour }: { commands: Command[]; open: boolean; onClose: () => void; onTour?: (() => void) | undefined }) {
  const t = useT();
  const withKeys = commands.filter((c) => c.shortcut);
  return (
    <ModalOverlay className="bp-modal-overlay" isOpen={open} isDismissable onOpenChange={(o) => { if (!o) onClose(); }}>
      <Modal className="bp-modal">
        <AriaDialog className="bp-dialog fo-sheetdialog">
          <div className="bp-dialog-plate">
            <Heading slot="title">{t("palette.keyboardShortcuts")}</Heading>
          </div>
          <div className="bp-dialog-body fo-keys" tabIndex={0} role="group" aria-label={t("palette.shortcuts")}>
            <p className="fo-muted">{t("palette.ctrlOnWindowsAndLinux", { keyLabelModK: keyLabel("Mod+K") })}</p>
            <KeyTable caption="Folio" rows={withKeys.map((c) => [c.label, keyLabel(c.shortcut!)])} />
            <KeyTable caption={t("palette.movingAround")} rows={generalKeys()} />
            <KeyTable caption={t("palette.inThePaper")} rows={paperShortcuts().map(([what, k]) => [what, keyLabel(k)])} />
          </div>
          <div className="bp-dialog-actions">
            {onTour ? <button type="button" className="fo-secondary" onClick={() => { onClose(); onTour(); }}>{t("palette.takeTheTour")}</button> : null}
            <button type="button" className="fo-primary" onClick={onClose}>{t("palette.close")}</button>
          </div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

export function KeyTable({ caption, rows }: { caption: string; rows: [string, string][] }) {
  const t = useT();
  return (
    <table className="fo-keytable">
      <caption>{caption}</caption>
      <thead><tr><th scope="col">{t("palette.action")}</th><th scope="col">{t("palette.keys")}</th></tr></thead>
      <tbody>{rows.map(([what, k]) => <tr key={what}><th scope="row">{what}</th><td><kbd className="fo-kbd">{k}</kbd></td></tr>)}</tbody>
    </table>
  );
}
