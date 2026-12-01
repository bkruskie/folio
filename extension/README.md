# Folio Capture

A browser extension (Manifest V3; Chrome, Edge, and Firefox 128+) that sends the page you are
reading to **Folio on your own computer**. MIT licensed. No remote code, no analytics, no
account, nothing sent online: the only address it can reach is Folio's local receiver at
`http://127.0.0.1:47615`, enforced by the manifest's host permissions and CSP.

## What it captures

| Action | What Folio receives |
| --- | --- |
| **Send page to Folio** | The whole page as rendered, photographed screen by screen and cut into printed-paper-shaped pages; the text that was visible, with where it sat on each page; the URL, title and capture time; the citation details the page declares. |
| **Send selection** | The same snapshot, plus the words you selected. Folio proposes them as a passage located in the snapshot; you accept or reject it. |
| **Snip a region** | Only the box you draw, with the visible text inside it. |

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

## Install for development

* Chrome / Edge: `chrome://extensions` → Developer mode → *Load unpacked* → this folder.
* Firefox: `about:debugging` → *This Firefox* → *Load Temporary Add-on* → `manifest.json`.

## Tests

The pure parts (metadata parsing, stitching and page-cutting math, the visibility rule) are
plain ES modules tested with node's built-in runner, no dependencies:

```
npm test        # node --test test/*.test.mjs
```
