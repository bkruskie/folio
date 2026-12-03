# ADR-0061: Audit follow-ups — runs confined on macOS and Windows, checkpoints, submitted files, Capture proof, defensive SQLite

Status: accepted (built). Closes the open items O1–O4 and O6–O9 of the December 2026 security
audit (`docs/security/audit-2026-12.md` §4). Extends ADR-0049 (sandboxed runs), ADR-0056
(Capture), ADR-0058 (integrity, anchors, Landlock).

## Context

The audit left code runs confined for writing on Linux only (macOS denied the network but not
writes; Windows had neither), anchors without a way for students to hand one in, no way to
check a submitted file against the recorded exports, the model's path in llama-server's log, a
fixed Capture port another local program could take, CI actions pinned by tag, and packages
parsed by SQLite without its defensive settings.

## Decision

### 1. macOS: the profile confines writes (O1)

`sandbox-exec` now runs every program with `runtime::sandbox::MACOS_PROFILE`:
`(allow default)(deny network*)(deny file-write*)` and writes allowed only beneath the run's
folder (passed as the `RUN_DIR` parameter, its real path: the profile matches resolved paths
and `/var`, `/tmp` are links into `/private`), plus `/dev/null`, `/dev/zero`, `/dev/tty`,
`/dev/dtracehelper` and `/dev/fd/N`. Reading and running programs are unchanged. The outcome
records `files_confined: true` whenever the profile ran the program.

### 2. Windows: Folio's AppContainer (O2)

`runtime::appcontainer` (windows-sys, no new crate) starts the run inside an AppContainer named
`folio.coderun`, made on first use without administrator rights (`CreateAppContainerProfile`,
or `DeriveAppContainerSidFromAppContainerName` when it exists):

* **No capabilities** are granted: no `internetClient`, no `privateNetworkClientServer`, so
  Windows refuses connections to the internet, the local network and this computer's loopback
  (only an administrator can exempt a container from the loopback block, by name).
* **Writes**: the run's folder gets one inheritable full-access entry for the container's SID.
  Nothing else the student can write is granted. Windows itself gives every AppContainer its own
  profile folder and registry key; nothing outside the container runs from them.
* **Reads** are limited too (unlike Linux and macOS): an AppContainer reads what grants
  "ALL APPLICATION PACKAGES" (Windows' folders, Program Files) or its SID. An interpreter
  installed elsewhere (python.org's default per-user install, a conda folder) gets one read-and-
  execute entry for the container's SID on its folder (and on the folder above `Scripts`/`bin`),
  added once (skipped when present) and not otherwise changed. Folders under Windows and Program
  Files are never touched.
* The process is created **suspended**, put in the Job Object (memory, CPU, one process,
  killed when the job closes), then resumed; it inherits only its three standard handles
  (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). Stop, timeouts and floods terminate the whole job.
* Only a folder Folio made for the run is ever changed: `SandboxSpec::own_folder`. A Lean run
  inside the student's Lake project, and the interpreter version check, run without the
  container.
* `isolation_method()` probes once (`cmd.exe /d /c exit 0` in a fresh folder) and reports
  `Isolation::AppContainer` (`"app_container"` in the record). Strict isolation is now possible
  on Windows; a run that cannot be contained is refused under it, as on other systems.
* **Fallback, stated:** compute probes each interpreter once with a one-line program inside the
  container. An interpreter that does not start there (its files are unreadable to the
  container, or it needs a second process, e.g. elan's `lean` proxy under the one-process job)
  runs without the container: recorded `isolation: none`, `files_confined: false`, refused
  under strict isolation. Nothing is claimed that was not in place.
* Known limit, as on Linux with Unix sockets: a contained process can still use local services
  that admit every AppContainer (some named pipes and RPC endpoints).

`SandboxOutcome::files_confined` is true on Windows only when the run was contained.

### 3. Checkpoints for instructors (O3)

`record.checkpoint` (student, window-reachable, reviewed in `policy_audit.rs`) records
`record.checkpointed` with the fingerprint of the record as it stood before the event (and the
event count it covers, and an optional note "where it goes"). It is refused when the chain does
not verify (a checkpoint of an altered record would vouch for nothing) and in review mode.
"Checkpoint for my instructor…" (project tools and command palette) shows the fingerprint large,
grouped in fours, with a Copy button and the plain explanation "Hand this to your instructor;
later they can check the project still continues from it." `record.checkpoints` lists every
checkpoint with whether its fingerprint is still the hash of that event in today's record.

The instructor's side is one flow: in review mode the banner takes the earlier fingerprint
(`record.anchor`), lists the recorded checkpoints, and the instructor report's cover now prints
(a) whether the project's data agrees with the record (`integrity::check`), (b) the checkpoints
the record holds, (c) the result for the earlier fingerprint last checked for this project, and
(d) how to use checkpoints. Scenario 11 covers it end to end (student checkpoint, later work,
instructor review, banner compare, checkpoints dialog).

### 4. Check a submitted file (O4)

Review mode: "Check a submitted file…" opens the system's open dialog (Tauri command
`check_submitted_file_dialog`, granted in `capabilities/main.json`); the host hashes the chosen
file (SHA-256, streamed, at most 2 GiB) and compares it with every `document.exported` event
(`integrity::submitted_file`): exactly the bytes of an export → which paper, when, which format,
which version and words; otherwise "does not match any of the N exports this project recorded"
(re-saving a file changes it). Reads only; records nothing; the window never sees the path.

### 5. Smaller items

* **O6** llama-server's standard error is copied to its log through `LogScrub`: the model's and
  projector's paths, their folders, the server's folder and the home folder become `<model>`,
  `<model folder>`, `<server folder>`, `<home>` (both slash directions). The device report Folio
  reads is unchanged. Tested against the real server.
* **O7** Capture keeps its fixed port (the extension's manifest allows exactly that address).
  When another program already listens there, the receiver does not start, the panel says so
  (`port_taken`) and **no pairing code is shown**. Before sending its token or a capture, the
  extension asks whoever answers to prove it is the Folio it paired with: `POST /hello` with a
  fresh nonce and the token's id (first 16 hex digits of its SHA-256); Folio answers
  `HMAC-SHA256(SHA-256(token), "folio-capture-proof-v1:" + nonce)` from the hash it stored at
  pairing. The token never travels before that check; a program that took the port (on Windows
  a program can even bind over a non-exclusive socket) cannot answer, and the extension sends
  nothing. Pairing itself still trusts that the code shown by Folio reaches Folio (a six-digit
  code cannot authenticate the receiver); it is only shown while Folio holds the port.
  Port negotiation was not added: the extension would need permission for every local port.
* **O8** every GitHub Action is pinned by commit SHA with its version in a comment;
  `dtolnay/rust-toolchain` is pinned to the `stable` branch's commit with `toolchain: stable`.
* **O9** every SQLite connection Folio opens — project, app, packages, hand-offs — gets
  `SQLITE_DBCONFIG_DEFENSIVE`, `TRUSTED_SCHEMA` off, `WRITABLE_SCHEMA` off and
  `cell_size_check` (`storage::harden`).

## Consequences

* Tests: runtime `tests/confine.rs` (macOS 2, Windows 5: loopback and internet refused with a
  baseline that connects outside, writes outside refused and inside kept, strict refusal when
  not containable, stop of a contained run, real Python where the runner has it), 2 unit tests
  for Windows command lines and environment blocks; storage 1; inference 1 unit + real-server
  assertion; domain capture 2; app capture 3, checkpoints 2; export instructor notes; UI 5;
  extension 2; scenario 11 extended.
* No migration; `record.checkpointed` lives in the audit table. One new command, one new
  Tauri command, one new query (`record.checkpoints`).
* Windows changes the permissions of a run's own folder (deleted after the run) and, once, adds a
  read entry for Folio's container to an interpreter folder outside Windows/Program Files.
