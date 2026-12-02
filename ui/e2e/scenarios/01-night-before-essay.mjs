// Maya, first year, writes a 5-page APA argumentative essay the night before it is due. She has
// one PDF, little patience, and will try the obvious thing first: make a project, drop the PDF,
// start typing, cite the article "somewhere on page 2", and export to Word.
// Unhappy paths: a paragraph deleted by mistake (undo), text pasted from a web page, closing
// the window straight after typing, and an assignment that asked for MLA, not APA.
export const persona = "First-year student, 5-page APA argumentative essay, the night before it is due";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "okonkwo-2023-sleep.pdf");
  const page = await s.page(b);

  // What she tries first: a project, named after the essay.
  await page.getByLabel("New project").fill("ENG 101 essay: all-nighters");
  await page.getByRole("button", { name: "Create" }).click();
  await page.getByText("No files yet").first().waitFor();
  s.step("created a project from the start screen");

  await page.invoke("journey_import", { names: ["okonkwo-2023-sleep.pdf"] });
  await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 1 && !document.body.innerText.includes("Reading…"), null, { timeout: 60000 });
  s.step("imported the PDF");

  // Straight to writing.
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
  await page.getByRole("button", { name: "Start a paper" }).click();
  const prose = page.locator(".fo-prose");
  await prose.waitFor();
  await prose.click();
  await page.keyboard.type("All-nighters do not work. Students who skip sleep remember less of what they studied.");
  await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
  s.step("typed the opening and autosave said Saved");

  // Cite the article: no evidence saved, so what does the Cite dialog offer?
  await page.getByRole("button", { name: "Cite a claim or evidence" }).click();
  const cite = page.getByRole("dialog", { name: "Cite" });
  await cite.waitFor();
  // R2: a file with no source details yet is citable from what Folio found in it, unverified.
  const offersFile = await cite.getByText("Files without source details").waitFor({ timeout: 8000 }).then(() => true, () => false);
  s.expect(offersFile, "the Cite dialog offers the PDF itself, from the details found in it");
  if (offersFile) {
    await cite.getByLabel("Page for the file citation").fill("2");
    await cite.getByRole("button", { name: /^Use the details found in okonkwo-2023-sleep\.pdf/ }).click();
    await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
    const label = await page.locator(".fo-prose [data-citation], .fo-prose .fo-cite").first().innerText().catch(() => "");
    s.expect(/p\. 2/.test(label), `the file is cited at the page she gave (“${label}”)`);
    const made = (await b.query("sources.list"))[0];
    s.expect(made && made.field_states.length > 0 && made.field_states.every((f) => f.origin === "file" && !f.verified), "the source was made from the file's details, all unverified");
    // Autosave saves the citation after a pause.
    let check = await b.query("citations.check", { style: "apa7" });
    for (let i = 0; i < 40 && !check.units.length; i++) { await new Promise((r) => setTimeout(r, 250)); check = await b.query("citations.check", { style: "apa7" }); }
    const step2 = check.units.find((u) => u.source_id === made?.id)?.steps.find((x) => x.step === 2);
    s.expect(step2 && /Not checked|Missing/.test(step2.detail), `the citation check says the details are not verified yet (“${step2?.detail}”)`);
  }
  const offersWork = offersFile || await cite.getByText("Sources (the whole work)").isVisible().catch(() => false);
  if (!offersWork) {
    const text = await cite.innerText();
    s.expect(/Source details/.test(text), "with no evidence and no source details, the Cite dialog says what to do next");
    await cite.getByRole("button", { name: "Close" }).click();
    // She opens Source details, uses the title and author found in the PDF, adds the year.
    await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click().catch(() => {});
    await page.getByRole("button", { name: "Source details", description: "okonkwo-2023-sleep.pdf" }).click();
    const details = page.getByRole("region", { name: "Source details" });
    const found = details.getByRole("group", { name: "Found in the file" });
    await found.getByRole("button", { name: /^Use the title found in/ }).first().click();
    await found.getByRole("button", { name: /^Use the authors found in/ }).first().click();
    await details.getByLabel("Publication date").fill("2023");
    await details.getByRole("button", { name: "Save source details" }).click();
    await details.getByText(/^Saved\./).waitFor();
    await details.getByRole("button", { name: "Close" }).click();
    s.step("gave the PDF its details (title and author from the file, year typed)");
    await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
    await prose.waitFor();
    await prose.click();
    await page.keyboard.press("End");
    await page.getByRole("button", { name: "Cite a claim or evidence" }).click();
    await cite.waitFor();
  }
  if (!offersFile && s.expect(await cite.getByText("Sources (the whole work)").isVisible().catch(() => false), "the Cite dialog offers the source as a whole work, with a page")) {
    await cite.getByLabel("Page for the source citation").fill("2");
    await cite.getByRole("button", { name: /^Cite Sleep and Memory/ }).click();
    await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
    const label = await page.locator(".fo-prose [data-citation], .fo-prose .fo-cite").first().innerText().catch(() => "");
    s.expect(/p\. 2/.test(label), `the citation reads as the page she gave (“${label}”)`);
  }

  // Undo after a mistaken delete: select all, Delete, Ctrl+Z.
  await prose.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Delete");
  await page.keyboard.press("Control+z");
  s.expect((await prose.innerText()).includes("All-nighters do not work"), "Ctrl+Z brings back a paragraph deleted by mistake");

  // Paste from a web page (HTML with styles, a link and a script-like attribute).
  await prose.click();
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.setData("text/html", '<meta charset="utf-8"><p style="font-family:Comic Sans MS;color:red">According to a <a href="https://example.org/sleep">sleep site</a>, <b>teenagers</b> need 8–10 hours.</p><img src="https://example.org/x.png" onerror="alert(1)">');
    dt.setData("text/plain", "According to a sleep site, teenagers need 8–10 hours.");
    document.querySelector(".fo-prose").dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
  const html = await prose.innerHTML();
  s.expect(html.includes("teenagers") && !/Comic Sans|color:\s*red/.test(html) && !html.includes("example.org/x.png"), "pasted web text keeps its words but not the page's fonts, colours or remote pictures");
  const docs = await b.query("documents.list");
  const hist = await b.query("document.get", { document_id: docs[0].id });
  const pasted = JSON.stringify(hist.body).includes("teenagers");
  s.expect(pasted, "the pasted words were saved");
  const view = await b.query("document.versions", { document_id: docs[0].id });
  s.step(`${view.length} versions recorded so far`);

  // Closing straight after typing (no pause for autosave).
  await prose.click();
  await page.keyboard.press("Control+End");
  await page.keyboard.type(" Last sentence typed right before closing.");
  let asked = false;
  page.once("dialog", async (d) => { asked = d.type() === "beforeunload"; await d.dismiss(); });
  await page.close({ runBeforeUnload: true });
  await new Promise((r) => setTimeout(r, 2500));
  const after = await b.query("document.get", { document_id: docs[0].id });
  const kept = JSON.stringify(after.body).includes("Last sentence typed right before closing");
  s.expect(kept, "words typed right before closing the window are saved");
  s.step(asked ? "leaving asked first while the last words were saved" : "the window closed without asking");

  // The assignment asked for MLA 9. Where does she find out the paper is in APA?
  const page2 = await s.page(b);
  await page2.getByRole("button", { name: "ENG 101 essay: all-nighters" }).first().click().catch(() => {});
  const pid = await b.query("project.current");
  const a = await b.query("assignment.get");
  await b.execute((await import("./lib.mjs")).command("assignment.set", pid, { details: { ...a.details, citation_style: "mla9" }, expected_revision: a.revision }));
  await page2.reload();
  await page2.getByRole("button", { name: "Citation check" }).click();
  const warn = page2.getByTestId("style-mismatch");
  const shown = await warn.waitFor({ timeout: 8000 }).then(() => true, () => false);
  s.expect(shown, "the citation check says the assignment asks for MLA 9 but the paper is in APA 7");
  await s.shot(page2, "citation-check-style-mismatch");

  // Exports are recorded (document.exported): Next steps ticks Export from the record.
  await b.call("export_document_dialog", { documentId: docs[0].id, format: "docx" });
  let recorded = null;
  for (let i = 0; i < 40 && !recorded; i++) {
    recorded = (await b.query("provenance.timeline", { after: 0, limit: 1000 })).entries.find((e) => e.entry.event_type === "document.exported");
    if (!recorded) await new Promise((r) => setTimeout(r, 250));
  }
  s.expect(!!recorded && recorded.entry.payload.format === "docx" && /^[0-9a-f]{64}$/.test(recorded.entry.payload.sha256) && !String(recorded.entry.payload.file_name).includes("/"),
    "the Word export is in the record with its format, version and fingerprint, and only the file's name");
  const ms = await b.query("provenance.milestones");
  s.expect(ms.some((m) => m.kind === "first_export"), "the record's first-export milestone is there");
  await page2.reload();
  const exportStep = page2.locator(".fo-next-list li", { hasText: "Export" });
  const ticked = await exportStep.getByText("Exported at least once (in the record)").waitFor({ state: "attached", timeout: 10000 }).then(() => true, () => false);
  s.expect(ticked, "Next steps ticks Export from the record");
}
