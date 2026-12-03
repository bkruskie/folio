// Folio Capture, end to end (ADR-0029): the real browser extension (extension/, unpacked) in
// headless Chromium, paired with the real core's capture receiver (the screens bridge starts the
// same `capture_server` and `CoreHost` the desktop app does), capturing local test pages.
//
// The extension is driven the way a student drives it: its toolbar button is pressed
// (`Extensions.triggerAction`, which also grants activeTab for that tab), and its popup's own
// buttons and pairing field are used. Then the project is read back through the core:
// the sealed snapshot (a paginated PDF whose fingerprint is the stored file's), visible text
// with page locators and word positions, the detected details, the quote as proposed evidence
// at its page and region, the pictures Glass Screen lists, and the record of what happened.
//
// Run: (cargo build -p folio --example screens_bridge; npm run build in ui/) then
//   node e2e/capture/extension.mjs
// Env: CHROME (a Chromium that still accepts --load-extension: Chrome for Testing or Playwright's
// Chromium; branded Google Chrome 137+ ignores it), BRIDGE, OUT, KEEP=1.
import { chromium } from "playwright";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { deflateSync } from "node:zlib";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { Bridge, command, sleep, REPO } from "../scenarios/lib.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const EXT = join(REPO, "extension");
const OUT = process.env.OUT || join(tmpdir(), "folio-capture-e2e");
const RECEIVER = "http://127.0.0.1:47615";
mkdirSync(OUT, { recursive: true });

// --- reporting ---------------------------------------------------------------------------------
const results = [];
function check(ok, text, detail) {
  results.push({ ok: !!ok, text, detail: ok ? undefined : detail });
  console.log(`  ${ok ? "ok  " : "FAIL"} ${text}${ok || detail === undefined ? "" : `\n       ${typeof detail === "string" ? detail : JSON.stringify(detail).slice(0, 600)}`}`);
  return !!ok;
}
const section = (t) => { results.push({ section: t }); console.log(`\n## ${t}`); };

// --- the test pages ----------------------------------------------------------------------------
/** A solid-colour PNG with a darker band (a stand-in chart), made here so no binary is checked in. */
function png(w, h, [r, g, b]) {
  const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (buf) => { let c = 0xffffffff; for (const x of buf) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const c = Buffer.alloc(4); c.writeUInt32BE(crc(td));
    return Buffer.concat([len, td, c]);
  };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 3 + 1)] = 0;
    for (let x = 0; x < w; x++) {
      const bar = x % 60 < 40 && y > h - ((x / 60) | 0) * 25 - 30;
      const o = y * (w * 3 + 1) + 1 + x * 3;
      raw[o] = bar ? r >> 1 : r; raw[o + 1] = bar ? g >> 1 : g; raw[o + 2] = bar ? b >> 1 : b;
    }
  }
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

function servePages() {
  const files = {
    "/chart-red.png": png(400, 240, [220, 120, 110]),
    "/chart-blue.png": png(300, 200, [110, 150, 220]),
  };
  const server = createServer((req, res) => {
    const path = new URL(req.url, "http://x").pathname;
    if (files[path]) { res.writeHead(200, { "Content-Type": "image/png" }); return res.end(files[path]); }
    const f = join(here, "pages", path.replace(/[^a-z0-9.-]/gi, ""));
    if (path.endsWith(".html") && existsSync(f)) { res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" }); return res.end(readFileSync(f)); }
    res.writeHead(404); res.end();
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok({ server, base: `http://127.0.0.1:${server.address().port}` })));
}

// --- the browser, with the extension loaded ----------------------------------------------------
async function launch(profile) {
  const exe = process.env.CHROME || chromium.executablePath();
  const proc = spawn(exe, [
    "--headless=new", "--no-sandbox", "--no-first-run", "--no-default-browser-check",
    "--remote-debugging-port=0", `--user-data-dir=${profile}`,
    "--enable-unsafe-extension-debugging",
    `--disable-extensions-except=${EXT}`, `--load-extension=${EXT}`,
    "--window-size=1280,900", "--force-device-scale-factor=1", "about:blank",
  ], { stdio: ["ignore", "ignore", "pipe"] });
  let log = "";
  proc.stderr.on("data", (d) => { log += d; });
  const portFile = join(profile, "DevToolsActivePort");
  for (let i = 0; i < 150 && !existsSync(portFile); i++) await sleep(100);
  if (!existsSync(portFile)) throw new Error(`Chromium did not start: ${log.slice(-2000)}`);
  const port = readFileSync(portFile, "utf8").split("\n")[0].trim();
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  const cdp = await browser.newBrowserCDPSession();
  let ext = null;
  for (let i = 0; i < 50 && !ext; i++) {
    const { extensions } = await cdp.send("Extensions.getExtensions");
    ext = extensions.find((e) => e.name === "Folio Capture");
    if (!ext) await sleep(100);
  }
  if (!ext) throw new Error("the extension did not load (is this a Chromium that accepts --load-extension?)");
  // The service worker's console and errors go to the log (and the report when something fails).
  const swLog = [];
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const sw = list.find((t) => t.type === "service_worker" && t.url.startsWith(`chrome-extension://${ext.id}/`));
  if (sw) {
    const ws = new WebSocket(sw.webSocketDebuggerUrl);
    await new Promise((ok) => { ws.onopen = ok; ws.onerror = ok; });
    ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      if (d.method === "Runtime.consoleAPICalled") swLog.push(`${d.params.type}: ${d.params.args.map((a) => a.value ?? a.description).join(" ")}`);
      if (d.method === "Runtime.exceptionThrown") swLog.push(`exception: ${d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text}`);
      if (process.env.DEBUG && swLog.length) console.log("  [extension]", swLog[swLog.length - 1]);
    };
    ws.send(JSON.stringify({ id: 1, method: "Runtime.enable" }));
  }
  return { proc, browser, cdp, port, ext, swLog, ctx: browser.contexts()[0] };
}

/** A raw DevTools connection to a target the Playwright context does not list (the popup). */
async function attach(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = bad; });
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
  ws.onclose = () => { for (const ok of waiting.values()) ok({ closed: true }); waiting.clear(); };
  const send = (method, params = {}, ms = 150000) => new Promise((ok) => {
    const i = ++id;
    waiting.set(i, ok);
    setTimeout(() => { if (waiting.delete(i)) ok({ timedOut: method }); }, ms);
    try { ws.send(JSON.stringify({ id: i, method, params })); } catch { waiting.delete(i); ok({ closed: true }); }
  });
  return {
    send,
    /** Evaluate `fn` (a function's source) in the page, awaiting a promise. */
    async eval(fn, ...args) {
      const r = await send("Runtime.evaluate", { expression: `(${fn})(...${JSON.stringify(args)})`, awaitPromise: true, returnByValue: true });
      if (r.timedOut || r.closed) throw new Error(r.timedOut ? "the popup did not answer" : "the popup closed");
      if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description || "evaluation failed");
      return r.result?.result?.value;
    },
    close() { ws.close(); },
  };
}

class Popup {
  constructor(env) { this.env = env; this.conn = null; }
  /** Press the toolbar button on the tab showing `page`, and wait for the popup. */
  async open(page) {
    await this.close();
    const { cdp, ext, port } = this.env;
    const url = page.url();
    const { targetInfos } = await cdp.send("Target.getTargets", { filter: [{ type: "tab" }] });
    const tab = targetInfos.find((t) => t.url === url);
    if (!tab) throw new Error(`no tab shows ${url}`);
    await page.bringToFront();
    await cdp.send("Extensions.triggerAction", { id: ext.id, targetId: tab.targetId });
    let target = null;
    for (let i = 0; i < 100 && !target; i++) {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      target = list.find((t) => t.url === `chrome-extension://${ext.id}/popup.html`);
      if (!target) await sleep(100);
    }
    if (!target) throw new Error("the popup did not open");
    this.conn = await attach(target.webSocketDebuggerUrl);
    await this.waitState((s) => s !== "checking");
    return this;
  }
  async close() {
    if (!this.conn) return;
    // The popup closes before it can answer, so this is sent without waiting for one.
    this.conn.send("Runtime.evaluate", { expression: "setTimeout(() => window.close(), 0)" }, 2000).catch(() => {});
    this.conn.close();
    this.conn = null;
    await sleep(200);
  }
  state() { return this.conn.eval(() => document.body.dataset.state); }
  async waitState(ok, timeout = 120000) {
    const t0 = Date.now();
    for (;;) {
      const s = await this.state();
      if (ok(s)) return s;
      if (Date.now() - t0 > timeout) throw new Error(`popup stuck in state ${s}`);
      await sleep(150);
    }
  }
  text(id) { return this.conn.eval((i) => { const e = document.getElementById(i); return e && !e.hidden ? e.textContent.trim() : null; }, id); }
  click(sel) { return this.conn.eval((s) => { const b = document.querySelector(s); if (!b || b.disabled || b.closest("[hidden]")) throw new Error(`cannot press ${s}`); b.click(); return true; }, sel); }
  type(id, value) {
    return this.conn.eval((i, v) => { const e = document.getElementById(i); e.focus(); e.value = v; e.dispatchEvent(new Event("input", { bubbles: true })); return true; }, id, value);
  }
  async shot(name) {
    const r = await this.conn.send("Page.captureScreenshot", { format: "png" });
    if (r.result?.data) writeFileSync(join(OUT, `capture-popup-${name}.png`), Buffer.from(r.result.data, "base64"));
  }
  /** Accessibility facts: every button has a name, every field a label, the status is live. */
  audit() {
    return this.conn.eval(() => {
      const visible = (e) => !e.closest("[hidden]");
      const unnamed = [...document.querySelectorAll("button")].filter(visible).filter((b) => !b.textContent.trim() && !b.getAttribute("aria-label")).length;
      const unlabelled = [...document.querySelectorAll("input")].filter(visible).filter((i) => !document.querySelector(`label[for="${i.id}"]`)).length;
      return {
        unnamed, unlabelled,
        live: document.getElementById("progress").getAttribute("aria-live") === "polite",
        alertRole: document.getElementById("alert").getAttribute("role") === "alert",
        lang: document.documentElement.lang,
      };
    });
  }
}

// --- reading the project back ------------------------------------------------------------------
async function waitFor(f, what, timeout = 60000) {
  const t0 = Date.now();
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() - t0 > timeout) throw new Error(`timed out waiting for ${what}`);
    await sleep(250);
  }
}

/** The stored original with this SHA-256, found in the data folder (content-addressed). */
function storedFile(root, sha) {
  const walk = (d) => {
    for (const n of readdirSync(d)) {
      const p = join(d, n);
      const st = statSync(p);
      if (st.isDirectory()) { const r = walk(p); if (r) return r; }
      else if (st.size > 200 && createHash("sha256").update(readFileSync(p)).digest("hex") === sha) return p;
    }
    return null;
  };
  return walk(root);
}

const pdfPages = (bytes) => (bytes.toString("latin1").match(/\/Type \/Page\b(?!s)/g) || []).length;

// --- the run -------------------------------------------------------------------------------
async function main() {
  const root = mkdtempSync(join(tmpdir(), "folio-capture-"));
  const bridge = await new Bridge(join(root, "computer")).start();
  const { server, base } = await servePages();
  const env = await launch(join(root, "chromium"));
  const popup = new Popup(env);
  const newTab = async (path) => {
    const page = await env.ctx.newPage();
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto(base + path);
    return page;
  };
  try {
    section("Not connected, then pairing");
    const article = await newTab("/article.html");
    await popup.open(article);
    check(await popup.state() === "off", "with Folio Capture off, the popup says Folio is not listening", await popup.state());
    await popup.shot("off");

    const pid = (await bridge.execute(command("project.create", null, { name: "Responsibility essay" }))).id;
    await bridge.execute(command("project.open", null, {}, { record_id: pid, expected_revision: null }));
    await bridge.call("capture_set_enabled", { enabled: true });
    await popup.click("#retry");
    check(await popup.waitState((s) => s !== "checking") === "unpaired", "once Capture is on, the popup asks for the pairing code");
    const a11y = await popup.audit();
    check(a11y.unnamed === 0 && a11y.unlabelled === 0 && a11y.live && a11y.alertRole && a11y.lang === "en",
      "the popup's buttons are named, its field labelled, its status announced", a11y);
    await popup.shot("unpaired");

    await popup.type("code", "12345");
    await popup.click("#pair-btn");
    check(/six digits/i.test(await popup.text("alert") ?? ""), "a short code is refused in the popup with the reason", await popup.text("alert"));
    const { code } = await bridge.call("capture_pairing_code");
    const wrong = code === "000000" ? "111111" : "000000";
    await popup.type("code", wrong);
    await popup.click("#pair-btn");
    await waitFor(async () => (await popup.text("alert")) || null, "the refusal");
    check(/not the one Folio is showing/i.test(await popup.text("alert")), "a wrong code is refused by Folio, with the reason", await popup.text("alert"));
    await popup.type("code", code);
    await popup.click("#pair-btn");
    check(await popup.waitState((s) => !["unpaired", "checking"].includes(s)) === "ready", "the right code pairs the browser");
    check(await popup.text("project-name") === "Responsibility essay", "the popup names the project captures go to", await popup.text("project-name"));
    await popup.shot("ready");
    const st = await bridge.query("capture.status", {});
    check(st.paired === 1 && st.listening === true, "Folio counts one paired browser and is listening", st);

    section("A selected quote on an article with citation tags");
    await popup.close();
    const quote = "The engineer who sets the threshold has made the decision, even when the machine announces it.";
    await article.evaluate(() => {
      const p = document.getElementById("quote");
      const r = document.createRange();
      r.selectNodeContents(p);
      getSelection().removeAllRanges();
      getSelection().addRange(r);
    });
    await popup.open(article);
    await popup.click('button[data-mode="selection"]');
    check(await popup.waitState((s) => s !== "capturing") === "captured", "Send selection finishes", await popup.text("alert"));
    const said = await popup.text("result-text");
    check(/Responsibility essay/.test(said ?? "") && /proposed as a quote on page 1/.test(said ?? ""), "the popup says where it went and that the quote waits on page 1", said);
    check(await popup.text("show") === "Show in Folio", "the popup offers a way back to Folio");
    await popup.shot("captured");
    await popup.click("#show");
    const shown = await waitFor(async () => (await popup.text("progress")) || (await popup.text("alert")), "Show in Folio");
    check(/Shown in Folio/.test(shown), "Show in Folio reaches Folio", shown);

    const caps = await bridge.query("captures.list", {});
    const cap = caps[0];
    check(caps.length === 1 && cap.url === base + "/article.html" && cap.mode === "selection", "one sealed capture record with the page's address", caps);
    const assets = await bridge.query("assets.list", {});
    const snap = assets.find((a) => a.id === cap.asset_id);
    check(snap && snap.media_type === "application/pdf" && snap.extraction === "extracted", "the snapshot is a PDF, stored and read", snap);
    check(snap && snap.sha256 === cap.fingerprint, "the capture's fingerprint is the stored snapshot's SHA-256");
    const file = storedFile(bridge.data, cap.fingerprint);
    check(file && pdfPages(readFileSync(file)) === cap.pages, `the stored original is the sealed PDF (${cap.pages} page)`, file);
    const text = await bridge.query("asset.text", { asset_id: cap.asset_id });
    check(text.text.includes("Designing responsibility in automated decisions") && text.text.includes("every threshold"), "the visible text is the snapshot's text", text.text.slice(0, 300));
    check(text.segments.length > 0 && text.segments.every((s) => s.locator.page === 1), "every line of text carries its page", text.segments.slice(0, 3));

    const sources = await bridge.query("sources.list", {});
    const src = sources.find((s) => s.id === cap.source_id);
    const f = src?.fields ?? {};
    check(src?.kind === "web_page", "a web page source was made for the student", src?.kind);
    check(f.title === "Designing responsibility in automated decisions", "title detected from citation_title", f.title);
    check(JSON.stringify(f.authors ?? []).includes("Rivera") && JSON.stringify(f.authors ?? []).includes("Okafor"), "authors detected", f.authors);
    check(f.issued === "2024-03-05", "date detected", f.issued);
    check(f.container_title === "Journal of Applied Ethics" && f.volume === "12" && f.issue === "3" && f.pages === "201-219", "journal, volume, issue and pages detected", f);
    check(f.doi === "10.5555/jae.2024.0312", "DOI detected and cleaned", f.doi);
    check(f.url === base + "/article.html" && /^\d{4}-\d{2}-\d{2}$/.test(f.retrieved ?? ""), "the citation keeps the URL and the retrieval date", { url: f.url, retrieved: f.retrieved });
    const states = src?.field_states ?? [];
    check(states.some((x) => x.field === "doi" && x.origin === "fetched") && states.every((x) => !x.verified), "the details are marked detected (fetched) and unverified, so the student can edit them", states);
    const edited = await bridge.execute(command("source.update", pid, { kind: "web_page", fields: { ...f, title: "Designing responsibility" } }, { record_id: src.id, expected_revision: src.revision })).catch((e) => e);
    check(!(edited instanceof Error), "the student can correct a detected detail", edited instanceof Error ? edited.message : undefined);

    const ev = await bridge.query("evidence.list", { state: "proposed" });
    const q = ev.find((e) => e.asset_id === cap.asset_id);
    check(q && q.author?.type === "capture" && q.kind === "quote" && q.state === "proposed", "the selection is a proposed quote from Folio Capture, waiting for the student", q);
    check(q && q.quote_check === "found" && q.locator?.page === 1, "the quote was found in the snapshot, on page 1", q?.locator);
    if (q) {
      const crop = await bridge.query("evidence.ocr_crop", { evidence_id: q.id });
      check(crop.data_url && crop.page === 1 && Array.isArray(crop.region) && crop.region[2] > 0.3, "the quote points to its page and region (the lines it sits on, cut from the snapshot)", crop.reason ?? crop.region);
    }

    section("Provenance");
    const timeline = await bridge.query("provenance.timeline", {});
    const entries = timeline.entries.map((e) => e.entry);
    const types = [...new Set(entries.map((e) => e.event_type))];
    const by = (t) => entries.find((e) => e.event_type === t);
    for (const [t, actor] of [["asset.imported", null], ["source.created", "user"], ["source.detected", "system"], ["capture.recorded", "system"], ["evidence.proposed", "system"]]) {
      const e = by(t);
      check(e && (!actor || e.actor?.type === actor), `the record holds ${t}${actor ? ` (by ${actor === "user" ? "the student" : "Folio"})` : ""}`, e ?? types);
    }
    const rec = by("capture.recorded");
    check(rec && rec.payload?.url === base + "/article.html" && rec.payload?.fingerprint === cap.fingerprint, "the capture's record names the page and the snapshot's fingerprint", rec?.payload);
    const verify = await bridge.query("record.verify", {});
    check(verify.ok !== false && !verify.broken, "the project's hash chain verifies", verify);

    section("A long page, paginated like a printed copy");
    await popup.close();
    const long = await newTab("/long.html");
    await popup.open(long);
    await popup.click('button[data-mode="page"]');
    check(await popup.waitState((s) => s !== "capturing") === "captured", "Send page finishes", await popup.text("alert"));
    const lcap = (await bridge.query("captures.list", {})).find((c) => c.url.endsWith("/long.html"));
    check(lcap && lcap.pages >= 3, `the long page became ${lcap?.pages} pages`, lcap);
    const ltext = await bridge.query("asset.text", { asset_id: lcap.asset_id });
    const lastSeg = ltext.segments.find((s) => s.text.includes("ledger was closed in December"));
    check(lastSeg && lastSeg.locator.page === lcap.pages, "the last paragraph is on the last page", lastSeg?.locator);
    for (let i = 1; i <= 60; i++) if (!ltext.text.includes(`Paragraph ${i}.`)) { check(false, `paragraph ${i} is in the text`); break; }
    check((ltext.text.match(/Sticky site header/g) || []).length === 1, "a sticky header is captured once, not on every screenful", (ltext.text.match(/Sticky site header/g) || []).length);
    const lsrc = (await bridge.query("sources.list", {})).find((s) => s.id === lcap.source_id);
    check(lsrc.fields.title === "The town ledger, 1901-1960" && JSON.stringify(lsrc.fields.authors).includes("Lindqvist") && lsrc.fields.issued === "2023-11-20", "Dublin Core details detected", lsrc.fields);

    section("Pictures go to Glass Screen");
    await popup.close();
    const pics = await newTab("/images.html");
    await pics.waitForFunction(() => [...document.images].every((i) => i.complete));
    await popup.open(pics);
    await popup.click('button[data-mode="page"]');
    check(await popup.waitState((s) => s !== "capturing") === "captured", "the page with pictures is captured", await popup.text("alert"));
    const pcap = (await bridge.query("captures.list", {})).find((c) => c.url.endsWith("/images.html"));
    const visual = await bridge.query("asset.visual", { asset_id: pcap.asset_id });
    const found = (visual.figures ?? []).filter((r) => r.w < 0.9 || r.h < 0.9);
    check(found.length >= 2, `Glass Screen lists the page's pictures (${found.length} found)`, visual);
    const chart1 = await pics.evaluate(() => { const r = document.getElementById("chart1").getBoundingClientRect(); return { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height, W: document.documentElement.clientWidth }; });
    const near = found.find((r) => Math.abs(r.x - chart1.x / chart1.W) < 0.02 && Math.abs(r.w - chart1.w / chart1.W) < 0.02);
    check(near, "the first chart is listed at its place on the page", { chart1, found });
    if (near) {
      const fig = await bridge.execute(command("figure.capture", pid, { asset_id: pcap.asset_id, area: { page: near.page, x: near.x, y: near.y, w: near.w, h: near.h }, description: null })).catch((e) => e);
      check(!(fig instanceof Error), "the student can save that chart as figure evidence", fig instanceof Error ? fig.message : undefined);
    }

    section("A hostile page");
    await popup.close();
    const hostile = await newTab("/hostile.html");
    await sleep(500);
    const answers = await hostile.evaluate(() => window.receiverAnswers);
    check(answers.length === 3 && answers.every((a) => / (403|blocked)$/.test(a)), "the page's own requests to Folio's receiver are refused", answers);
    await popup.open(hostile);
    await popup.click('button[data-mode="page"]');
    check(await popup.waitState((s) => s !== "capturing") === "captured", "the hostile page is captured all the same", await popup.text("alert"));
    const hcap = (await bridge.query("captures.list", {})).find((c) => c.url.endsWith("/hostile.html"));
    const htext = (await bridge.query("asset.text", { asset_id: hcap.asset_id })).text;
    check(htext.includes("Visible sentence one") && htext.includes("Visible sentence three at the bottom"), "the visible text is captured in spite of the page's overrides", htext.slice(0, 200));
    const leaked = ["HIDDEN-DISPLAY", "HIDDEN-OPACITY", "HIDDEN-TRANSPARENT", "HIDDEN-OFFSCREEN", "HIDDEN-CLIPPED", "HIDDEN-ZEROSIZE", "GENERATED BY CSS"].filter((h) => htext.includes(h));
    check(leaked.length === 0, "hidden text and CSS-generated text are not in the text layer", leaked);
    check(htext.includes("Bottom text the student saw.") && !htext.includes("never on screen"), "text that changed as the page scrolled is what the picture shows", htext.match(/Bottom text.*/)?.[0]);
    check(htext.includes("(evil) Tj ET /OpenAction << /S /JavaScript >> endstream endobj"), "PDF syntax in the page stays text", htext.match(/PDF syntax.*/)?.[0]);
    const hfile = readFileSync(storedFile(bridge.data, hcap.fingerprint)).toString("latin1");
    check(!/\/(JavaScript|JS|OpenAction|AA|Launch|URI)\b/.test(hfile.replace(/<[0-9A-F\s]*>/g, "")), "the snapshot PDF holds no actions or scripts, whatever the page's title and text say");
    const hsrc = (await bridge.query("sources.list", {})).find((s) => s.id === hcap.source_id);
    check(!hsrc.fields.doi && !hsrc.fields.issued, "a malformed DOI and date are left out, not repaired", hsrc.fields);

    section("Refusals");
    await popup.close();
    await bridge.execute(command("session.close_project", null, {}));
    await popup.open(article);
    const ns = await popup.state();
    check(ns === "noproject", "with no project open the popup says so before anything is captured", ns);
    check(/Open a project in Folio first/.test(await popup.text("alert") ?? ""), "and why", await popup.text("alert"));
    await popup.shot("noproject");
    const direct = await fetch(`${RECEIVER}/capture`, { method: "POST", headers: { Origin: base, "Content-Type": "application/json" }, body: "{}" });
    check(direct.status === 403, "a web origin is refused by the receiver", direct.status);
    await popup.close();
    await bridge.execute(command("capture.revoke_all", null, {}));
    await popup.open(article);
    check(await popup.state() === "unpaired", "after Revoke all in Folio the popup asks to pair again", await popup.state());
    await bridge.call("capture_set_enabled", { enabled: false });
    await popup.close();
    await popup.open(article);
    check(await popup.state() === "off", "with Capture turned off the receiver is closed", await popup.state());
  } finally {
    await popup.close().catch(() => {});
    await env.browser.close().catch(() => {});
    env.proc.kill("SIGKILL");
    server.close();
    await bridge.stop();
    // Chromium's helpers can still be writing the profile for a moment after the kill;
    // cleaning up the temporary folder must not fail a run whose checks all passed.
    if (!process.env.KEEP) {
      try {
        rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      } catch (e) {
        console.log(`could not remove ${root}: ${e.code ?? e}`);
      }
    } else console.log(`kept ${root}`);
  }
}

let crashed = null;
try { await main(); } catch (e) { crashed = e; console.error(e); }
const failed = results.filter((r) => r.ok === false);
const lines = ["# Folio Capture, end to end", "", `${results.filter((r) => r.ok).length} passed, ${failed.length} failed${crashed ? ", stopped early: " + crashed.message : ""}.`, ""];
for (const r of results) lines.push(r.section ? `\n## ${r.section}\n` : `- ${r.ok ? "✓" : "✗"} ${r.text}${r.ok ? "" : ` — ${JSON.stringify(r.detail ?? "").slice(0, 400)}`}`);
writeFileSync(join(OUT, "capture-e2e.md"), lines.join("\n") + "\n");
writeFileSync(join(OUT, "capture-e2e.json"), JSON.stringify({ results, crashed: crashed?.message ?? null }, null, 2));
console.log(`\n${lines[2]}`);
process.exit(failed.length || crashed ? 1 : 0);
