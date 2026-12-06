// Screenshots of the wave-16 tools for the owner's review (pictures from a file, Picture Format,
// captions, text boxes, endnotes, index, hyphenation, Fix all) and of wave 17 (ADR-0076: the Index
// dialog, Mark Entry's "See" cross-reference, letter headings and two columns, Hyphenation
// options, endnotes at the end of each section, no tooltip over an open gallery). Best effort: a step that cannot be
// reached is reported and the rest go on.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/wave16-shots.mjs [out folder]
import { copyFileSync } from "node:fs";
import { join } from "node:path";
import { Scenario, para, heading, doc, sleep } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/wave16-shots";
const s = new Scenario("wave16", out);
let page;
const missed = [];
async function shot(name) { await sleep(500); await page.screenshot({ path: `${out}/${name}.png` }); console.log(`${out}/${name}.png`); }
async function step(name, fn) {
  try { await fn(); } catch (e) { missed.push(`${name}: ${String(e.message || e).split("\n").slice(0,3).join(" | ")}`); await page.keyboard.press("Escape").catch(() => {}); }
}
const rb = () => page.locator(".fo-ribbon");
const tab = (n) => page.getByRole("tab", { name: n, exact: true }).click();

try {
  const b = await s.computer();
  if (process.env.PICTURE) copyFileSync(process.env.PICTURE, join(b.data, "fixtures", "chart.png"));
  const pid = await s.createProject(b, "Urban heat");
  const v = await s.newPaper(b, pid, "Trees and city heat");
  await s.savePaper(b, pid, v, doc(
    heading(1, "Trees and city heat"),
    para("Street trees lower the temperature of the pavement beneath them by shading it and by evaporating water."),
    para("Their effect is a lot stronger in the afternoon. The effect is a lot larger on dark asphalt than on concrete."),
    para("Cities that plant along their widest roads see the largest change, because those roads store the most heat."),
    para("Planting programmes also need water, and dry summers limit what young trees can do.")));
  page = await s.page(b, { viewport: { width: 1440, height: 900 } });
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });

  await step("picture from a file", async () => {
    await page.locator(".fo-prose p").nth(1).click();
    await tab("Insert");
    await rb().getByRole("button", { name: /Insert a picture|Pictures/ }).first().click();
    await shot("01-insert-pictures-menu");
    await page.getByRole("menuitem", { name: /From a file/ }).click();
    await sleep(1500);
    await shot("02-picture-figure-form");
    const form = page.getByRole("dialog", { name: "Place a figure" });
    await form.getByRole("textbox").first().fill("Shade and pavement temperature");
    await form.locator("textarea").first().fill("Bar chart: sunlit asphalt 58 °C, shaded asphalt 38 °C, sunlit concrete 46 °C, shaded concrete 33 °C.");
    await form.getByRole("button", { name: /Insert figure/ }).click();
    await sleep(800);
    await shot("02b-after-insert");
  });
  await step("picture format", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("Picture Format");
    await shot("03-picture-format-tab");
    await rb().getByRole("button", { name: /Wrap text/ }).first().click();
    await shot("04-wrap-menu");
    await page.locator(".fo-rb-menu").getByText("Square", { exact: true }).click();
    await sleep(300);
    await shot("05-picture-square-wrap");
  });
  await step("alt text and credit", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("Picture Format");
    await rb().getByRole("button", { name: /Alt text/ }).first().click();
    await page.getByRole("dialog", { name: "Alt text" }).waitFor();
    await shot("05a-alt-text-dialog");
    await page.keyboard.press("Escape");
    await page.locator(".fo-prose img").first().click({ force: true });
    await rb().getByRole("button", { name: /Credit/ }).first().click();
    await page.getByRole("dialog", { name: "Credit" }).waitFor();
    await shot("05b-credit-dialog");
    await page.keyboard.press("Escape");
  });
  await step("caption", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("References");
    await rb().getByRole("button", { name: /caption/i }).first().click();
    await shot("06-caption-dialog");
    await page.keyboard.press("Escape");
  });
  // Wave 17: resize with the handles, the Width field, crop by dragging and Crop margins,
  // rotate, caption numbering with chapters, a listing caption.
  const pic = () => page.locator(".fo-prose .fo-figure").first();
  await step("resize with handles", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("Picture Format");
    await shot("20-picture-format-wave17");
    const h = pic().locator('.fo-figure-handle[data-h="se"]');
    const b = await h.boundingBox();
    if (!b) throw new Error("no resize handle");
    await page.mouse.move(b.x + 4, b.y + 4);
    await page.mouse.down();
    await page.mouse.move(b.x - 120, b.y - 60, { steps: 8 });
    await shot("21-resizing-live");
    await page.mouse.up();
    await sleep(300);
    await shot("22-resized");
    const field = rb().getByLabel(/Picture width in per cent/);
    await field.focus();
    await page.keyboard.press("Shift+ArrowUp");
    await sleep(300);
    await shot("23-width-field");
  });
  await step("crop by dragging", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await rb().getByRole("button", { name: /Crop the picture|^Crop$/ }).first().click();
    await page.locator(".fo-rb-menu").getByText("Crop by dragging", { exact: true }).click();
    await sleep(300);
    const h = pic().locator('.fo-crop-handle[data-h="w"]');
    const b = await h.boundingBox();
    if (!b) throw new Error("no crop handle");
    await page.mouse.move(b.x + 2, b.y + 8);
    await page.mouse.down();
    await page.mouse.move(b.x + 70, b.y + 8, { steps: 6 });
    await page.mouse.up();
    await shot("24-crop-dragging");
    await page.keyboard.press("Enter");
    await sleep(400);
    await shot("25-cropped");
  });
  await step("crop margins", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await rb().getByRole("button", { name: /Crop the picture|^Crop$/ }).first().click();
    await page.locator(".fo-rb-menu").getByText("Crop margins…", { exact: true }).click();
    const d = page.getByRole("dialog", { name: "Crop" });
    await d.waitFor();
    await d.getByLabel("Bottom").fill("15");
    await sleep(300);
    await shot("26-crop-margins-dialog");
    await d.getByRole("button", { name: "OK" }).click();
    await d.waitFor({ state: "detached", timeout: 5000 });
  });
  await step("rotate", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await rb().getByRole("button", { name: /Rotate or flip/ }).first().click();
    await shot("27-rotate-menu");
    await page.locator(".fo-rb-menu").getByText("Rotate right 90°", { exact: true }).click();
    await sleep(500);
    await shot("28-rotated");
  });
  await step("caption numbering", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("References");
    await rb().getByRole("button", { name: /caption/i }).first().click();
    await page.getByRole("button", { name: "Numbering…" }).click();
    await page.getByLabel("Include chapter number").check();
    await shot("29-caption-numbering");
    await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
    await sleep(600);
    await shot("30-caption-dialog-chapter");
    await page.keyboard.press("Escape");
    await sleep(800);
    await page.locator(".fo-prose .fo-figure").first().scrollIntoViewIfNeeded();
    await shot("31-figure-numbered-by-chapter");
  });
  await step("text box", async () => {
    await page.locator(".fo-prose p").nth(3).click({ force: true });
    await page.keyboard.press("End");
    await tab("Insert");
    await rb().getByRole("button", { name: /text box/i }).first().click();
    await page.keyboard.type("Key term: the urban heat island.");
    await shot("07-text-box");
  });
  await step("index", async () => {
    // Select words in the paper with the mouse: a drag across them.
    const selectText = async (words) => {
      const r = await page.evaluate((w) => {
        const p = [...document.querySelectorAll(".fo-prose p")].find((x) => x.textContent.includes(w));
        const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
        for (let n = walker.nextNode(); n; n = walker.nextNode()) {
          const i = n.textContent.lastIndexOf(w);
          if (i < 0) continue;
          const range = document.createRange();
          range.setStart(n, i); range.setEnd(n, i + w.length);
          range.startContainer.parentElement.scrollIntoView({ block: "center" });
          const b = range.getBoundingClientRect();
          return { x0: b.left, x1: b.right, y: b.top + b.height / 2 };
        }
        return null;
      }, words);
      if (!r) throw new Error(`no "${words}" in the paper`);
      await page.mouse.move(r.x0 + 0.5, r.y);
      await page.mouse.down();
      await page.mouse.move(r.x1 - 0.5, r.y, { steps: 5 });
      await page.mouse.up();
    };
    // Only the full stop selected: refused with a clear message (punctuation is not an entry).
    await page.locator(".fo-prose p").nth(1).click();
    await selectText("concrete.");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Shift+ArrowLeft");
    await sleep(200);
    await tab("References");
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    await page.getByRole("dialog").getByRole("button", { name: /^Mark$/ }).click();
    await shot("09a-mark-punctuation-refused");
    await page.keyboard.press("Escape");
    // "concrete." selected with its full stop: the entry reads "concrete"; Mark all ignores case.
    await selectText("concrete.");
    await sleep(200);
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    await shot("09-mark-index-entry");
    const markAll = page.getByRole("dialog").getByRole("button", { name: /^Mark all$/ });
    if (await markAll.count()) await markAll.click();
    await page.keyboard.press("Escape");
    // A cross-reference: "Asphalt. See Pavement" (Word's "Cross-reference: See …").
    await selectText("asphalt");
    await sleep(200);
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    const mark = page.getByRole("dialog", { name: "Mark Index Entry" });
    await mark.getByRole("textbox", { name: "Main entry" }).fill("Asphalt");
    await mark.getByRole("radio", { name: /Cross-reference/ }).check();
    await mark.getByRole("textbox", { name: "Entry the cross-reference points to" }).fill("Pavement");
    await shot("09b-mark-entry-see");
    await mark.getByRole("button", { name: /^Mark$/ }).click();
    await selectText("pavement");
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    await page.getByRole("dialog", { name: "Mark Index Entry" }).getByRole("textbox", { name: "Main entry" }).fill("Pavement");
    await page.getByRole("dialog", { name: "Mark Index Entry" }).getByRole("button", { name: /^Mark$/ }).click();
    await selectText("Cities");
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    await page.getByRole("dialog", { name: "Mark Index Entry" }).getByRole("button", { name: /^Mark$/ }).click();
    await page.locator(".fo-prose p").last().click();
    await page.keyboard.press("End");
    await rb().getByRole("button", { name: /Insert Index|Insert index/ }).first().click();
    const idx = page.getByRole("dialog", { name: "Index" });
    await idx.getByRole("combobox", { name: "Columns" }).selectOption("2");
    await idx.getByRole("checkbox", { name: /Letter headings/ }).check();
    await shot("10a-index-dialog");
    await idx.getByRole("button", { name: "Insert" }).click();
    await sleep(600);
    await page.locator(".fo-prose").evaluate((el) => el.lastElementChild?.scrollIntoView());
    await shot("10-index");
  });
  await step("hyphenation", async () => {
    await tab("Layout");
    await rb().getByRole("button", { name: /Hyphenation/ }).first().click();
    await shot("11-hyphenation-menu");
    await page.getByRole("menuitem", { name: /Hyphenation options/ }).click();
    const h = page.getByRole("dialog", { name: "Hyphenation options" });
    await h.getByRole("checkbox", { name: /automatically/ }).check();
    await h.getByRole("combobox", { name: "Language of the paper" }).selectOption("fr");
    await shot("11b-hyphenation-options-french");
    await h.getByRole("combobox", { name: "Language of the paper" }).selectOption("en-GB");
    await shot("11a-hyphenation-options");
    await h.getByRole("button", { name: "Apply" }).click();
    await sleep(400);
    // The tooltip of a gallery's button is hidden while its gallery is open (hover, then open).
    await tab("Insert");
    const eq = rb().getByRole("button", { name: "Insert an equation" });
    await eq.hover();
    await sleep(400);
    await eq.click();
    await shot("11c-gallery-without-tooltip");
    await page.keyboard.press("Escape");
  });
  await step("fix all", async () => {
    await tab("Review");
    await rb().getByRole("button", { name: /Writing check|Check writing/ }).first().click();
    await sleep(1500);
    const all = page.getByRole("button", { name: /Fix all/ }).first();
    await all.waitFor({ timeout: 5000 });
    await all.click();
    await shot("12-fix-all-preview");
  });
  await step("endnotes", async () => {
    // Close what the Fix all step left open (its preview and the side panel).
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    const close = page.getByRole("button", { name: "Close this panel" });
    if (await close.count()) await close.first().click();
    await page.locator(".fo-prose p").nth(2).click({ force: true });
    await page.keyboard.press("End");
    await tab("References");
    await rb().getByRole("button", { name: /Insert Endnote|Insert endnote/ }).first().click();
    await page.keyboard.type("Measured at 3 pm in July.");
    await sleep(300);
    await shot("08a-references-tab-endnote");
    await page.keyboard.press("Control+Enter");
    // A second section (Layout › Breaks ▾ › Section break, next page) with its own endnote.
    await page.locator(".fo-prose p").nth(3).click({ force: true });
    await page.keyboard.press("Home");
    await tab("Layout");
    await rb().getByRole("button", { name: /^Breaks/ }).first().click();
    await page.getByRole("menuitem", { name: /Section break \(next page\)/ }).click();
    await page.locator(".fo-prose p").last().click({ force: true });
    await page.keyboard.press("End");
    await tab("References");
    await rb().getByRole("button", { name: /Insert Endnote|Insert endnote/ }).first().click();
    await page.keyboard.type("Young trees need two summers of watering.");
    await page.keyboard.press("Control+Enter");
    await sleep(300);
    await rb().getByRole("button", { name: "Footnote and endnote options" }).click();
    const fe = page.getByRole("dialog", { name: "Footnote and Endnote" });
    await fe.getByRole("combobox", { name: "Where endnotes go" }).selectOption("end_of_section");
    await shot("08-footnote-endnote-dialog");
    await fe.getByRole("button", { name: "Apply" }).click();
    await sleep(600);
    await page.locator(".fo-endnotes").first().scrollIntoViewIfNeeded();
    await shot("08b-endnotes-end-of-section");
  });
} finally {
  await s.close?.();
}
console.log(missed.length ? `missed:\n${missed.join("\n")}` : "all steps reached");
