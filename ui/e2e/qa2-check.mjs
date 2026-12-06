// QA wave 17 (2): the decisions applied to Word's conventions, checked against the real core through
// the screens bridge. At 900 px: no native select shows its chosen option cut off (claim kind, Font,
// Page setup, Table, Cross-reference); the status bar's "Page X of Y" is the page on screen and
// follows scrolling; File › Options has Word's sections (General, Language, Accessibility,
// Proofing, Shortcuts) and the language can be chosen there; "Back" leaves File. Screenshots are
// for a person to look at.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/qa2-check.mjs [out folder]
import { Scenario, para, doc, seg, sleep } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/qa2-check";
const s = new Scenario("qa2", out);
const problems = [];
let page;
const shot = async (name) => { await sleep(350); await page.screenshot({ path: `${out}/${name}.png` }); console.log(`${out}/${name}.png`); };
/** Visible selects whose chosen option's words are wider than the box shows. */
const cutSelects = () => page.evaluate(() => {
  const c = document.createElement("canvas").getContext("2d");
  const r = [];
  for (const el of document.querySelectorAll("select")) {
    if (!el.getClientRects().length || el.closest(".fo-sr-only")) continue;
    const cs = getComputedStyle(el);
    c.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
    const text = el.selectedOptions[0]?.textContent ?? "";
    // Padding on both sides and the arrow (about 20 px).
    const need = c.measureText(text).width + parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight) + 20;
    if (need > el.clientWidth + 1) r.push(`"${text}" needs ${Math.round(need)} px, has ${el.clientWidth}`);
  }
  return r;
});
async function palette(label) {
  await page.locator(".fo-title-search").first().click(); await sleep(300);
  await page.keyboard.type(label); await sleep(300);
  await page.keyboard.press("Enter"); await sleep(600);
}
async function dialogCheck(label, name) {
  await palette(label);
  const cut = await cutSelects();
  for (const c of cut) problems.push(`${name}: select cut off: ${c}`);
  await shot(name);
  await page.keyboard.press("Escape"); await sleep(300);
}

try {
  const b = await s.computer();
  const pid = await s.createProject(b, "Selects and pages");
  const v = await s.newPaper(b, pid, "Long paper");
  const t = seg();
  const long = Array.from({ length: 40 }, (_, i) => para(`Paragraph ${i + 1}. ${"Thresholds are set by engineers, and responsibility follows the people who set them. ".repeat(4)}`));
  await s.savePaper(b, pid, v, doc(
    { type: "heading", attrs: { segmentId: seg(), level: 1 }, content: [{ type: "text", text: "Introduction" }] },
    ...long.slice(0, 20),
    { type: "table", attrs: { segmentId: t, tableTitle: "Days to attribute" }, content: [
      { type: "tableRow", attrs: { segmentId: seg() }, content: ["Year", "Days"].map((x) => ({ type: "tableHeader", attrs: { segmentId: seg() }, content: [para(x)] })) },
      { type: "tableRow", attrs: { segmentId: seg() }, content: ["2021", "19"].map((x) => ({ type: "tableCell", attrs: { segmentId: seg() }, content: [para(x)] })) }] },
    ...long.slice(20)));
  page = await s.page(b, { viewport: { width: 900, height: 900 } });
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });
  await sleep(2500);
  // The status bar's page follows the page on screen, not the cursor.
  // The cursor stays in the first passage; only the view moves.
  await page.locator(".fo-prose p").first().click();
  const status = () => page.locator(".fo-paper-status > span").first().textContent();
  const scrollTo = (end) => page.evaluate((e) => { const c = document.querySelector(".fo-paper-scroll"); c.scrollTop = e ? c.scrollHeight : 0; }, end);
  await scrollTo(false); await sleep(600);
  const first = await status();
  await scrollTo(true); await sleep(600);
  const last = await status();
  console.log(`status at the top: ${first}; at the end: ${last}`);
  if (!/^Page 1 of \d+/.test(first ?? "")) problems.push(`status at the top says "${first}"`);
  const m = /^Page (\d+) of (\d+)/.exec(last ?? "");
  if (!m || m[1] === "1" || m[1] !== m[2]) problems.push(`after scrolling to the end the status says "${last}" (the cursor is still on page 1)`);
  await shot("01-status-end");
  // Native selects at 900 px.
  await page.locator(".fo-prose p").first().click();
  await dialogCheck("Font settings", "02-font");
  await dialogCheck("Page setup", "03-page-setup");
  await page.locator(".fo-prose td").first().click();
  await dialogCheck("Table properties", "04-table");
  await page.locator(".fo-prose p").nth(2).click();
  await dialogCheck("Cross-reference", "05-xref");
  // The claim form in the side panel (at 1440 px the panel is beside the paper, ~340 px wide).
  await page.setViewportSize({ width: 1440, height: 900 }); await sleep(500);
  await palette("Evidence and claims panel");
  await sleep(500);
  const kind = page.locator("#fo-claim-kind");
  if (await kind.count()) {
    await kind.scrollIntoViewIfNeeded();
    await shot("06-claim-kind");
    for (const c of await cutSelects()) problems.push(`claims: select cut off: ${c}`);
    if (!(await page.locator("#fo-claim-kind-note").count())) problems.push("the claim kind has no note under it");
  } else problems.push("the claim form was not found");
  await page.setViewportSize({ width: 900, height: 900 }); await sleep(500);
  // File › Options as Word's.
  await page.keyboard.press("Escape");
  await page.locator(".fo-rb-file, button:has-text('File')").first().click(); await sleep(500);
  await page.locator(".fo-bs-nav [role=tab]", { hasText: "Options" }).click(); await sleep(400);
  const sections = (await page.locator(".fo-opt-nav [role=tab]").allTextContents()).map((x) => x.trim());
  console.log("Options sections:", sections.join(", "));
  if (sections.join() !== "General,Language,Accessibility,Proofing,Shortcuts") problems.push(`Options sections: ${sections.join(", ")}`);
  for (const name of sections) {
    await page.locator(".fo-opt-nav [role=tab]", { hasText: name }).click(); await sleep(300);
    await shot(`07-options-${name.toLowerCase()}`);
  }
  await page.locator(".fo-opt-nav [role=tab]", { hasText: "Language" }).click();
  if (!(await page.getByLabel("Interface language").count())) problems.push("the interface language is not in Options › Language");
  await page.getByRole("button", { name: "Back", exact: true }).click(); await sleep(300);
  if (await page.locator(".fo-backstage").count()) problems.push("Back did not leave File");
} catch (e) {
  problems.push(`failed: ${e.stack ?? e}`);
} finally {
  await s.close();
}
for (const p of problems) console.log(`PROBLEM ${p}`);
console.log(`${problems.length} problems`);
process.exit(problems.length ? 1 : 0);
