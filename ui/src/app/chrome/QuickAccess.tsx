// The Quick Access Toolbar (ADR-0062), as Word's: a few tools always at hand in the title row,
// even with the ribbon folded away. Undo, Redo, Save and Writing check to start with; any ribbon
// tool can be added (right-click it, or Shift+F10 on it) and the ▾ offers common ones. Kept per
// user in the web view's storage, like the panel sizes. KeyTips: 1, 2, 3… in the order shown.
import { useSyncExternalStore } from "react";
import { Check, ChevronDown } from "lucide-react";
import { announce } from "../../components/guide.tsx";
import { keyLabel, type Command } from "../commands.ts";
import { RibbonMenu } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";

export const QAT_KEY = "folio.qat.v1";
export const QAT_DEFAULT = ["p-undo", "p-redo", "p-save", "p-writing"];
const COMMON = ["p-undo", "p-redo", "p-save", "p-writing", "p-find", "p-cite", "p-comment", "p-footnote", "palette", "export", "p-print"];

interface Qat { ids: string[]; shown: boolean }
let state: Qat | null = null;
const listeners = new Set<() => void>();
function read(): Qat {
  try {
    const o = JSON.parse(globalThis.localStorage?.getItem(QAT_KEY) ?? "null") as Partial<Qat> | null;
    return { ids: Array.isArray(o?.ids) ? o.ids.filter((x): x is string => typeof x === "string").slice(0, 20) : QAT_DEFAULT, shown: o?.shown !== false };
  } catch { return { ids: QAT_DEFAULT, shown: true }; }
}
const get = () => (state ??= read());
function set(next: Qat) {
  state = next;
  try { globalThis.localStorage?.setItem(QAT_KEY, JSON.stringify(next)); } catch { /* a convenience */ }
  for (const l of listeners) l();
}
export const useQat = () => useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, get, get);
export const inQat = (id: string) => get().ids.includes(id);
export function toggleQat(id: string, label: string): void {
  const q = get();
  const on = !q.ids.includes(id);
  set({ ...q, ids: on ? [...q.ids, id] : q.ids.filter((x) => x !== id) });
  announce(on ? RS.qat.added(label) : RS.qat.removed(label));
}
export function setQatShown(shown: boolean): void { set({ ...get(), shown }); }
/** Forget the in-memory toolbar (tests). */
export function resetQat(): void { state = null; }

export function QuickAccess({ commands }: { commands: Command[] }) {
  const q = useQat();
  if (!q.shown) return null;
  const byId = new Map(commands.map((c) => [c.id, c]));
  const tools = q.ids.map((id) => byId.get(id)).filter((c): c is Command => !!c);
  return (
    <div className="fo-qat fo-chrome" role="toolbar" aria-label={RS.qat.label}>
      {tools.map((c, i) => {
        const Icon = c.icon;
        const tip = `${c.label}${c.shortcut ? ` (${keyLabel(c.shortcut)})` : ""}${i < 9 ? ` · Alt, ${i + 1}` : ""}${c.unavailable ? ` — ${c.unavailable}` : ""}`;
        return (
          <span key={c.id} className="fo-qat-item">
            <button type="button" className="fo-iconbtn" aria-label={c.label} data-tip={tip} data-qat={i < 9 ? String(i + 1) : undefined}
              {...(c.pressed !== undefined ? { "aria-pressed": c.pressed } : {})} {...(c.unavailable ? { "aria-disabled": true } : {})}
              onMouseDown={(e) => e.preventDefault()} onClick={() => { if (c.unavailable) announce(c.unavailable); else c.run(); }}>
              {Icon ? <Icon size={15} aria-hidden="true" focusable="false" /> : <span>{c.label.slice(0, 2)}</span>}
            </button>
            {i < 9 ? <span className="fo-keytip fo-qat-tip" aria-hidden="true">{i + 1}</span> : null}
          </span>
        );
      })}
      <RibbonMenu onUsed={() => {}} item={{ menu: "qat", label: RS.qat.customise, short: "", icon: ChevronDown, entries: () => [
        ...COMMON.map((id) => byId.get(id)).filter((c): c is Command => !!c).map((c) => ({ label: c.label, icon: q.ids.includes(c.id) ? Check : undefined, shortcut: c.shortcut, run: () => toggleQat(c.id, c.label) })),
        { sep: true, label: "", run: () => {} },
        { label: RS.qat.hide, run: () => setQatShown(false) },
      ] }} />
    </div>
  );
}
