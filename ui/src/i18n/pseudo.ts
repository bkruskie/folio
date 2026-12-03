// Pseudo-locales for testing the interface (ADR-0062). Every letter of a message's own words is
// swapped for an accented one and the text is made about a third longer, as German or Spanish
// often are: an English word left on screen is plainly untranslated, and a box that cuts its text
// off shows. Values (names, titles, numbers) are left as they are.

const ACCENTED: Record<string, string> = {
  a: "à", b: "ƀ", c: "ç", d: "ð", e: "é", f: "ƒ", g: "ĝ", h: "ĥ", i: "î", j: "ĵ", k: "ķ", l: "ļ", m: "ɱ",
  n: "ñ", o: "ö", p: "þ", q: "ǫ", r: "ŕ", s: "š", t: "ţ", u: "û", v: "ṽ", w: "ŵ", x: "ẋ", y: "ý", z: "ž",
  A: "Å", B: "Ɓ", C: "Ç", D: "Ð", E: "É", F: "Ƒ", G: "Ĝ", H: "Ĥ", I: "Î", J: "Ĵ", K: "Ķ", L: "Ļ", M: "Ṁ",
  N: "Ñ", O: "Ö", P: "Þ", Q: "Ǫ", R: "Ŕ", S: "Š", T: "Ţ", U: "Û", V: "Ṽ", W: "Ŵ", X: "Ẋ", Y: "Ý", Z: "Ž",
};

/** Accented and about 35% longer; a message's own spaces and punctuation are kept. */
export function pseudo(s: string): string {
  if (!/[A-Za-z]/.test(s)) return s;
  const accented = s.replace(/[A-Za-z]/g, (c) => ACCENTED[c] ?? c);
  const letters = s.replace(/[^A-Za-z]/g, "").length;
  const pad = Math.max(1, Math.round(letters * 0.35));
  // Padding goes after the last letter so a sentence's closing punctuation stays where it was.
  const m = /^(.*[^\s.,:;!?…)])([\s.,:;!?…)]*)$/s.exec(accented);
  return m ? `${m[1]}${"·".repeat(pad)}${m[2]}` : `${accented}${"·".repeat(pad)}`;
}

/** As `pseudo`, written right to left (a right-to-left override around each run of words). */
export function pseudoMirrored(s: string): string {
  if (!/[A-Za-z]/.test(s)) return s;
  return `‮${pseudo(s)}‬`;
}

/** True when a text has English letters that did not come through a pseudo-locale. */
export function looksUntranslated(text: string): boolean {
  return /\b[A-Za-z]{3,}\b/.test(text);
}
