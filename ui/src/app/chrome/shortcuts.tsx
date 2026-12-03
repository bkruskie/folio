// File › Options › Keyboard shortcuts (ADR-0065): every command with its keys; choose new keys by
// pressing them; a clash asks Replace or Cancel; reset one or all. Kept per user in the web view's
// storage. Keys the window needs for itself (copy, paste, cut, undo, redo, select all, Esc, Tab,
// F6) cannot be given to a command.
import { useMemo, useState, useSyncExternalStore } from "react";
import { keyLabel, matchesShortcut, type Command } from "../commands.ts";
import { RS } from "./ribbonStrings.ts";

export const KEYS_KEY = "folio.keys.v1";
export const RESERVED = ["Mod+C", "Mod+V", "Mod+X", "Mod+Z", "Mod+Y", "Mod+A", "Escape", "Tab", "Shift+Tab", "F6", "Shift+F6"];

let custom: Record<string, string | null> | null = null;
const listeners = new Set<() => void>();
function read(): Record<string, string | null> {
  try { const o = JSON.parse(globalThis.localStorage?.getItem(KEYS_KEY) ?? "{}"); return o && typeof o === "object" ? o as Record<string, string | null> : {}; } catch { return {}; }
}
const get = () => (custom ??= read());
function save(next: Record<string, string | null>) {
  custom = next;
  try { globalThis.localStorage?.setItem(KEYS_KEY, JSON.stringify(next)); } catch { /* a convenience */ }
  for (const l of listeners) l();
}
export const useCustomKeys = () => useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, get, get);
/** Forget the in-memory keys (tests). */
export function resetCustomKeys(): void { custom = null; }

/** The commands with the student's own keys (a chosen key works anywhere in the window). */
export function withCustomKeys(commands: Command[], keys: Record<string, string | null>): Command[] {
  return commands.map((c) => {
    if (!(c.id in keys)) return c;
    const k = keys[c.id];
    if (!k) { const { shortcut: _s, ...rest } = c; void _s; return { ...rest, global: false }; }
    return { ...c, shortcut: k, global: true };
  });
}

/** "Mod+Shift+K" from a key press, or null for a lone modifier. */
export function shortcutOf(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">, mac: boolean): string | null {
  if (["Control", "Meta", "Shift", "Alt"].includes(e.key)) return null;
  const parts = [];
  if (mac ? e.metaKey : e.ctrlKey) parts.push("Mod");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  const k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  parts.push(k);
  return parts.join("+");
}

export function ShortcutsEditor({ commands }: { commands: Command[] }) {
  const keys = useCustomKeys();
  const [q, setQ] = useState("");
  const [recording, setRecording] = useState<string | null>(null);
  const [clash, setClash] = useState<{ id: string; key: string; other: Command } | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const mac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
  const shown = useMemo(() => withCustomKeys(commands, keys), [commands, keys]);
  const list = shown.filter((c) => !q || `${c.label} ${c.group}`.toLowerCase().includes(q.toLowerCase()));
  const K = RS.keys;
  const assign = (id: string, key: string | null) => save({ ...get(), [id]: key });
  const record = (id: string, e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); setRecording(null); return; }
    const k = shortcutOf(e.nativeEvent, mac);
    if (!k) return;
    e.preventDefault();
    if (RESERVED.some((r) => matchesShortcut(e.nativeEvent, r, mac))) { setNote(K.reserved(keyLabel(k))); setRecording(null); return; }
    const other = shown.find((c) => c.id !== id && c.shortcut && c.shortcut.split(" / ").includes(k));
    setRecording(null);
    if (other) { setClash({ id, key: k, other }); return; }
    assign(id, k);
    setNote(null);
  };
  return (
    <section className="fo-keys" aria-label={K.title}>
      <h4 className="fo-bs-sub">{K.title}</h4>
      <div className="fo-keys-tools">
        <input type="search" aria-label={K.search} placeholder={K.search} value={q} onChange={(e) => setQ(e.target.value)} />
        <button type="button" className="fo-secondary" onClick={() => save({})} disabled={!Object.keys(keys).length}>{K.resetAll}</button>
      </div>
      {note ? <p className="fo-muted" role="status">{note}</p> : null}
      {clash ? (
        <div className="fo-keys-clash" role="alertdialog" aria-label={K.clashTitle}>
          <p>{K.clash(keyLabel(clash.key), clash.other.label)}</p>
          <button type="button" className="fo-primary" onClick={() => { save({ ...get(), [clash.other.id]: null, [clash.id]: clash.key }); setClash(null); }}>{K.replace}</button>
          <button type="button" className="fo-secondary" onClick={() => setClash(null)}>{K.cancel}</button>
        </div>
      ) : null}
      <table className="fo-keys-table">
        <thead><tr><th scope="col">{K.command}</th><th scope="col">{K.keys}</th><th scope="col"><span className="fo-sr-only">{K.actions}</span></th></tr></thead>
        <tbody>
          {list.map((c) => (
            <tr key={c.id}>
              <th scope="row">{c.label}<span className="fo-muted"> · {c.group}</span></th>
              <td>{recording === c.id
                ? <input autoFocus readOnly className="fo-keys-rec" aria-label={K.press(c.label)} value={K.pressShort} onKeyDown={(e) => record(c.id, e)} onBlur={() => setRecording(null)} />
                : c.shortcut ? <kbd>{keyLabel(c.shortcut)}</kbd> : <span className="fo-muted">{K.none}</span>}</td>
              <td className="fo-keys-acts">
                <button type="button" className="fo-secondary" aria-label={K.change(c.label)} onClick={() => setRecording(c.id)}>{K.changeShort}</button>
                {c.id in keys ? <button type="button" className="fo-quiet" aria-label={K.reset(c.label)} onClick={() => { const n = { ...get() }; delete n[c.id]; save(n); }}>{K.resetShort}</button> : null}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
