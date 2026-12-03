# ADR-0056: Folio Capture end to end, receiver hardening, and release artifacts

Status: accepted (built and tested).

## Context

Folio Capture (ADR-0029) had never run in a real browser: its pure functions had node tests and
the receiver and host had unit tests, but no test loaded the extension, pressed its button and
read the result back from a project. The owner's decisions stand: the connection is local only,
to the project open in Folio; the physical snapshot (the page exactly as seen, paginated like a
printed copy) is the sealed original; its text is what was visible; a quote points to its page
and region; the citation keeps the URL and the retrieval date; details are detected but
editable; pictures go to Glass Screen; everything is recorded. Releases were Windows-only.

## Decision

### 1. An end-to-end test of the real extension

`ui/e2e/capture/extension.mjs` launches Chromium with `extension/` unpacked
(`--load-extension`; Playwright's Chromium or Chrome for Testing, since branded Chrome 137+
ignores the flag), presses the toolbar button with the DevTools `Extensions.triggerAction`
command (which also grants `activeTab` for that tab, exactly as a click does) and drives the
popup's own fields and buttons. The receiver is the real `capture_server` with the real
`CoreHost` behind it: the screens bridge now starts it when its Capture switch is turned on,
as the app does. Four local pages are captured: an article with `citation_*` tags (with a
selected quote), a long page with a sticky header (Dublin Core), a page with two pictures, and a
hostile page (hidden and generated text, overridden DOM methods, PDF syntax and script in its
title and meta tags, a scroll-triggered text change, and its own requests to the receiver). The
test reads the project back: the sealed PDF (its SHA-256 is the record's fingerprint and the
stored file's), page locators, detected and editable details with URL and retrieval date, the
quote as proposed evidence at its page and region (cut from the snapshot), the pictures Glass
Screen lists, the record's events and actors, and the refusals. It runs in CI as the `capture`
job (Linux), next to `scenarios`. Popup screenshots are kept as artifacts.

It found that **no capture had ever worked**: the service worker turned the screenshot's
`data:` URL into a blob with `fetch`, which the extension's own CSP (`connect-src` only Folio)
blocks. Data URLs are now decoded in `lib/dataurl.js`.

### 2. Text from what each screenshot shows

Text was read once, before the page was scrolled, so a page that changes as it scrolls (lazy
loading, or a page trying to slip words in) could give a text layer that differs from its
pictures. Now each screenful's text and pictures are read right after that screenful is
photographed, keeping only what lies in the rows that shot adds (`shotBand`), so the invisible
text layer always matches the picture under it.

### 3. Quotes point to page and region

* The extension already records each visible line's box. After the snapshot is read, Folio
  finds each line, word for word, in the extracted text (`capture::word_positions`) and records
  the boxes with the capture (`capture.record`, `words`), in the same word-position table OCR
  uses (`ocr_words`). They are the browser's layout, observed, never estimated; a line that
  cannot be found is left out. Re-reading a snapshot keeps them.
* `evidence.propose` now narrows its locator from the segment (for a PDF, the whole page) to the
  quoted words themselves (`research::quote_range`, the same whitespace rule as `quote_found`),
  for the assistant as well as for Capture.
* So a captured quote has a page and a character range, and `evidence.ocr_crop` cuts its lines
  out of the snapshot. The extension is told the page (and Folio the region) when it answers.

### 4. Pictures go to Glass Screen

The extension finds the pictures the student could see (`img`, `svg`, `canvas`, `video`, at
least 24 px, visible by the same rule as text), cuts each from its page's own canvas (identical
pixels) and sends it with its box. The snapshot PDF places each again, exactly over itself, as
its own image object: the page looks the same, and PDFium (so Glass Screen's "pictures found on
this page") lists each picture at its place, ready to be saved as figure evidence. The host
never decodes them (ADR-0034); they are checked as JPEG by header only, at most 40 per page.

### 5. Receiver hardening (`app/src/capture_server.rs`)

* The request line and headers are read through a 16 KB limit (a line without an end could
  previously be read without limit). Repeated `Host`, `Origin` or `Content-Length`, a
  non-numeric length, `Transfer-Encoding` and a missing HTTP version are refused.
* Bearer tokens are parsed case-insensitively and must be 64 hex digits before they are looked
  up. Unknown routes are 404 before authorization; every route but pairing needs the token
  before any body is read.
* Limits: 8 requests at once (more get 503 unread); 10 pairing attempts and 60 unpaired requests
  a minute (429); 30 captures a minute and one capture saved at a time. In the host, five wrong
  codes end the code being shown, even if the right one comes next.
* A capture Folio cannot keep is refused **before its body is read**: no project open (409) or
  the open project is open for review (423). `GET /status` also says `review`, so the popup can
  say why before the student captures. Malformed captures get 422 with the core's reason.
* Responses carry `X-Content-Type-Options: nosniff`, never CORS headers. After answering, the
  receiver stops writing and drains what is still arriving for up to 3 s, so a refused upload
  gets its answer rather than a reset.
* `POST /show` ("Show in Folio"): the window is brought forward and opens the captured source
  (`capture://show`), only for a capture in the open project.
* Local processes running as the student are outside this threat model (they can read Folio's
  data folder); the defences are against web pages, other computers and guessing.

### 6. Strict isolation and Capture

Strict isolation (ADR-0030) is about what Folio sends **out**; Folio has no outbound client. A
capture is an **inbound, loopback-only** action the student starts in their own browser, after
pairing it with a code Folio showed them. So strict isolation does not turn the receiver off;
the receiver keeps its own switch, off by default, and the network panel shows it while it
listens. Turning strict isolation on does not need Capture off, and turning Capture on does not
weaken strict isolation.

### 7. The popup

Folio's look (tokens from `ui/tokens/tokens.json`, light and dark, more contrast when asked),
every text pair at 4.5:1 or better, labelled field, named buttons, a polite live status and an
alert for refusals, focus moved to the next useful control, `Alt+Shift+F` to open it and a
`send-page` command to bind. It always shows one state: *Not connected* (Folio not listening),
*Not paired*, *Paired* (naming the project), *No project open* / *Read-only* (why nothing can be
captured), *Capturing* (screen by screen), *Saved* (where, how many pages, the quote's page,
and *Show in Folio*), *Refused* (Folio's reason). A revoked token is forgotten, so the popup
asks to pair again.

### 8. Release artifacts

On a green push to `main`, `publish` replaces the **Latest build** pre-release with: the Windows
installer (NSIS), Linux `.AppImage` and `.deb` (built in the `linux` job after its tests), macOS
`.dmg` for Apple silicon and Intel (built in each `macos` job), and the extension as a zip (from
the `capture` job, after its end-to-end test). `publish` needs `linux`, `windows`, `macos` (both)
and `capture`. Nothing is signed; the release notes say how to open each.

What signing would need (no secrets were added):

* **Windows**: an Authenticode code-signing certificate (an OV or EV certificate, or Azure
  Trusted Signing), set as `bundle.windows.certificateThumbprint` / a `signCommand` in
  `tauri.conf.json`, with the certificate or signing credentials as repository secrets. EV or
  Trusted Signing avoids most SmartScreen warnings from the first download.
* **macOS**: an Apple Developer ID Application certificate (Apple Developer Program), imported
  on the runner from secrets (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`,
  `APPLE_SIGNING_IDENTITY`), and notarization credentials (`APPLE_ID`, `APPLE_PASSWORD` as an
  app-specific password, `APPLE_TEAM_ID`, or an App Store Connect API key). Tauri signs, submits
  for notarization and staples when these are set; hardened runtime entitlements may be needed
  for the bundled model server.
* **Linux**: AppImages can carry a GPG signature (`SIGN=1`, `SIGN_KEY`, `APPIMAGETOOL_SIGN_PASSPHRASE`);
  `.deb` files are usually signed through an apt repository's `Release` file rather than one by
  one. Publishing `SHA256SUMS` signed with a project key is the simpler first step.
* **Tauri updater** (if Folio adopts it, ADR-0017): its own key pair (`TAURI_SIGNING_PRIVATE_KEY`).
* **The extension**: the Chrome Web Store and addons.mozilla.org sign what they publish; a
  self-hosted Chrome extension needs a stable `key` in the manifest (a private key kept secret)
  so its ID does not change.

## Consequences

* A capture is proven to work in a real browser on every push, and the run is the scenario
  "journalism capture" no longer marked as not exercised.
* A picture is listed twice in Glass Screen only in the sense that the whole page is a picture
  too; the page-sized entry is the snapshot itself.
* Assistant-proposed quotes now point to the exact words rather than the whole segment.
* Firefox is still tested only through the pure functions (no Firefox in the CI job).
* The Linux and macOS packages bundle whatever `app/resources/llama` holds on that runner (the
  cached Linux build; nothing on macOS yet).
