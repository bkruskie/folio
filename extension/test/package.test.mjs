// What the extension may do and reach, read from its own files: only Folio's receiver, no remote
// code, no inline script, and the pure helpers the service worker relies on.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dataUrlBlob } from "../lib/dataurl.js";
import { shotBand, inBand, assignImages, scrollPlan } from "../lib/stitch.js";

const here = new URL("..", import.meta.url);
const manifest = JSON.parse(readFileSync(new URL("manifest.json", here), "utf8"));
const pkg = JSON.parse(readFileSync(new URL("package.json", here), "utf8"));

test("the extension reaches only Folio's receiver on this computer", () => {
  assert.deepEqual(manifest.host_permissions, ["http://127.0.0.1:47615/*"]);
  const csp = manifest.content_security_policy.extension_pages;
  assert.match(csp, /connect-src http:\/\/127\.0\.0\.1:47615;/);
  assert.match(csp, /script-src 'self';/);
  assert.doesNotMatch(csp, /unsafe|https?:\/\/(?!127\.0\.0\.1:47615)/);
  assert.ok(!manifest.permissions.includes("<all_urls>") && !manifest.permissions.includes("tabs"));
  assert.equal(manifest.version, pkg.version);
});

test("the popup has no inline script or style and every field has a label", () => {
  const html = readFileSync(new URL("popup.html", here), "utf8");
  assert.doesNotMatch(html, /<script>(?!<\/script>)|\son[a-z]+=|style=/i);
  for (const [, id] of html.matchAll(/<input[^>]*\sid="([^"]+)"/g)) assert.match(html, new RegExp(`<label for="${id}"`));
  assert.match(html, /role="status" aria-live="polite"/);
  assert.match(html, /role="alert"/);
  assert.match(html, /<html lang="en">/);
});

test("keyboard: the popup and Send page have commands", () => {
  assert.ok(manifest.commands._execute_action.suggested_key.default);
  assert.ok(manifest.commands["send-page"]);
});

test("a screenshot's data URL becomes bytes without a connection", async () => {
  const b = dataUrlBlob("data:image/png;base64,iVBORw0KGgo=");
  assert.equal(b.type, "image/png");
  assert.deepEqual([...new Uint8Array(await b.arrayBuffer())], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  assert.throws(() => dataUrlBlob("https://example.org/x.png"));
  assert.throws(() => dataUrlBlob("data:text/plain,hello"));
});

test("each screenful's text is read from the rows that screenful adds", () => {
  const plan = scrollPlan(2500, 1000);
  assert.deepEqual(plan.map((_, i) => shotBand(plan, i, 1000, 2500)), [[0, 1000], [1000, 2000], [2000, 2500]]);
  assert.ok(inBand({ y: 990, h: 30 }, [1000, 2000]), "a line whose middle is below 1000 belongs to the second");
  assert.ok(!inBand({ y: 970, h: 20 }, [1000, 2000]));
  assert.deepEqual(shotBand(plan, 9, 1000), [0, 0]);
});

test("pictures land on the page where their middle is, clipped, and tiny ones are left out", () => {
  const slices = [{ top: 0, height: 1000 }, { top: 1000, height: 800 }];
  const pages = assignImages(
    [
      { x: 10, y: 100, w: 300, h: 200, alt: "chart" },
      { x: 700, y: 950, w: 400, h: 300 }, // middle at 1100: page 2, clipped to the width
      { x: 0, y: 500, w: 20, h: 20 }, // too small
      { x: 0, y: 5000, w: 100, h: 100 }, // not photographed
    ],
    slices,
    800,
  );
  assert.deepEqual(pages[0], [{ x: 10, y: 100, w: 300, h: 200, alt: "chart" }]);
  assert.deepEqual(pages[1], [{ x: 700, y: 0, w: 100, h: 250, alt: null }]);
});
