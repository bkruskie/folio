# ADR-0045: Equations, code blocks, sandboxed runs and Lean checks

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
   empty network namespace (via an unprivileged user namespace when needed); macOS —
   `sandbox-exec` denying network (not yet run on a Mac); Windows — no per-process isolation
   available, reported as "not isolated". Strict isolation (the existing setting) refuses a run
   when isolation cannot be put in place, and says why; otherwise the record says "none".
   Cleared environment (no proxies), a fresh folder under the project's `scratch/`, CPU time,
   address space (not enforced on macOS), file size, wall time and output limits, its own process
   group killed on Stop/timeout. Only **saved** code runs: the core refuses a record whose code is
   not the saved block's text. Outputs: printed text, and PNG/JPEG/CSV/TXT files written to
   `outputs/` (matplotlib figures left open are saved there, Agg backend).
5. **Records** (`domain::compute`, project migration 22 on this branch, kind `crn`):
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

## Consequences

- Tests: `math` 10; runtime sandbox 7 (fake interpreters: limits, kill with children, output
  flood, CPU and file limits, Python memory limit and a refused connection); domain 3 unit +
  4 integration; export 3 (OMML, MathML, Markdown; PDF read back with PDFium: symbols incl. ℝ,
  numbers at the right margin, centred equations, monospaced code); app compute 4 (fake
  interpreter, limits/stop, real Python network attempt, fake Lean); UI 8.
- Not yet: Lean run against a real toolchain (none installed here); R, Julia, Node runs (fake
  only); macOS/Windows sandbox paths not run; network isolation in Windows; KaTeX commands the
  exporter does not know (e.g. `\color`, `\xrightarrow`) export as source; no OMML→LaTeX import;
  equation regions in sources are captured with Glass Screen's existing region tool as figure
  evidence (no equation-specific OCR).
