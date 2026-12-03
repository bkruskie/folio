// Folio Capture's service worker. It photographs the page the student asked for, cuts it into
// printed-paper-shaped pages, and sends it, with the visible text and the citation details the
// page declares, to the Folio app on this computer. It talks to nothing else: the only address
// it knows is Folio's local receiver, and the manifest's CSP and host permissions allow no other.

import { metadataFrom } from "./lib/metadata.js";
import { dataUrlBlob } from "./lib/dataurl.js";
import { expectedProof, newNonce, sameProof } from "./lib/proof.js";
import { scrollPlan, coveredHeight, pageSlices, assignText, assignImages, slicePieces, canvasScale, shotBand } from "./lib/stitch.js";

export const FOLIO = "http://127.0.0.1:47615";
const SHOT_GAP_MS = 550; // browsers allow about two screenshots a second
const JPEG_QUALITY = 0.85;

const api = globalThis.browser ?? globalThis.chrome;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function token() {
  const { token } = await api.storage.local.get("token");
  return token || null;
}

/** A refusal or failure, with the HTTP status when Folio answered (0: Folio not reachable). */
class FolioError extends Error {
  constructor(message, status) {
    super(message);
    this.status = status;
  }
}

/** Status for "something other than Folio answered": nothing was sent to it. */
export const IMPOSTOR = 421;

/**
 * Ask whoever answers on Folio's port to prove it is the Folio this browser paired with. Only
 * then does the token (or a capture) go out; another program on the port cannot answer.
 */
async function verifyFolio(t) {
  const nonce = newNonce();
  const { tokenId, proof } = await expectedProof(t, nonce);
  let res;
  try {
    res = await fetch(FOLIO + "/hello", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token_id: tokenId, nonce }),
    });
  } catch {
    throw new FolioError("Folio is not reachable. Open Folio and turn on Folio Capture.", 0);
  }
  const data = await res.json().catch(() => ({}));
  if (res.status === 401) throw new FolioError(data.error || "Pair this extension with Folio first.", 401);
  if (!res.ok) throw new FolioError(data.error || `Folio refused the request (${res.status}).`, res.status);
  if (!sameProof(data.proof, proof)) {
    throw new FolioError(
      "Something other than Folio answered on Folio Capture's port, so nothing was sent. Close other programs, restart Folio and try again.",
      IMPOSTOR,
    );
  }
}

/** Talk to Folio. Every request but pairing carries the token, sent only after Folio proved itself. */
export async function folio(path, { method = "GET", body, auth = true } = {}) {
  const headers = { "Content-Type": "application/json" };
  if (auth) {
    const t = await token();
    if (!t) throw new FolioError("Pair with Folio first: open Folio, turn on Folio Capture, and enter the code it shows.", 401);
    await verifyFolio(t);
    headers.Authorization = `Bearer ${t}`;
  }
  let res;
  try {
    res = await fetch(FOLIO + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new FolioError("Folio is not reachable. Open Folio and turn on Folio Capture.", 0);
  }
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new FolioError(data.error || `Folio refused the request (${res.status}).`, res.status);
  return data;
}

export async function pair(code, label) {
  const { token } = await folio("/pair", { method: "POST", body: { code, label }, auth: false });
  await api.storage.local.set({ token });
  return true;
}

/** Where the popup stands: is Folio listening, is this browser paired, which project is open. */
export async function status() {
  if (!(await token())) {
    // Unpaired: Folio answers 401 if it is listening at all.
    try {
      await folio("/status", { auth: false });
      return { reachable: true, paired: false };
    } catch (e) {
      return { reachable: e.status !== 0, paired: false };
    }
  }
  try {
    return { reachable: true, paired: true, folio: await folio("/status") };
  } catch (e) {
    if (e.status === 401) {
      // Revoked in Folio: forget the token so the student can pair again.
      await api.storage.local.remove("token");
      return { reachable: true, paired: false };
    }
    return { reachable: e.status !== 0, paired: true, folio: { error: e.message } };
  }
}

const ask = async (tabId, msg) => {
  const r = await api.tabs.sendMessage(tabId, msg);
  if (r && typeof r === "object" && !Array.isArray(r) && r.error) throw new Error(r.error);
  return r;
};

/** Tell the popup how far along the capture is (ignored when it is closed). */
function progress(text) {
  console.debug("Folio Capture:", text);
  Promise.resolve(api.runtime.sendMessage({ op: "progress", text })).catch(() => {});
}

async function toBase64(blob) {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

async function shot(windowId) {
  const url = await api.tabs.captureVisibleTab(windowId, { format: "png" });
  return createImageBitmap(dataUrlBlob(url));
}

async function jpeg(canvas) {
  return toBase64(await canvas.convertToBlob({ type: "image/jpeg", quality: JPEG_QUALITY }));
}

/** The pictures on a page, cut from the page's own canvas (identical pixels), for Glass Screen. */
async function cropImages(canvas, k, images) {
  const out = [];
  for (const im of images) {
    const [w, h] = [Math.round(im.w * k), Math.round(im.h * k)];
    if (w < 8 || h < 8) continue;
    const c = new OffscreenCanvas(w, h);
    c.getContext("2d").drawImage(canvas, Math.round(im.x * k), Math.round(im.y * k), w, h, 0, 0, w, h);
    out.push({ x: im.x, y: im.y, w: im.w, h: im.h, alt: im.alt || null, jpeg_base64: await jpeg(c) });
  }
  return out;
}

/**
 * Photograph the whole page and cut it into pages. The text and pictures of each screenful are
 * read right after that screenful is photographed, so the text layer holds what the picture
 * shows, even on pages that change as they are scrolled.
 */
async function capturePage(tab, info) {
  const { width, height, viewport } = info.size;
  const plan = scrollPlan(height, viewport);
  const covered = coveredHeight(height, viewport);
  const shots = [];
  const items = [];
  const images = [];
  try {
    for (let i = 0; i < plan.length; i++) {
      progress(`Photographing screen ${i + 1} of ${plan.length}…`);
      await ask(tab.id, { op: "scrollTo", y: plan[i].y });
      if (i === 1) await ask(tab.id, { op: "hideFixed" });
      if (i > 0) await sleep(SHOT_GAP_MS);
      shots.push(await shot(tab.windowId));
      const band = shotBand(plan, i, viewport, covered);
      const seen = await ask(tab.id, { op: "visible", width, height: covered, band });
      items.push(...seen.text);
      images.push(...seen.images);
    }
  } finally {
    await ask(tab.id, { op: "restore", x: info.scroll.x, y: info.scroll.y }).catch(() => {});
  }
  progress("Cutting the snapshot into pages…");
  const px = shots[0].width / width; // image pixels per CSS pixel
  const slices = pageSlices(width, covered, items);
  const texts = assignText(items, slices, width);
  const pics = assignImages(images, slices, width);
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
    pages.push({
      width,
      height: slices[s].height,
      jpeg_base64: await jpeg(canvas),
      text: texts[s],
      images: await cropImages(canvas, k, pics[s]),
    });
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
  const band = [r.scrollY + r.y, r.scrollY + r.y + r.h];
  const seen = await ask(tab.id, { op: "visible", width: info.size.width, height: info.size.height, band });
  const inside = (t) => t.x + t.w / 2 >= 0 && t.x + t.w / 2 <= r.w && t.y + t.h / 2 >= 0 && t.y + t.h / 2 <= r.h;
  const text = seen.text.map((t) => ({ ...t, x: t.x - r.scrollX - r.x, y: t.y - r.scrollY - r.y })).filter(inside);
  return [{ width: r.w, height: r.h, jpeg_base64: await jpeg(canvas), text, images: [] }];
}

/** "page", "selection" or "snip". Returns what Folio made. */
export async function capture(mode, tab) {
  if (!tab || !/^https?:/.test(tab.url || "")) throw new Error("Folio Capture works on web pages (http or https).");
  await api.scripting.executeScript({ target: { tabId: tab.id }, files: ["content.js"] });
  const info = await ask(tab.id, { op: "describe" });
  const capturedAt = Date.now();
  if (mode === "selection" && !info.selection) throw new Error("Select some text on the page first, then choose Send selection.");
  const pages = mode === "snip" ? await captureSnip(tab, info) : await capturePage(tab, info);
  if (!pages) return null;
  const metadata = metadataFrom({ metas: info.metas, jsonld: info.jsonld, title: info.title, url: info.url });
  progress("Sending to Folio…");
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
  api.contextMenus.create({ id: "selection", title: "Send selection to Folio as a quote", contexts: ["selection"] });
  api.contextMenus.create({ id: "snip", title: "Snip a region for Folio", contexts: ["page", "image"] });
});

async function captureFromShortcut(mode, tab) {
  try {
    const r = await capture(mode, tab);
    if (r) await notify(tab, "✓");
  } catch (e) {
    console.warn("Folio Capture:", e.message);
    await notify(tab, "!");
  }
}

api.contextMenus.onClicked.addListener((info, tab) => captureFromShortcut(String(info.menuItemId), tab));
api.commands?.onCommand.addListener(async (command, tab) => {
  if (command !== "send-page") return;
  tab ??= (await api.tabs.query({ active: true, currentWindow: true }))[0];
  await captureFromShortcut("page", tab);
});

// The popup asks for captures and pairing here, so they outlive the popup closing.
api.runtime.onMessage.addListener((msg, _sender, reply) => {
  if (!msg || msg.op === "progress") return false;
  (async () => {
    if (msg.op === "pair") return pair(msg.code, msg.label);
    if (msg.op === "unpair") return api.storage.local.remove("token");
    if (msg.op === "status") return status();
    if (msg.op === "show") return folio("/show", { method: "POST", body: { source_id: String(msg.source_id || "") } });
    if (msg.op === "capture") {
      const [tab] = await api.tabs.query({ active: true, currentWindow: true });
      return capture(msg.mode, tab);
    }
    return null;
  })().then(
    (v) => reply({ ok: true, value: v ?? null }),
    (e) => reply({ ok: false, error: e.message }),
  );
  return true;
});
