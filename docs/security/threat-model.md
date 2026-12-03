# Folio threat model

Written for the security audit of December 2026 (`docs/security/audit-2026-12.md`), against
the decisions in `docs/adr/` and the code on `main` at that time. It names what Folio protects,
from whom, where the trust boundaries are, and — for each promise Folio makes to students and
instructors — the controls, the tests that prove them, and the gaps that remain. A gap is
written down rather than claimed away.

## 1. Assets

| Asset | Why it matters | Where it lives |
|---|---|---|
| The student's paper, notes, sources and AI conversations | Private work; may hold personal data | `<data>/projects/<id>/project.sqlite` and `blobs/`, draft journals in `drafts/` |
| The **record** (audit table, hash chain) and the tables reports are built from | What an instructor relies on: how the paper was made, what the AI did | Each project database |
| The record's **fingerprint** (last hash) | Lets two copies, or two moments, be compared | Printed on the AI statement, provenance report, instructor PDF, review banner |
| `.folio` packages and backups | Move and restore a project; may be sealed with a password | Wherever the student saves them; `<data>/backups/` |
| The student's computer itself | Folio runs code, parsers and a model server on it | — |
| Capture pairing tokens | Let a browser extension write into the open project | App DB (SHA-256 only), extension storage |
| The model server's per-launch key | Keeps other local programs off the model | Memory and the child's environment |

## 2. Actors

| Actor | Capability | Goal |
|---|---|---|
| **The student wanting to fake their record** | Full control of their own computer and account: can edit SQLite files, change the clock, script input, run Folio's open-source code | Hide AI use, invent effort or history, change the paper after the fact |
| **A malicious file** (PDF, picture, Office/EPUB/HTML/ODT/RTF, ZIM, BibTeX/RIS) | Bytes the student imports | Code execution or memory exhaustion in Folio; fake details |
| **A malicious web page** (captured, or open in the browser while Folio runs) | Content inside a capture; requests to `127.0.0.1` from a browser tab | Script in Folio's window; write into the project through the Capture port; DNS rebinding |
| **A malicious dictionary pack or `.folio` project from someone else** | A SQLite file the student installs or opens (also an instructor reviewing a student's file) | Exploit the parser; plant triggers that act later; mislead the reviewer |
| **A compromised window** (XSS in rendered content) | Whatever the webview can call over IPC | Reach host-only actions: file paths, model registration, records only Folio may write |
| **Other local processes** (same machine) | Connect to loopback ports | Talk to the Capture receiver or llama-server; read logs |
| **Code the student runs** (their own, pasted, or an AI suggestion put into a code block) | Runs with the student's interpreter | Reach the network; leave something that runs later outside the sandbox |
| **The local model** | Writes text Folio receives | Inject instructions; invent quotes; write records |

Out of scope (stated in ADR-0030 and ADR-0056): malware running **as the student** — it can read
the data folder, the window's memory and every key Folio could keep there.

## 3. Trust boundaries

```
 ┌──────────── webview (untrusted UI) ────────────┐
 │ React, CSP: self only; no fs/shell/http plugins│
 └───────────────┬────────────────────────────────┘
                 │ IPC: 31 app commands (capabilities/main.json); actor fixed to the student
 ┌───────────────▼────────────────────────────────┐      ┌─ extractor child (folio --extract) ──┐
 │ trusted host + core (Rust)                     │─────▶│ PDF, Office, EPUB, HTML, ODT, RTF,   │
 │ pipeline: deny by default, HOST_ONLY, review   │ stdin│ pictures, OCR, packs, ZIM, export    │
 │ hash-chained audit in the same transaction     │◀─────│ pictures; limits; Job Object/rlimits │
 └──┬──────────────┬──────────────┬───────────────┘      └──────────────────────────────────────┘
    │ loopback+key │ loopback+token│ sandbox (netns/seccomp, Landlock, rlimits)
 ┌──▼──────────┐ ┌─▼────────────┐ ┌▼──────────────────────────┐
 │ llama-server│ │Capture recv. │ │ student's interpreter      │
 │ (verified)  │ │(off; paired) │ │ (Python, R, Julia, Node,   │
 └─────────────┘ └──────────────┘ │  Lean)                     │
                                  └────────────────────────────┘
 Files on disk: project databases, blobs, packages — readable and writable by the student.
```

## 4. Promises, controls, evidence, gaps

### 4.1 Offline by default, no hidden network

* **Controls:** no HTTP client crate anywhere (manifests scanned); the only sockets are the model
  server's and the Capture receiver's, on 127.0.0.1; the assistant's HTTP goes only to
  127.0.0.1 (`inference::http::send`); CSP `default-src 'self'` with `connect-src` IPC only;
  strict isolation on by default; online look-ups open the student's own browser, recorded and
  refused under strict isolation.
* **Evidence:** `app/tests/network.rs` (all four tests), `crates/inference/tests/server.rs`
  `starts_on_loopback_and_requires_the_launch_key`.
* **Gaps:** none found. Nothing stops the student's *browser* from fetching what they look up
  (by design).

### 4.2 Untrusted files parsed only in the limited extractor child

* **Controls:** `folio --extract` under `runtime::run_limited` (time, output cap, memory: Job
  Object on Windows, `RLIMIT_DATA` on Linux; one process); packs and ZIM files handed over as a
  file handle; zip reader with entry, part and total ceilings; XML reader that never expands
  entities; RTF depth and `\bin` bounds; ZIM cluster ≤ 128 MiB and redirect cycles; pictures for
  export decoded only in the child.
* **Evidence:** `crates/extractor/tests/*` (random bytes, bombs, damaged PDFs), ADR-0055 hostile
  tests, `app/tests/export_pictures.rs`.
* **Gaps:** `.folio` packages are read by SQLite **in the main process** (by design, ADR-0030):
  SQLite is hardened for untrusted files but is not sandboxed. Now opened read-only with
  `trusted_schema=OFF` and the packaged database's structure must be exactly Folio's (see 4.6).
  macOS has no enforced memory limit (ADR-0030).

### 4.3 Code runs sandboxed with no network

* **Controls:** Linux network namespace or seccomp filter (no IP sockets, no io_uring, no
  ptrace), rlimits, own process group killed on stop, cleared environment, HOME in the run's
  folder; macOS `sandbox-exec (deny network*)`; only saved code runs. **New:** Landlock confines
  every write to the run's own folder (plus `/dev/null`, `/dev/shm`), recorded as
  `limits.files_confined`. **New (ADR-0060):** macOS's profile also denies every write outside
  the run's folder (and a few devices); Windows runs inside Folio's AppContainer with no
  capabilities (no internet, LAN or loopback), the run's folder the only place granted to it,
  started suspended inside its Job Object; strict isolation works on Windows.
* **Evidence:** `crates/runtime/tests/sandbox.rs` (network, filter, limits,
  **`a_run_writes_only_inside_its_own_folder`**), **`crates/runtime/tests/confine.rs`** (macOS and
  Windows: network refused with a connecting baseline, writes outside refused),
  `app/src/host/compute.rs` tests.
* **Gaps:** on Windows an interpreter the container cannot run (unreadable files even after
  Folio's read grant, or one that starts a second process) runs uncontained and is recorded
  "not isolated" (refused under strict isolation). Reading is not restricted on Linux and macOS
  (an AI-suggested script can read the student's files; with no network and confined writes it
  cannot send or plant them); on Windows the container limits reading too. Unix-socket services
  (D-Bus) and, on Windows, services open to every AppContainer stay reachable (ADR-0049 §8,
  ADR-0060).

### 4.4 A tamper-evident record an instructor can check

* **Controls:** every change goes through the pipeline with an audit row in the same
  transaction; rows hash-chained (ADR-0024); triggers refuse UPDATE/DELETE; evidence words fixed
  by triggers. **New (this audit):** `domain::integrity` compares the tables reports are built
  from with the chain — AI sessions and answers, passage history and declared origins, the
  paper's text (saves now record its SHA-256), code runs, captures, evidence, and the database
  structure; reports call the record "intact" only when both agree. **New:** anchors —
  `audit::find_anchor` / `record.anchor` say whether today's record still contains an earlier
  fingerprint; the review banner compares one. **New (ADR-0060):** checkpoints —
  `record.checkpoint` records the fingerprint the student hands in ("Checkpoint for my
  instructor"), review lists them, the instructor report prints the data check, the checkpoints
  and the earlier fingerprint checked; "Check a submitted file" matches a file's SHA-256 with
  `document.exported`.
* **Evidence:** `crates/domain/tests/research.rs` tamper test; **`crates/domain/tests/integrity.rs`**
  (8 tests: removed AI session, changed tokens/model, relabelled/reworded/removed passage, swapped
  paper text, dropped/added trigger, evidence without its event, anchors); `record.check` asserted
  in the assistant, Glass Screen, capture, compute and package tests.
* **Gaps (inherent offline, see the audit §3):** a student with Folio's source can **rebuild a
  whole consistent record from scratch**, **append** invented events at the end, or **cut** the
  newest events off; timestamps come from the computer's clock; activity is observed input
  (an auto-typer looks like typing); text typed from another screen looks typed. Only an
  **anchor kept outside the student's computer** bounds the first three. No per-project key
  helps: any key Folio can use on the student's computer, the student can read.

### 4.5 Review mode changes nothing

* **Controls:** `execute` refuses every command but open/close and model load/unload while in
  review; imports, drafts, assistant, code runs and recorded exports are refused or skipped;
  packages under review are unpacked to a marked folder, never registered, removed afterwards.
  **Fixed:** the Lake-folder dialog wrote `compute.lake.set` into a reviewed project (host-only
  commands bypassed the review check).
* **Evidence:** `app/src/host.rs`
  `typing_is_journaled_offered_back_exports_are_recorded_and_review_changes_nothing` (now with
  the Lake dialog), `app/tests/packages.rs` review test.
* **Gaps:** model registration, label pictures and dictionary packs (app-level, not the
  project) still work during review; they do not touch the reviewed project.

### 4.6 The assistant can only propose, inside recorded sessions

* **Controls:** the assistant actor is granted proposals only; `run_as_assistant` checks
  `ASSISTANT_MAY` and an open session; exchanges are recorded by Folio (system actor), passages
  digest-checked, answers checked word for word; passages framed as data.
* **Evidence:** `crates/domain/tests/assistant.rs`, `crates/domain/tests/pipeline.rs`
  `deny_by_default_and_the_assistant_cannot_use_user_only_commands`; **new**
  `app/src/host/policy_audit.rs` asserts every command granted to the assistant is a proposal
  and none is shared with the window.
* **Gaps:** prompt injection can still steer the *wording* of an answer (labelled, unverified
  unless a quote is found); it cannot write a record or decide anything.

### 4.7 The window cannot do host-only actions

* **Controls:** Tauri capabilities list exactly the 31 app commands (build-time manifest);
  `withGlobalTauri: false`, `freezePrototype: true`; the actor comes from the host session;
  `HOST_ONLY` refuses path-taking and Folio-only commands; paths only from native dialogs.
* **Evidence:** `app/tests/commands_allowed.rs`; **new** `app/src/host/policy_audit.rs`: a
  reviewed table of all 130 registered commands (125 at the audit, plus 5 for group hand-offs) with their actors and window reach, a check
  that `HOST_ONLY`/`ASSISTANT_MAY`/grants name real commands, and that every command the table
  says is out of reach is refused through `execute`.
* **Gaps:** a compromised window can still do anything the student can do in the window
  (delete a project with its typed confirmation, mark milestones, send heartbeats). Rendering:
  React text only; KaTeX (`trust: false`) is the only HTML; reports in a `sandbox=""` iframe.
  CSP **now** also sets `object-src`, `base-uri`, `form-action`, `frame-ancestors` to `'none'`.

### 4.8 Encrypted `.folio` packages

* **Controls:** Argon2id 64 MiB / 3 passes / 1 lane, 16-byte salt; ChaCha20-Poly1305 per entry,
  random nonce, entry key as AAD; parameters pinned on open; strict entry paths; refusal leaves
  nothing; keys zeroized. **New:** the core refuses a password under 8 characters for a new
  sealed file (it was only the window that said so); the packaged database's structure must be
  Folio's own.
* **Evidence:** `crates/domain/tests/packages.rs` (incl. **new**
  `a_package_database_with_a_planted_or_missing_trigger_is_refused`), `app/tests/packages.rs`.
* **Gaps:** an unencrypted package is "consistent", not "authentic" (no signing key); anyone
  with the password can rewrite a sealed one; live data and backups are not encrypted at rest.

### 4.9 Capture and llama-server ports

* **Controls:** both bound to 127.0.0.1; Capture off by default, paired by a 6-digit one-time
  code (5 min, 5 wrong codes end it), 256-bit bearer token (hash stored), Host and Origin checks
  (DNS rebinding, web pages), no CORS, header/body limits, rate limits, refusal before the body
  is read; llama-server on a random port with a 256-bit per-launch key in its environment,
  cleared environment, files verified against the build manifest before every launch.
* **Evidence:** `app/src/capture_server.rs` tests, `ui/e2e/capture/extension.mjs` hostile page,
  `crates/inference/tests/server.rs`; **new** `prompts_and_answers_never_reach_the_server_log`.
* **New (ADR-0060):** a Capture port another program holds is detected (no pairing code is
  shown); the extension sends its token or a capture only after Folio proves itself
  (`POST /hello`: HMAC-SHA256 under the token's hash over a fresh nonce); llama-server's log
  has file paths replaced (`<model>`, `<home>` …).
* **Gaps:** the Capture port stays fixed (47615; the extension may reach only that address).
  Pairing relies on the code reaching Folio, which holds the port while it shows the code; a
  six-digit code cannot authenticate the receiver. llama-server answers `/health` without the
  key.

### 4.10 Never invented data

* **Controls:** missing details stay missing; detected values marked by origin; quotes found
  word for word; tokens "not reported" unless reported. Unchanged by this audit; the new
  integrity check reports "not covered" for papers saved before saves carried a hash, rather
  than guessing.

## 5. Residual risks in one place

See `docs/security/audit-2026-12.md` §4 (open items) for severity and recommendations.
