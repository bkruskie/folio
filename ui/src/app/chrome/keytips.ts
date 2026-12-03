// KeyTips, as in Word (ADR-0062): press and release Alt (or press F10) and every ribbon tab shows a
// letter; press it and every tool on that tab shows one or two letters; press those to run the
// tool. Alt+letter opens a tab directly. Esc goes back one level, then leaves. Pure functions here;
// the key handling is in Ribbon.tsx.

/** Codes for `labels`, unique and not clashing with `taken`: the first free letter of a word in
 *  the label, else the first free letter of the label, else a letter and a digit. */
export function assignKeyTips(labels: string[], taken: Iterable<string> = []): string[] {
  const used = new Set([...taken].map((t) => t.toUpperCase()));
  const out: string[] = [];
  for (const label of labels) {
    const words = label.toUpperCase().replace(/[^A-Z0-9 ]/g, " ").split(/\s+/).filter(Boolean);
    const initials = words.map((w) => w[0]!);
    const letters = [...label.toUpperCase().replace(/[^A-Z0-9]/g, "")];
    let code = [...initials, ...letters].find((ch) => !used.has(ch));
    if (!code) {
      const first = initials[0] ?? "Z";
      for (let i = 1; i < 10 && !code; i += 1) if (!used.has(`${first}${i}`)) code = `${first}${i}`;
      for (let i = 1; !code; i += 1) if (!used.has(`Z${i}`)) code = `Z${i}`;
    }
    used.add(code);
    out.push(code);
  }
  return out;
}

/** What the typed keys mean against the codes on show: a code that matches, more keys needed, or
 *  nothing (start again). */
export function matchKeyTip(buffer: string, codes: string[]): { hit: string } | { wait: true } | { miss: true } {
  const b = buffer.toUpperCase();
  if (codes.includes(b)) return { hit: b };
  if (codes.some((c) => c.startsWith(b))) return { wait: true };
  return { miss: true };
}

/** The letter or digit a key press types for KeyTips (layout-independent for letters), or null. */
export function keyTipChar(e: Pick<KeyboardEvent, "key" | "code">): string | null {
  if (/^Key[A-Z]$/.test(e.code)) return e.code.slice(3);
  if (/^Digit[0-9]$/.test(e.code)) return e.code.slice(5);
  if (/^[a-z0-9]$/i.test(e.key)) return e.key.toUpperCase();
  return null;
}
