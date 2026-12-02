// Amara, an English literature student, close-reads a novel she only has as photographs of the
// printed pages. She imports a page, expects Folio to read its words (OCR), and saves several
// short quotations with their exact place, then cites them in her essay.
export const persona = "Humanities student, close reading of a photographed book page (OCR) with many quotations";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "scanned-page.png");
  const pid = await s.createProject(b, "Counting boats: close reading");
  const r = await s.time("import and OCR one photographed page", () => s.importAndWait(b, ["scanned-page.png"]));
  const pic = r.assets.find((a) => a.name === "scanned-page.png");
  s.step(`the picture: ${pic?.extraction} (${pic?.segments} passages)${pic?.extraction_error ? `: ${pic.extraction_error}` : ""}`);
  const text = pic ? await b.query("asset.text", { asset_id: pic.id }).catch(() => null) : null;
  const words = JSON.stringify(text ?? "");
  if (!s.expect(/harbour/i.test(words) && /counted them twice/i.test(words), "OCR read the printed words of the page")) {
    s.limitation("a photographed page that OCR cannot read leaves the student to type the quotation as an observation");
    return;
  }
  // Save three quotations at their exact place.
  const full = text.text;
  let saved = 0;
  for (const q of ["The harbour was quiet when the boats came home.", "She counted them twice", "wrote the number on the inside of her wrist"]) {
    const i = full.indexOf(q);
    if (i < 0) { s.problem(`OCR text does not contain “${q}” exactly`); continue; }
    const before = [...full.slice(0, i)].length;
    try {
      const { command } = await import("./lib.mjs");
      // char positions are in Unicode scalar values as the core counts them.
      await b.execute(command("evidence.capture", pid, { asset_id: pic.id, char_start: before, char_end: before + [...q].length, kind: "quote" }));
      saved++;
    } catch (e) { s.problem(`could not save the quotation “${q}”: ${e.message}`); }
  }
  s.expect(saved === 3, "three quotations saved from the OCR text at their exact place");
  const ev = await b.query("evidence.list", {});
  s.step(`evidence places: ${ev.map((e) => JSON.stringify(e.locator ?? e.place ?? null).slice(0, 60)).join(" | ")}`);
  s.limitation("OCR quotations are matched to the recognised text, not to the picture: a misread letter becomes part of the 'exact' quotation unless the student checks it against the photograph (Glass Screen shows both)");
}
