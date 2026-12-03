# Folio Capture

A browser extension (Manifest V3; Chrome, Edge, and Firefox 128+) that sends the page you are
reading to **Folio on your own computer**. MIT licensed. No remote code, no analytics, no
account, nothing sent online: the only address it can reach is Folio's local receiver at
`http://127.0.0.1:47615`, enforced by the manifest's host permissions and CSP.

## What it captures

| Action | What Folio receives |
| --- | --- |
| **Send page to Folio** | The whole page as rendered, photographed screen by screen and cut into printed-paper-shaped pages; the text that was visible, with where it sat on each page; the URL, title and capture time; the citation details the page declares. |
| **Send selection** | The same snapshot, plus the words you selected. Folio proposes them as a quote located in the snapshot (page and region); you accept or reject it. |
| **Snip a region** | Only the box you draw, with the visible text inside it. |

Each screenful's text is read right after it is photographed, so the snapshot's text is what its
picture shows. The pictures you could see (images, SVG, canvas, video) are cut from the page's
own picture and sent with their place, so Folio's Glass Screen lists them as figures.

Folio seals the snapshot as a PDF (the pictures, with the visible text as an invisible layer) and
keeps it as the source's original: if the page changes or disappears, the snapshot is what you
read. Text the page hides (collapsed, transparent, clipped or off-screen) is never captured.

Citation details are taken only from what the page declares about itself — `citation_*`
(Highwire) tags, Dublin Core, schema.org JSON-LD, OpenGraph — and Folio marks them as
detected and unverified. Nothing is guessed; what a page does not state stays unknown.

## Pairing

1. In Folio, turn on **Folio Capture** (it is off by default) and choose **Show pairing code**.
2. Click the extension's button and enter the six-digit code (valid for five minutes, once).
3. The extension keeps a private token; Folio stores only its fingerprint. **Revoke all** in
   Folio, or **Unpair** here, ends it.

Captures go into the project open in Folio.

## The popup

It always says where you stand: **Not connected** (Folio closed, or Capture off), **Not paired**,
**Paired** (and the project captures go to), **No project open** or **Read-only** (why nothing can
be captured now), **Capturing** (screen by screen), **Saved** (where it went, and **Show in
Folio**), or **Refused** (Folio's reason). Keyboard: `Alt+Shift+F` opens it (change it in the
browser's extension shortcuts, where *Send this page to Folio* can also get a key); every control
is reachable with Tab, and status changes are announced to screen readers.

## Install for development

* Chrome / Edge: `chrome://extensions` → Developer mode → *Load unpacked* → this folder.
* Firefox: `about:debugging` → *This Firefox* → *Load Temporary Add-on* → `manifest.json`.

## Tests

The pure parts (metadata parsing, stitching and page-cutting math, the visibility rule) are
plain ES modules tested with node's built-in runner, no dependencies:

```
npm test        # node --test test/*.test.mjs
```

The whole path — this extension, unpacked in headless Chromium, paired with the real Folio core's
receiver, capturing test pages that are read back from the project — is tested by
`ui/e2e/capture/extension.mjs` (see the repository README).
