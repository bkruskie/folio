# ADR-0029: Folio Capture — the page as it looked, sent from the browser to this computer only

Status: accepted (built, first slice).

## Context

Students read much of their research on the web, and pages change or vanish (link rot). The
owner's decisions: Folio keeps a **physical snapshot** of the page — what was shown on screen is
what matters — stored in the project like any other paper, sealed, and paginated like a printed
copy; the text comes from what was visible; citation details are detected from the page, never
invented; everything stays local.

## Decision

1. **Extension** (`extension/`, MV3, MIT, no dependencies, no remote code or analytics): *Send
   page*, *Send selection*, *Snip region*. It photographs the rendered page screen by screen
   (`captureVisibleTab`), cuts it into letter-shaped pages without slicing through lines, records
   the visible text with its on-screen boxes (hidden, transparent, clipped and off-screen text is
   excluded), the URL, title and capture time, and the citation details the page declares
   (`citation_*`, Dublin Core, schema.org JSON-LD, OpenGraph, `<title>`, in that order). Its only
   host permission and CSP `connect-src` is `http://127.0.0.1:47615`.
2. **Receiver** (`app/src/capture_server.rs`): std `TcpListener` bound to 127.0.0.1 on a fixed
   port, **off until the student turns it on** (and closed when turned off). Every request:
   loopback peer, `Host` must be `127.0.0.1`/`localhost` on our port (DNS rebinding), any
   `Origin` must be a browser extension (web pages refused), no CORS headers. Pairing: Folio
   shows a 6-digit one-time code (5 minutes, memory only); the extension exchanges it for a
   random 256-bit token; only the token's SHA-256 is stored (`capture_tokens`, app DB). All other
   requests need `Bearer <token>`; authorization is checked before the body is read; bodies over
   48 MB (pairing 4 KB) are refused from the header. The window shows "Capture on · this
   computer only" beside "Offline · Local only" while it listens.
3. **The snapshot is the original**: the host builds a PDF whose pages are the JPEG slices with
   an invisible text layer (Type0/Identity-H with a ToUnicode map, render mode 3, horizontally
   scaled to each run's box). It goes through the ordinary import pipeline — fingerprinted,
   kept, extracted by the existing PDF extractor, so page locators work unchanged — and is
   never modified. `captures` (project DB) records URL, normalised URL key, title, mode, capture
   time, fingerprint (must equal the stored file's SHA-256) and pages; triggers forbid UPDATE and
   DELETE.
4. **A source, with details as detected**: a `web_page` source is created for the student; the
   page's declared details are applied as `fetched` and unverified (each field validated on its
   own and dropped if malformed); `retrieved` is the capture date.
5. **A selection is proposed, never accepted**: `evidence.propose` now also allows the system
   actor, recorded as `EvidenceAuthor::Capture`, state `proposed`, located by searching the
   snapshot word for word. Only the student accepts.
6. **Paste matching**: `domain::capture::source_for_url(conn, url)` finds the captured source
   for a pasted `SourceURL` (scheme/host case, default ports, fragment and trailing slash
   ignored).

## Consequences

* A capture is a picture plus the words that were on screen: it proves what the page showed at
  that time, not that the page's claims are true, and the details remain "detected" until the
  student checks them.
* The receiver is the first listening socket in Folio. It is loopback-only, opt-in, paired and
  authenticated; the network test still forbids HTTP-client crates.
* Firefox support depends on its MV3 `background.scripts` and OffscreenCanvas; tested only as
  pure functions so far.
