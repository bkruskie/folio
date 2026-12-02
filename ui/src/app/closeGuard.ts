// Closing Folio never loses the last words typed. Autosave waits for a pause in typing; a student
// who types and closes the window at once (or switches away and the computer sleeps) would lose
// what was typed in that pause. Every open autosaver registers here, and:
//   * when the window is hidden, everything unsaved is saved at once;
//   * when the desktop window is asked to close, it closes only after those saves finish (or
//     after a few seconds if the core does not answer, so the window can always close);
//   * in a browser tab, leaving with unsaved words asks first, and the save starts meanwhile.

export interface Flushable {
  /** Whether there are changes the core has not accepted yet. */
  unsaved(): boolean;
  /** Save now; resolves when saved or failed. */
  flush(): Promise<void>;
}

const open = new Set<Flushable>();

export function registerSaver(s: Flushable): () => void {
  open.add(s);
  return () => { open.delete(s); };
}

export function anythingUnsaved(): boolean {
  for (const s of open) if (s.unsaved()) return true;
  return false;
}

/** Save everything unsaved, waiting at most `limitMs`. Resolves true when nothing is left unsaved. */
export async function saveEverything(limitMs = 5000): Promise<boolean> {
  const all = Promise.allSettled([...open].map((s) => s.flush()));
  await Promise.race([all, new Promise((r) => setTimeout(r, limitMs))]);
  return !anythingUnsaved();
}

let installed = false;
let closing = false;
let refusedOnce = false;

/** What the desktop window does when asked to close: save first. If something still could not
 *  be saved (the save indicator says why), the first request keeps the window open; asking
 *  again closes it. Returns whether the window may close now. */
export async function beforeWindowCloses(): Promise<boolean> {
  closing = true;
  const ok = await saveEverything();
  if (ok || refusedOnce) return true;
  refusedOnce = true;
  closing = false;
  return false;
}

/** Install the window hooks once (main.tsx). `onClose` registers the desktop window's close
 *  request handler, which keeps the window open when it answers false. */
export function installCloseGuard(onClose?: (mayClose: () => Promise<boolean>) => void): void {
  if (installed) return;
  installed = true;
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden" && anythingUnsaved()) void saveEverything();
  });
  window.addEventListener("beforeunload", (e) => {
    if (closing || !anythingUnsaved()) return;
    void saveEverything();
    e.preventDefault();
    e.returnValue = "";
  });
  onClose?.(beforeWindowCloses);
}
