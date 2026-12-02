# ADR-0049: Equations, code blocks, sandboxed runs and Lean checks

Status: accepted (built, first slice).

## Context

The owner: "We also support math related functions", "Support for lean and code running too".
Students in quantitative subjects need equations that export as real equations, code listings,
code they can run, and proofs they can check — offline, with the interpreters already on their
computer, and with the same provenance as everything else in Folio.

## Decision

1. **Contract.** Five nodes join the document contract: inline `math{latex}`, display
   `mathBlock{segmentId, latex, label|null, numbered}`, inline `eqref{label}`,
   `codeBlock{segmentId, language, caption|null, lineNumbers}` (plain text content, no marks) and
   `computedOutput{segmentId, runId, output}`. Labels are unique per paper; a reference to an
   unknown label is allowed and prints "(??)" everywhere (never a guessed number). Display
   equations, code and outputs are followed in segment history like text (`$$…$$`, the code,
   `[computed output of crn_…]`); they are not counted as words.
2. **One LaTeX reader** (`crates/math`, no dependencies) writes **OMML** for Word (an equation
   Word can edit; numbered equations between a centre and a right tab), **MathML** with the TeX as
   an annotation for HTML, and a TeX-style **box layout** for the PDF drawn with the **KaTeX
   fonts** (SIL OFL 1.1, 14 faces, ~400 KB, subsetted, ToUnicode per glyph *and meaning*, so ℝ
   copies as ℝ). Markdown keeps `$…$`/`$$…$$` with `\tag{n}`. The editor previews with KaTeX
   (MIT) — the same fonts as the PDF. LaTeX the exporter cannot read is printed as its source,
   marked "[equation not converted: …]", and the equation editor says so before export
   (`math.check`). Chosen over Latin Modern / STIX Two Math: those ship CFF outlines (`font.rs`
   subsets TrueType only) and would look different from the editor's preview.
3. **Code blocks**: language list, caption → "Listing N" (numbered in order, as figures are),
   line numbers; highlighted with Prism's tokenizer (MIT) and Folio's own small grammars
   (Python, R, Julia, Lean, …). Exports: Word `Code` style (Consolas), PDF KaTeX Typewriter
   (fixed cells, wrapped by character), HTML `<pre><code>`, Markdown fences.
4. **Running code** (`runtime::sandbox`): the student's own interpreter (Python, `Rscript`,
   Julia, Node; detected on `PATH`, never downloaded), in a child process with: Linux — its own
   empty network namespace (via an unprivileged user namespace when needed) or, where that is
   refused, a seccomp-BPF system-call filter (see 8); macOS —
   `sandbox-exec` denying network (not yet run on a Mac); Windows — no per-process isolation
   available, reported as "not isolated". Strict isolation (the existing setting) refuses a run
   when isolation cannot be put in place, and says why; otherwise the record says "none".
   Cleared environment (no proxies), a fresh folder under the project's `scratch/`, CPU time,
   address space (not enforced on macOS), file size, wall time and output limits, its own process
   group killed on Stop/timeout. Only **saved** code runs: the core refuses a record whose code is
   not the saved block's text. Outputs: printed text, and PNG/JPEG/CSV/TXT files written to
   `outputs/` (matplotlib figures left open are saved there, Agg backend).
5. **Records** (`domain::compute`, project migration 27, kind `crn`):
   `code_runs` and `code_outputs`, written only by Folio (`code.run.record`, system actor),
   never changed or deleted (triggers), audited as `code.run.recorded` / `proof.check.recorded`:
   code and SHA-256, interpreter path and its own `--version` line, start/finish, how it ended,
   limits, isolation, stdout/stderr, output files with SHA-256, the previous run of the block
   and whether outputs (and code) changed, and the origins the editor declared for the block —
   so code inserted from an assistant suggestion (fenced code becomes an AI-inserted code block)
   is named as such on every run. `compute.limits.set` (student) and `compute.lake.set`
   (host-only, folder from the native dialog) are revisioned settings.
6. **Lean 4**: `lean --json Block.lean` (or `lake env lean --json` in the project's Lake project,
   which Folio only reads — it builds nothing), same sandbox, at least 4 GB. The result —
   proof complete, `sorry` used, errors, did not finish — is decided by the core from Lean's own
   messages (JSON and plain formats parsed); goals are shown from "unsolved goals" messages.
7. **Computed outputs** in the paper are marked as such (run, interpreter, time); the paper says
   when a newer run of that code gave the same or different results and can switch to it.
   Exports print them as ordinary content (picture, table, monospaced text). The AI usage
   statement and the provenance report list every run and check, with code hash, interpreter,
   result, outputs and where the code came from.

8. **Two Linux isolation methods**, tried in this order in the child before exec; the record
   says which one held (`isolation`: `network_namespace`, `syscall_filter`, or `none`).
   - *Network namespace* (`unshare(CLONE_NEWNET)`, with `CLONE_NEWUSER` when not root): the run
     sees only a loopback device that is down. Every IP connection fails (`ENETUNREACH`),
     including to 127.0.0.1 on the student's computer, because that loopback is not the
     computer's. Ubuntu 24.04's default AppArmor policy and GitHub's runners refuse this to
     unprivileged programs, so on many students' computers it is not available.
   - *System-call filter* (needs no privileges: `PR_SET_NO_NEW_PRIVS`, then
     `PR_SET_SECCOMP`/`SECCOMP_MODE_FILTER`; the BPF is written by hand in `runtime::sandbox`,
     no new dependency), inherited by everything the run starts and impossible to remove:
     `socket()` and `socketpair()` for any family but `AF_UNIX` fail with `EACCES` (IPv4, IPv6,
     netlink, packet, Bluetooth, …) — so **local network to 127.0.0.1 / ::1 is blocked too, which
     is intended**: a local service (a proxy, a database, another program's web port) could reach
     the network or hold the student's data. `io_uring_setup/enter/register` fail with `ENOSYS`
     (io_uring can open sockets without `socket()`; runtimes such as Node's libuv fall back to
     ordinary calls). `pidfd_getfd`, `ptrace` and `process_vm_writev` fail with `EPERM` (taking
     or driving another process's open sockets). The filter checks the ABI first: a call from
     another architecture (i386 `int 0x80`, where `socketcall` lives; arm32 compat) or x86_64's
     x32 numbering kills the run (SIGSYS). Built for x86_64 and aarch64; other architectures
     have only the namespace.
   - Unix-domain sockets stay usable under both (Python's multiprocessing, R's parallel and
     Jupyter-style tools need them). Neither method stops code from talking to a local service
     that listens on a Unix socket path (e.g. the session's D-Bus or the system's name
     resolver), which could act on its behalf; the cleared environment hides their addresses
     but does not lock them. This is a known limit, stated here rather than claimed away.
   - `isolation_supported()` / `isolation_method()` probe each method once (a tiny
     `/bin/true` run under required isolation). Strict isolation accepts either method and
     refuses the run, saying why, only when neither can be put in place. A test-only, per-thread
     switch (`runtime::sandbox::testing::with_methods`) turns methods off so the filter and the
     refusal are tested on any machine.

## Consequences

- Tests: `math` 10; runtime sandbox 9 (fake interpreters: limits, kill with children, output
  flood, CPU and file limits, Python memory limit and a refused connection; the system-call
  filter with namespaces switched off: real Python to 1.1.1.1, 127.0.0.1, UDP, IPv6 and netlink
  refused with EACCES, AF_UNIX pairs and path sockets working, io_uring ENOSYS, an x32 call
  killed, children inheriting it; the refusal when neither method is available); domain 3 unit +
  4 integration; export 3 (OMML, MathML, Markdown; PDF read back with PDFium: symbols incl. ℝ,
  numbers at the right margin, centred equations, monospaced code); app compute 5 (fake
  interpreter, limits/stop, real Python network attempt under the machine's method and under
  the filter alone — all with strict isolation on —, refusal with neither method, fake Lean); UI 8.
- Not yet: Lean run against a real toolchain (none installed here); R, Julia, Node runs (fake
  only); macOS/Windows sandbox paths not run; network isolation in Windows; KaTeX commands the
  exporter does not know (e.g. `\color`, `\xrightarrow`) export as source; no OMML→LaTeX import;
  equation regions in sources are captured with Glass Screen's existing region tool as figure
  evidence (no equation-specific OCR).
