// Pure geometry for Folio Capture: how to scroll the page to photograph all of it, how to cut the
// long picture into printed-paper-shaped pages, which text was actually visible, and which page
// each visible text run lands on. No DOM or browser API here, so it is tested with node.

/** US Letter, portrait: height / width. */
export const PAGE_ASPECT = 11 / 8.5;
/** Browsers limit a canvas side; stay well inside every engine's limit. */
export const MAX_CANVAS_SIDE = 16384;
/** The most screenfuls Folio will photograph for one capture. */
export const MAX_SHOTS = 60;

/**
 * Scroll positions that together cover the page, top to bottom, without gaps.
 * The last shot is clamped to the bottom, so it may overlap the one before; `cropTop` says how
 * many CSS pixels of that shot are already covered.
 * @returns {{y:number, cropTop:number}[]}
 */
export function scrollPlan(pageHeight, viewportHeight, maxShots = MAX_SHOTS) {
  if (!(pageHeight > 0) || !(viewportHeight > 0)) return [];
  const total = Math.min(pageHeight, viewportHeight * maxShots);
  const plan = [];
  for (let y = 0; y < total; y += viewportHeight) {
    const clamped = Math.min(y, Math.max(0, pageHeight - viewportHeight));
    plan.push({ y: clamped, cropTop: y - clamped });
  }
  return plan;
}

/** Total height the stitched picture covers (CSS px). */
export function coveredHeight(pageHeight, viewportHeight, maxShots = MAX_SHOTS) {
  return Math.min(pageHeight, viewportHeight * maxShots);
}

/**
 * Cut a stitched picture `width` x `height` (CSS px) into pages shaped like printed paper. A page
 * break is moved up to the nearest gap between text lines (within a quarter page) so lines are
 * not sliced through; the last page may be shorter.
 * @param {{y:number,h:number}[]} lines text boxes, to avoid cutting through
 * @returns {{top:number, height:number}[]}
 */
export function pageSlices(width, height, lines = []) {
  if (!(width > 0) || !(height > 0)) return [];
  const ideal = Math.max(1, Math.round(width * PAGE_ASPECT));
  const slices = [];
  let top = 0;
  while (top < height) {
    let end = Math.min(height, top + ideal);
    if (end < height) {
      const minEnd = top + Math.round(ideal * 0.75);
      let cut = end;
      for (let guard = 0; guard < 1000; guard++) {
        const hit = lines.find((l) => l.y < cut && l.y + l.h > cut);
        if (!hit) break;
        cut = Math.floor(hit.y);
      }
      if (cut >= minEnd) end = cut;
    }
    slices.push({ top, height: end - top });
    top = end;
  }
  return slices;
}

/**
 * Whether text was visible to the student: hidden text (display:none, visibility:hidden,
 * zero opacity, clipped to nothing, off the page, transparent, or zero-size) is never captured.
 * @param {{display?:string, visibility?:string, opacity?:string|number, color?:string,
 *          clip?:string, clipPath?:string}} style computed style (inherited values resolved)
 * @param {{x:number,y:number,w:number,h:number}} rect in page coordinates
 * @param {{width:number,height:number}} page
 */
export function isVisible(style, rect, page) {
  if (!rect || !(rect.w > 0.5) || !(rect.h > 0.5)) return false;
  if (style.display === "none" || style.visibility === "hidden" || style.visibility === "collapse") return false;
  if (Number(style.opacity ?? 1) < 0.05) return false;
  if (transparent(style.color)) return false;
  if (style.clip && /rect\(\s*0(px)?[ ,]+0(px)?[ ,]+0(px)?[ ,]+0(px)?\s*\)/.test(style.clip)) return false;
  if (style.clipPath && /inset\(\s*(50%|100%)/.test(style.clipPath)) return false;
  if (rect.x + rect.w <= 0 || rect.y + rect.h <= 0) return false;
  if (rect.x >= page.width || rect.y >= page.height) return false;
  return true;
}

function transparent(color) {
  if (!color) return false;
  if (color === "transparent") return true;
  const m = /rgba?\(([^)]+)\)/.exec(color);
  if (!m) return false;
  const parts = m[1].split(/[ ,/]+/).filter(Boolean);
  return parts.length === 4 && Number.parseFloat(parts[3]) < 0.05;
}

/**
 * Put each visible text run on the snapshot page where its middle falls, in that page's
 * coordinates. Runs below the photographed area are dropped (they were not captured).
 * @param {{t:string,x:number,y:number,w:number,h:number}[]} items page coordinates
 * @param {{top:number,height:number}[]} slices
 * @param {number} width
 */
export function assignText(items, slices, width) {
  const pages = slices.map(() => []);
  for (const it of items) {
    const mid = it.y + it.h / 2;
    const i = slices.findIndex((s) => mid >= s.top && mid < s.top + s.height);
    if (i < 0) continue;
    const s = slices[i];
    const x = Math.max(0, it.x);
    const w = Math.min(it.w, width - x);
    if (!(w > 0)) continue;
    const y = Math.max(0, it.y - s.top);
    const h = Math.min(it.h, s.height - y);
    if (!(h > 0)) continue;
    pages[i].push({ t: it.t, x, y, w, h });
  }
  return pages;
}

/** Scale a slice so its canvas fits the browser's limits; returns the device-pixel factor. */
export function canvasScale(width, height, dpr) {
  const side = Math.max(width, height) * dpr;
  return side > MAX_CANVAS_SIDE ? (dpr * MAX_CANVAS_SIDE) / side : dpr;
}

/**
 * Which parts of which screenshots make up one page slice, in CSS pixels: for each piece, the
 * shot to draw from, the row in that shot (`srcY`), the row on the page (`destY`) and the height.
 * Each page row is taken from exactly one shot (the first that has it), so overlap never doubles.
 * @param {{top:number,height:number}} slice
 * @param {{y:number,cropTop:number}[]} plan
 * @param {number} viewport
 */
export function slicePieces(slice, plan, viewport) {
  const pieces = [];
  let row = slice.top;
  const end = slice.top + slice.height;
  for (let i = 0; i < plan.length && row < end; i++) {
    const from = plan[i].y + plan[i].cropTop;
    const to = plan[i].y + viewport;
    if (row < from || row >= to) continue;
    const h = Math.min(to, end) - row;
    pieces.push({ shot: i, srcY: row - plan[i].y, destY: row - slice.top, h });
    row += h;
  }
  return pieces;
}

/**
 * The rows of the page (CSS px, page coordinates) that shot `i` contributes to the snapshot:
 * from where the shot before it ended to the bottom of this screenful. The text and pictures
 * whose middle lies in this band are read while this shot is on screen.
 * @param {{y:number,cropTop:number}[]} plan
 * @returns {[number, number]}
 */
export function shotBand(plan, i, viewport, covered = Infinity) {
  const p = plan[i];
  if (!p) return [0, 0];
  return [p.y + p.cropTop, Math.min(p.y + viewport, covered)];
}

/** Is the middle of a box inside a band of rows? */
export function inBand(rect, band) {
  const mid = rect.y + rect.h / 2;
  return mid >= band[0] && mid < band[1];
}

/** Most pictures sent for one snapshot page (Glass Screen lists them). */
export const MAX_IMAGES_PER_PAGE = 40;

/**
 * Put each picture on the snapshot page where its middle falls, clipped to that page, in that
 * page's coordinates. Pictures too small to read (under 24 px a side once clipped) are left out.
 * @param {{x:number,y:number,w:number,h:number,alt?:string}[]} images page coordinates
 * @param {{top:number,height:number}[]} slices
 */
export function assignImages(images, slices, width) {
  const pages = slices.map(() => []);
  for (const im of images) {
    const mid = im.y + im.h / 2;
    const i = slices.findIndex((s) => mid >= s.top && mid < s.top + s.height);
    if (i < 0 || pages[i].length >= MAX_IMAGES_PER_PAGE) continue;
    const s = slices[i];
    const x = Math.max(0, im.x);
    const y = Math.max(0, im.y - s.top);
    const w = Math.min(im.x + im.w, width) - x;
    const h = Math.min(im.y + im.h - s.top, s.height) - y;
    if (!(w >= 24) || !(h >= 24)) continue;
    pages[i].push({ x, y, w, h, alt: im.alt || null });
  }
  return pages;
}
