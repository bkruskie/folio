// Injected on demand (only when the student asks for a capture, via activeTab) to read what the
// page shows. It reads; it never changes the page except for the temporary snip overlay and for
// hiding fixed headers while the page is photographed (both put back afterwards).
// Returns a plain object to the service worker; nothing here talks to the network.

(() => {
  const FOLIO = "__folioCapture";
  if (window[FOLIO]) return;
  window[FOLIO] = true;

  const visibleStyle = (el) => {
    // Resolve visibility up the tree: any hidden ancestor hides the text.
    let opacity = 1;
    for (let e = el; e && e.nodeType === 1; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.display === "none" || s.visibility === "hidden" || s.visibility === "collapse") {
        return { display: s.display, visibility: s.visibility };
      }
      opacity *= Number(s.opacity || 1);
      if (s.clip && /rect\(\s*0(px)?[ ,]+0(px)?[ ,]+0(px)?[ ,]+0(px)?\s*\)/.test(s.clip)) return { clip: s.clip };
      if (s.clipPath && /inset\(\s*(50%|100%)/.test(s.clipPath)) return { clipPath: s.clipPath };
    }
    const s = getComputedStyle(el);
    return { display: s.display, visibility: s.visibility, opacity, color: s.color };
  };

  /**
   * Visible text runs with their boxes in page coordinates (one per rendered line fragment),
   * keeping only runs whose middle lies in `band` (the rows the current screenshot shows).
   */
  async function visibleText(page, band) {
    // The visibility rule lives in lib/stitch.js, where it is tested.
    const { isVisible, inBand } = await import(chrome.runtime.getURL("lib/stitch.js"));
    const out = [];
    const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => {
        const p = n.parentElement;
        if (!p || !n.nodeValue || !n.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
        if (/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA|OPTION)$/.test(p.tagName)) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    const range = document.createRange();
    const sx = window.scrollX;
    const sy = window.scrollY;
    // A cheap first look: text whose element is more than a screen away from the band is skipped.
    const margin = window.innerHeight;
    for (let n = walker.nextNode(); n && out.length < 20000; n = walker.nextNode()) {
      const box = n.parentElement.getBoundingClientRect();
      if (box.bottom + sy < band[0] - margin || box.top + sy > band[1] + margin) continue;
      const style = visibleStyle(n.parentElement);
      const text = n.nodeValue;
      // Split the node into words so each rendered line gets its own box and text.
      const words = [...text.matchAll(/\S+/g)];
      let line = null;
      const keep = (l) => {
        if (l && inBand(l, band) && isVisible(style, l, page)) out.push(l);
      };
      for (const w of words) {
        range.setStart(n, w.index);
        range.setEnd(n, w.index + w[0].length);
        const rect = range.getClientRects()[0];
        if (!rect) continue;
        const r = { x: rect.left + sx, y: rect.top + sy, w: rect.width, h: rect.height };
        if (line && Math.abs(r.y - line.y) < r.h / 2 && r.x >= line.x) {
          line.t += " " + w[0];
          line.w = r.x + r.w - line.x;
          line.h = Math.max(line.h, r.h);
        } else {
          keep(line);
          line = { t: w[0], ...r };
        }
      }
      keep(line);
    }
    return out;
  }

  /** Pictures the student can see (img, svg, canvas, video), in page coordinates, in `band`. */
  async function visibleImages(page, band) {
    const { isVisible, inBand } = await import(chrome.runtime.getURL("lib/stitch.js"));
    const out = [];
    for (const el of document.querySelectorAll("img, svg, canvas, video")) {
      if (out.length >= 200) break;
      if (el.tagName.toLowerCase() === "svg" && el.parentElement && el.parentElement.closest("svg")) continue;
      const rect = el.getBoundingClientRect();
      const r = { x: rect.left + scrollX, y: rect.top + scrollY, w: rect.width, h: rect.height };
      if (r.w < 24 || r.h < 24 || !inBand(r, band)) continue;
      const { color: _ignored, ...style } = visibleStyle(el);
      if (!isVisible(style, r, page)) continue;
      const alt = (el.getAttribute("alt") || el.getAttribute("aria-label") || el.getAttribute("title") || "").trim().slice(0, 300);
      out.push({ ...r, alt });
    }
    return out;
  }

  function metas() {
    return [...document.querySelectorAll("meta[name], meta[property]")].map((m) => ({
      name: m.getAttribute("name") || m.getAttribute("property") || "",
      content: m.getAttribute("content") || "",
    }));
  }
  const jsonld = () => [...document.querySelectorAll('script[type="application/ld+json"]')].map((s) => s.textContent || "");

  function pageSize() {
    const d = document.documentElement;
    const b = document.body;
    return {
      width: Math.max(d.clientWidth, 1),
      height: Math.max(d.scrollHeight, b ? b.scrollHeight : 0, d.clientHeight),
      viewport: window.innerHeight,
      dpr: window.devicePixelRatio || 1,
    };
  }

  // Fixed and sticky elements would repeat in every screenful; hide them after the first shot.
  let hidden = [];
  function hideFixed() {
    hidden = [];
    for (const el of document.querySelectorAll("body *")) {
      const p = getComputedStyle(el).position;
      if (p === "fixed" || p === "sticky") {
        hidden.push([el, el.style.visibility]);
        el.style.visibility = "hidden";
      }
    }
  }
  function restoreFixed() {
    for (const [el, v] of hidden) el.style.visibility = v;
    hidden = [];
  }

  function snip() {
    return new Promise((resolve) => {
      const veil = document.createElement("div");
      veil.style.cssText =
        "position:fixed;inset:0;z-index:2147483647;cursor:crosshair;background:rgba(28,43,77,.18)";
      const box = document.createElement("div");
      box.style.cssText = "position:fixed;border:2px solid #1c2b4d;background:rgba(255,253,247,.15)";
      veil.appendChild(box);
      let start = null;
      const done = (r) => {
        veil.remove();
        removeEventListener("keydown", key, true);
        // Let the page repaint without the veil before it is photographed.
        requestAnimationFrame(() => requestAnimationFrame(() => resolve(r)));
      };
      const key = (e) => e.key === "Escape" && done(null);
      veil.addEventListener("mousedown", (e) => (start = { x: e.clientX, y: e.clientY }));
      veil.addEventListener("mousemove", (e) => {
        if (!start) return;
        Object.assign(box.style, {
          left: Math.min(start.x, e.clientX) + "px",
          top: Math.min(start.y, e.clientY) + "px",
          width: Math.abs(e.clientX - start.x) + "px",
          height: Math.abs(e.clientY - start.y) + "px",
        });
      });
      veil.addEventListener("mouseup", (e) => {
        const r = {
          x: Math.min(start.x, e.clientX),
          y: Math.min(start.y, e.clientY),
          w: Math.abs(e.clientX - start.x),
          h: Math.abs(e.clientY - start.y),
        };
        done(r.w > 4 && r.h > 4 ? { ...r, scrollX: scrollX, scrollY: scrollY } : null);
      });
      addEventListener("keydown", key, true);
      document.documentElement.appendChild(veil);
    });
  }

  chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
    (async () => {
      switch (msg.op) {
        case "describe": {
          const size = pageSize();
          return {
            url: location.href,
            title: document.title,
            selection: String(getSelection() || "").trim().slice(0, 20000),
            metas: metas(),
            jsonld: jsonld(),
            size,
            scroll: { x: scrollX, y: scrollY },
          };
        }
        case "visible": {
          const page = { width: msg.width, height: msg.height };
          return { text: await visibleText(page, msg.band), images: await visibleImages(page, msg.band) };
        }
        case "scrollTo":
          window.scrollTo(0, msg.y);
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          return { y: scrollY };
        case "hideFixed":
          hideFixed();
          return true;
        case "restore":
          restoreFixed();
          window.scrollTo(msg.x || 0, msg.y || 0);
          return true;
        case "snip":
          return snip();
        default:
          return null;
      }
    })().then(reply, (e) => reply({ error: String(e) }));
    return true;
  });
})();
