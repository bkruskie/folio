// Folio Capture's service worker. It photographs the page the student asked for, cuts it into
// printed-paper-shaped pages, and sends it, with the visible text and the citation details the
// page declares, to the Folio app on this computer. It talks to nothing else: the only address
// it knows is Folio's local receiver, and the manifest's CSP and host permissions allow no other.

import { metadataFrom } from "./lib/metadata.js";
import { scrollPlan, coveredHeight, pageSlices, assignText, slicePieces, canvasScale } from "./lib/stitch.js";

export const FOLIO = "http://127.0.0.1:47615";
const SHOT_GAP_MS = 550; // browsers allow about two screenshots a second
const JPEG_QUALITY = 0.85;

const api = globalThis.browser ?? globalThis.chrome;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function token() {
  const { token } = await api.storage.local.get("token");
  return token || null;
}

/** Talk to Folio. Every request but pairing carries the token. */
export async function folio(path, { method = "GET", body, auth = true } = {}) {
  const headers = { "Content-Type": "application/json" };
  if (auth) {
    const t = await token();
    if (!t) throw new Error("Pair with Folio first: open Folio, turn on Folio Capture, and enter the code it shows.");
    headers.Authorization = `Bearer ${t}`;
  }
  let res;
  try {
    res = await fetch(FOLIO + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new Error("Folio is not reachable. Open Folio and turn on Folio Capture.");
  }
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Folio refused the request (${res.status}).`);
  return data;
}

export async function pair(code, label) {
  const { token } = await folio("/pair", { method: "POST", body: { code, label }, auth: false });
  await api.storage.local.set({ token });
  return true;
}

const ask = (tabId, msg) => api.tabs.sendMessage(tabId, msg);

async function toBase64(blob) {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

async function shot(windowId) {
  const url = await api.tabs.captureVisibleTab(windowId, { format: "png" });
  const blob = await (await fetch(url)).blob();
  return createImageBitmap(blob);
}

async function jpeg(canvas) {
  return toBase64(await canvas.convertToBlob({ type: "image/jpeg", quality: JPEG_QUALITY }));
}

/** Photograph the whole page and cut it into pages. */
async function capturePage(tab, info) {
  const { width, height, viewport } = info.size;
  const plan = scrollPlan(height, viewport);
  const covered = coveredHeight(height, viewport);
  const items = await ask(tab.id, { op: "text", width, height: covered });
  const shots = [];
  try {
    for (let i = 0; i < plan.length; i++) {
      await ask(tab.id, { op: "scrollTo", y: plan[i].y });
      if (i === 1) await ask(tab.id, { op: "hideFixed" });
      if (i > 0) await sleep(SHOT_GAP_MS);
      shots.push(await shot(tab.windowId));
    }
  } finally {
    await ask(tab.id, { op: "restore", x: info.scroll.x, y: info.scroll.y }).catch(() => {});
  }
  const px = shots[0].width / width; // image pixels per CSS pixel
  const slices = pageSlices(width, covered, items);
  const texts = assignText(items, slices, width);
  const pages = [];
  for (let s = 0; s < slices.length; s++) {
    const k = canvasScale(width, slices[s].height, px);
    const canvas = new OffscreenCanvas(Math.round(width * k), Math.round(slices[s].height * k));
    const g = canvas.getContext("2d");
    g.fillStyle = "#ffffff";
    g.fillRect(0, 0, canvas.width, canvas.height);
    for (const p of slicePieces(slices[s], plan, viewport)) {
      const img = shots[p.shot];
      g.drawImage(img, 0, p.srcY * px, width * px, p.h * px, 0, p.destY * k, width * k, p.h * k);
    }
    pages.push({ width, height: slices[s].height, jpeg_base64: await jpeg(canvas), text: texts[s] });
  }
  return pages;
}

/** Photograph the region the student drew. */
async function captureSnip(tab, info) {
  const r = await ask(tab.id, { op: "snip" });
  if (!r) return null;
  const img = await shot(tab.windowId);
  const px = img.width / info.size.width;
  const canvas = new OffscreenCanvas(Math.round(r.w * px), Math.round(r.h * px));
  canvas.getContext("2d").drawImage(img, r.x * px, r.y * px, r.w * px, r.h * px, 0, 0, canvas.width, canvas.height);
  const all = await ask(tab.id, { op: "text", width: info.size.width, height: info.size.height });
  const text = all
    .map((t) => ({ ...t, x: t.x - r.scrollX - r.x, y: t.y - r.scrollY - r.y }))
    .filter((t) => t.x + t.w / 2 >= 0 && t.x + t.w / 2 <= r.w && t.y + t.h / 2 >= 0 && t.y + t.h / 2 <= r.h);
  return [{ width: r.w, height: r.h, jpeg_base64: await jpeg(canvas), text }];
}

/** "page", "selection" or "snip". Returns what Folio made. */
export async function capture(mode, tab) {
  if (!tab || !/^https?:/.test(tab.url || "")) throw new Error("Folio Capture works on web pages (http or https).");
  await api.scripting.executeScript({ target: { tabId: tab.id }, files: ["content.js"] });
  const info = await ask(tab.id, { op: "describe" });
  const capturedAt = Date.now();
  if (mode === "selection" && !info.selection) throw new Error("Select some text on the page first.");
  const pages = mode === "snip" ? await captureSnip(tab, info) : await capturePage(tab, info);
  if (!pages) return null;
  const metadata = metadataFrom({ metas: info.metas, jsonld: info.jsonld, title: info.title, url: info.url });
  return folio("/capture", {
    method: "POST",
    body: {
      mode,
      url: info.url,
      title: info.title || null,
      captured_at: capturedAt,
      pages,
      selection: mode === "selection" ? info.selection : null,
      metadata,
    },
  });
}

async function notify(tab, text) {
  await api.action.setBadgeText({ tabId: tab.id, text });
  setTimeout(() => api.action.setBadgeText({ tabId: tab.id, text: "" }).catch(() => {}), 4000);
}

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({ id: "page", title: "Send page to Folio", contexts: ["page"] });
  api.contextMenus.create({ id: "selection", title: "Send selection to Folio", contexts: ["selection"] });
  api.contextMenus.create({ id: "snip", title: "Snip a region for Folio", contexts: ["page", "image"] });
});

api.contextMenus.onClicked.addListener(async (info, tab) => {
  try {
    const r = await capture(String(info.menuItemId), tab);
    if (r) await notify(tab, "✓");
  } catch (e) {
    console.warn("Folio Capture:", e.message);
    await notify(tab, "!");
  }
});

// The popup asks for captures and pairing here, so they outlive the popup closing.
api.runtime.onMessage.addListener((msg, _sender, reply) => {
  (async () => {
    if (msg.op === "pair") return pair(msg.code, msg.label);
    if (msg.op === "unpair") return api.storage.local.remove("token");
    if (msg.op === "status") return { paired: !!(await token()), folio: await folio("/status").catch((e) => ({ error: e.message })) };
    if (msg.op === "capture") {
      const [tab] = await api.tabs.query({ active: true, currentWindow: true });
      return capture(msg.mode, tab);
    }
    return null;
  })().then(
    (v) => reply({ ok: true, value: v }),
    (e) => reply({ ok: false, error: e.message }),
  );
  return true;
});
