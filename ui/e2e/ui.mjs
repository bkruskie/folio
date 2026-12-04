// Helpers for the paper-first window (ADR-0065), shared by the journeys and the scenarios: tools
// are on ribbon tabs, side panels open when asked for, the document tabs show only while a
// source is open, settings are in File › Options.

/** Choose a ribbon tab and click one of its tools (by accessible name; a RegExp or exact words). */
export async function ribbon(page, tab, name) {
  await page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name: tab, exact: true }).click();
  await page.locator(".fo-ribbon").getByRole("button", typeof name === "string" ? { name, exact: true } : { name }).first().click();
}
/** Choose an entry of a ribbon ▾ menu. */
export async function ribbonMenu(page, tab, menu, entry) {
  await page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name: tab, exact: true }).click();
  await page.locator(".fo-ribbon").getByRole("button", { name: menu, exact: true }).first().click();
  await page.getByRole("menu").locator("[role^=menuitem]", { hasText: entry }).first().click();
}
/** The paper in the middle (the document tabs exist only while a source is open). */
export async function toPaper(page) {
  const tabs = page.getByRole("tablist", { name: "Workspace" });
  if (await tabs.count()) await tabs.getByRole("tab").first().click();
}
/** The source being read in the middle. */
export async function toSource(page) {
  const tabs = page.getByRole("tablist", { name: "Workspace" });
  if (await tabs.count()) await tabs.getByRole("tab").nth(1).click();
}
/** Open the sources panel (Research › Sources) unless it is open. */
export async function sourcesPanel(page) {
  if (await page.locator("nav.fo-left:not(.fo-library)").count()) return;
  // Research › Sources opens the Source Manager (ADR-0067); the panel is View › Sources panel.
  await ribbon(page, "View", /^Sources panel/);
  await page.locator("nav.fo-left").waitFor();
}
/** Open the evidence and claims panel unless it is showing. */
export async function evidencePanel(page) {
  if (await page.locator(".fo-right [aria-label='Claims'], .fo-right .fo-evidence").count()) return;
  await ribbon(page, "Research", /^Evidence and claims panel/);
  await page.locator(".fo-right").waitFor();
}
/** The theme, in File › Options. */
export async function theme(page, t) {
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("tab", { name: "Options" }).click();
  await page.getByRole("combobox", { name: "Theme", exact: true }).selectOption(t);
  await page.keyboard.press("Escape");
}
/** File › Info (project details, next steps, the record). */
export async function fileInfo(page) {
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("tab", { name: "Info" }).click();
}
export async function closeFile(page) {
  if (await page.locator(".fo-backstage").count()) await page.keyboard.press("Escape");
}

/** Click a ribbon tool by its accessible name, on whichever tab has it (the open tab first). */
export async function tool(page, name) {
  const tabs = page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab");
  const n = await tabs.count();
  const find = async (exact) => {
    const opts = typeof name === "string" ? { name, exact } : { name };
    const b = page.locator(".fo-ribbon .fo-rb-row").getByRole("button", opts).first();
    return (await b.count()) && (await b.isVisible()) ? b : null;
  };
  for (const exact of typeof name === "string" ? [true, false] : [false]) {
    for (let i = -1; i < n; i++) {
      if (i >= 0) await tabs.nth(i).click();
      const b = await find(exact);
      if (b) { await b.click(); return; }
    }
  }
  throw new Error(`no ribbon tool named ${name}`);
}
/** Close the side panel (right) if it is open. */
export async function closeSide(page) {
  const b = page.getByRole("button", { name: "Close the side panel" });
  if (await b.count()) await b.click();
}
export async function closeSources(page) {
  const b = page.getByRole("button", { name: "Close the sources panel" });
  if (await b.count()) await b.click();
}
