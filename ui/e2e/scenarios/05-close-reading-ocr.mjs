// Amara, an English literature student, close-reads a novel she only has as photographs of the
// printed pages. She imports a page, expects Folio to read its words (OCR), and saves several
// short quotations with their exact place, then cites them in her essay.
import { seg, newId } from "./lib.mjs";
import { evidencePanel } from "../ui.mjs";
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
  // The book the page comes from (so each quotation names its source).
  const book = await b.execute((await import("./lib.mjs")).command("source.create", pid, { kind: "book", asset_id: pic.id, fields: { title: "Counting Boats", authors: [{ family: "Adeyemi", given: "Tolu" }], issued: "2019", publisher: "Harbour Press" } }));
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
  // R7: words cut from OCR text are "found in OCR text" until she compares them with the picture.
  s.expect(ev.length === 3 && ev.every((e) => e.ocr === "unconfirmed"), "each OCR quotation waits to be compared with the picture");
  const { command, doc, para } = await import("./lib.mjs");
  const view = await s.newPaper(b, pid, "Close reading");
  const cited = { type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text: "“She counted them twice” " },
    { type: "citation", attrs: { citationId: newId("cit"), claimId: null, evidenceIds: [ev[1].id], sourceIds: [book.id], locator: "1" } }] };
  await s.savePaper(b, pid, view, doc(cited), []);
  const check = await b.query("citations.check", { style: "mla9" });
  const step3 = check.units.find((u) => u.evidence_id === ev[1].id)?.steps.find((x) => x.step === 3);
  s.expect(step3?.status === "attention" && /OCR text/.test(step3.detail), `the citation check says it was found in the OCR text, not yet checked (“${step3?.detail}”)`);
  const page = await s.page(b);
  await evidencePanel(page);
  const compare = page.getByRole("button", { name: "Compare with the picture" }).first();
  if (s.expect(await compare.waitFor({ timeout: 15000 }).then(() => true, () => false), "the evidence offers to compare the words with the picture")) {
    await compare.click();
    const dlg = page.getByRole("dialog", { name: "Compare with the picture" });
    await dlg.getByRole("img").waitFor({ timeout: 15000 });
    await s.shot(page, "ocr-compare");
    await dlg.getByRole("button", { name: "The words match the picture" }).click();
    await dlg.waitFor({ state: "detached", timeout: 10000 }).catch(() => {});
  }
  const after = await b.query("evidence.list", {});
  s.expect(after.filter((e) => e.ocr === "matches").length === 1, "the one she compared is checked by her; the others still wait");
  const rep = await b.execute(command("originality.check", pid, { document_id: view.summary.id })).catch((e) => ({ error: e.message }));
  s.step(`originality check: ${rep.error ? rep.error : "queued"}`);
}
