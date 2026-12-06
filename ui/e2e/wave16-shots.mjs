// Screenshots of the wave-16 tools for the owner's review (pictures from a file, Picture Format,
// captions, text boxes, endnotes, index, hyphenation, Fix all). Best effort: a step that cannot be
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
  await step("caption", async () => {
    await page.locator(".fo-prose img").first().click({ force: true });
    await tab("References");
    await rb().getByRole("button", { name: /caption/i }).first().click();
    await shot("06-caption-dialog");
    await page.keyboard.press("Escape");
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
    const p = page.locator(".fo-prose p").nth(1);
    await p.dblclick();
    await tab("References");
    await rb().getByRole("button", { name: /Mark Entry|Mark index entry/ }).first().click();
    await shot("09-mark-index-entry");
    const mark = page.getByRole("dialog").getByRole("button", { name: /^Mark$/ });
    if (await mark.count()) await mark.click();
    await page.keyboard.press("Escape");
    await page.locator(".fo-prose p").last().click();
    await page.keyboard.press("End");
    await rb().getByRole("button", { name: /Insert Index|Insert index/ }).first().click();
    await sleep(600);
    await page.locator(".fo-prose").evaluate((el) => el.lastElementChild?.scrollIntoView());
    await shot("10-index");
  });
  await step("hyphenation", async () => {
    await tab("Layout");
    await rb().getByRole("button", { name: /Hyphenation/ }).first().click();
    await shot("11-hyphenation-menu");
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
    await page.locator(".fo-prose p").nth(2).click({ force: true });
    await page.keyboard.press("End");
    await tab("References");
    await rb().getByRole("button", { name: /Insert Endnote|Insert endnote/ }).first().click();
    await page.keyboard.type("Measured at 3 pm in July.");
    await sleep(300);
    await shot("08a-references-tab-endnote");
    await page.keyboard.press("Control+k");
    await page.keyboard.type("Footnote and Endnote");
    await sleep(400);
    await page.keyboard.press("Enter");
    await shot("08-footnote-endnote-dialog");
    await page.keyboard.press("Escape");
  });
} finally {
  await s.close?.();
}
console.log(missed.length ? `missed:\n${missed.join("\n")}` : "all steps reached");
