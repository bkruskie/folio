# Use cases: who uses Folio, what they try, and what happens

Fifteen students (and one instructor) with real deadlines, the first thing each would naturally
try, the mistakes they are likely to make, what Folio should do, and **what it does today**. Each
scenario is automated against the real core (the screens bridge: the same host, PDFium, Tesseract,
sandboxed Python and exports as the desktop app) in `ui/e2e/scenarios/`, unhappy paths included.
"Today" below is what those runs showed on 2 December 2026, after the fixes listed at the end of
each scenario. Recommendations that were too big for a contained fix are collected, with a
priority, in [Recommendations](#recommendations).

Run them (in `ui/`, after `npm run build` and `cargo build -p folio --example screens_bridge`):

```
node e2e/scenarios/run.mjs              # all of them
node e2e/scenarios/run.mjs 02 13        # some, by number or name
```

Each run starts fresh "computers" (data folders), generates its own files
(`make_fixtures.py`: invented articles, a locked and a damaged PDF, a 300-page PDF, a photographed
page, a CSV, web pages, 200 notes) and writes `scenarios.md` and `scenarios.json` (steps, problems,
known limitations, measured numbers) to `$OUT` (default `/tmp/folio-scenarios`). A run fails when
a scenario stops or finds an unexpected problem (including a performance budget exceeded); known
limitations are reported, not failed. Needs Chrome, `python3` with reportlab and Pillow, and qpdf.

What the runs cannot show: the native dialogs (the bridge saves and opens files where the student
would have picked them), a real language model, Lean, and Windows or macOS file systems. The
Folio Capture browser extension has its own end-to-end run, `ui/e2e/capture/extension.mjs`
(ADR-0056; CI job `capture`), which scenario 6's student would use. Numbers come from a **debug** build on a 2-core Linux machine.

---

## 1. Maya, first year: a 5-page APA essay the night before it is due (`01-night-before-essay`)

**Goal.** An argumentative essay citing one article, exported to Word, tonight.
**Tries first.** Create a project, drop the PDF in, start typing, click Cite, export.
**Likely mistakes.** Skips saving evidence; wants to cite "the article, page 2"; deletes a
paragraph by accident; pastes a sentence from a website; closes the laptop the second she stops
typing; never noticed the assignment asked for MLA.

| Should | Today |
|---|---|
| Cite a source as a whole work, with a page, without first learning evidence | **Fixed.** The Cite dialog lists the project's sources ("the whole work") with an optional page (`12` → "p. 12", `12-14` → "pp. 12–14"); the citation reads "source, p. 2" in the paper, and the check says which steps are still waiting. With no source details yet, the dialog says where to give them instead of a dead end. |
| Undo a mistaken delete | Ctrl+Z brings the paragraph back. |
| Paste from the web without the page's fonts, colours or remote pictures | Words kept; fonts, colours and remote images dropped; the paste is recorded with its origin. |
| Never lose the last words typed when the window closes | **Fixed.** Closing (or hiding) the window saves what autosave was still waiting for; a browser tab asks first. Before: anything typed in the last 1.2 s was lost. |
| Say when the paper's style is not the assignment's | **Fixed.** The citation check opens in the paper's style (it always opened in APA) and says "Your assignment asks for MLA 9, but this paper is set to APA 7". |

## 2. Ji-woo, ESL graduate student: a literature review from many PDFs (`02-esl-literature-review`)

**Goal.** Read and cite 8+ articles; get help with English without being rewritten.
**Tries first.** Drops a whole folder: good PDFs, a publisher's locked PDF, a half-downloaded one,
a Word file someone renamed `.pdf`, a 300 MB scan, a 300-page book.

| Should | Today |
|---|---|
| Name every file that was not imported, and why | **Fixed.** A "Not imported" notice lists each refused file with the core's reason ("larger than 256 MB", "named .pdf but is not a PDF", a type Folio cannot read yet), dismissable. Before: the file silently never appeared. |
| Tell a locked PDF from a damaged one | **Fixed.** "This PDF is locked with a password … save or print an unlocked copy" vs "damaged or incomplete. Download it again". Before: one message for both. The reason now shows under the file in the list too. |
| Read a 300-page PDF quickly and find a phrase in it | 300 text pages read in under a second; search finds the phrase with its page. |
| Flag second-language slips, suggest, never apply | Flags "informations", "researchs", contractions; suggestions only. **Not flagged:** subject–verb agreement ("Many study shows", "feedback help", "learners doesn't") — see R5. |

## 3. Tomás, physics: a lab report with data, Python and an equation (`03-lab-report`)

**Tries first.** Imports `pendulum.csv`. **Mistakes.** An unbalanced brace in LaTeX.

| Should | Today |
|---|---|
| Import the data file he has | **Fixed.** `.csv`, `.tsv` and `.tex` are imported and read as text, every row at its exact place. Before: "Only .txt, .md, … can be imported". |
| Run his Python in the sandbox | Python 3.13 runs with no network; output recorded with the code's hash. |
| Explain a broken equation | "A { has no matching }." |

## 4. Priya, mathematics: a lemma in Lean (`04-lean-seminar`)

| Should | Today |
|---|---|
| Say plainly that Lean is not installed, never download it, record no "checked" proof | "No Lean (lean, through elan) was found on this computer. Install it yourself; Folio never downloads interpreters." Nothing is recorded as run. |

## 5. Amara, literature: close reading of photographed pages (`05-close-reading-ocr`)

| Should | Today |
|---|---|
| Read the photographed page (OCR) and save quotations at their exact place | Tesseract reads the page; three quotations saved with lines and characters. |
| Keep "what the picture shows" apart from "what OCR read" | A quotation is matched against the recognised text. A misread letter becomes part of the "exact" quotation unless the student compares it with the photograph — see R7. |

## 6. Dev, journalism: news pages and a social post, strict isolation (`06-journalism-capture`)

| Should | Today |
|---|---|
| Offline by default; nothing leaves the computer | Strict isolation is on by default; 0 outbound requests; code runs follow it. |
| Read a page's own citation details (title, author, date, canonical address) | Found from the page's citation tags and canonical link. |
| Cite a social post the way APA/MLA want (handle, first words as title) | No social-post kind: a post is a web page — see R6. |
| Capture a page from the browser as it looked | Exercised by `ui/e2e/capture/extension.mjs` (ADR-0056): the real extension in headless Chromium, paired with the real receiver; sealed paginated PDF, visible text with page and region, detected details with URL and retrieval date, the quote as proposed evidence, pictures for Glass Screen, the record; hostile pages and refusals. |

## 7. Sam, linguistics: slang from user-written definitions (`07-slang-contested-sources`)

| Should | Today |
|---|---|
| Treat a crowd-written definition as data about usage, not as fact | The definition is saved as a quotation; Sam's reading of it is an *interpretation* claim, labelled so. |
| Let him mark the source as user-generated or contested | Not possible: only a note or a claim can say so — see R6. |

## 8. Lena, blind, screen reader and keyboard only (`08-screen-reader`)

| Should | Today |
|---|---|
| Start screen, project and paper pass the WCAG A/AA rules (axe, all rules) | **Fixed:** the paper tab list held the "+ New paper", Rename and Archive buttons, which a screen reader announces as broken tabs (axe `aria-required-children`, critical). Now 0 violations on all three screens. |
| After "Start a paper", typing goes into the paper | **Fixed:** a new paper takes the focus. Before: keystrokes went nowhere. |
| Save state announced; every button named | Yes (polite live region; 0 unnamed buttons). |

## 9. Noor, dyslexia: relies on spelling suggestions (`09-dyslexia`)

| Should | Today |
|---|---|
| Suggest the intended word first for phonetic misspellings | 10 of 10 (becuase, definately, thier, wich, enviroment, seperate, recieve, neccessary, goverment, occured). Each issue explains itself; nothing is applied without her. |
| Reading comfort (font, spacing, size) | Belongs to the accessibility-settings workstream; not tested here. |

## 10. Kofi: the laptop crashes mid-session (`10-crash-recovery`)

| Should | Today |
|---|---|
| Say when words are not saved, and offer to try again | "Not saved: Folio could not save." with Try again, the moment the core is gone. |
| Restart quickly with the paper as last saved and the record intact | Restart after `kill -9` in about 0.4 s; record verified intact; saved text there. |
| Keep words typed in the second before a crash | Lost when the whole app dies before autosave's pause — see R1. |
| Resume or explain a half-done import | The interrupted reading is marked "Folio stopped before this finished. Retry it", and the file is read again on start. |
| Restore a backup without touching the live project | Backup now → restore as a second project; the live one untouched. |

## 11. Rosa shares with Dr. Hale, who checks the record (`11-instructor-report`)

| Should | Today |
|---|---|
| One PDF for the instructor | Instructor report saved as one PDF (about 57 KB for a short paper). |
| The instructor opens the project file and verifies the record | Opens on his computer as a new project; record intact; **same fingerprint** as the student's. |
| An honest AI statement | "No AI sessions recorded" from the record. |
| A read-only review mode for the instructor | **Built (ADR-0053, ADR-0055):** "Review a .folio file (read-only)" opens the file itself, verified, without adding it to his projects; closing it removes Folio's copy. The scenario checks the same fingerprint, the refused edit, the banner and that nothing is left behind. |

## 12. Ana moves between a library PC and her Mac (`12-move-computers`)

| Should | Today |
|---|---|
| One sealed file; wrong password changes nothing; everything arrives | Sealed (Argon2id) in about 2 s; wrong password creates nothing; paper, read source and intact record arrive; opening it twice never overwrites. Windows/macOS file systems are not exercised (both "computers" are Linux folders). |

## 13. Elif: a 30,000-word thesis (`13-thesis-performance`)

| Should | Today |
|---|---|
| Typing stays immediate in a 30,000-word paper | Median 17–19 ms from key to the next frame, 95th percentile 20–48 ms, no long tasks. |
| Saves, checks and exports in seconds | See the numbers below. |
| The originality report is for the latest version | **Fixed (bug).** When a paper was saved while its previous check was still running, the older check could finish last and leave the paper's report "out of date" until the next save. The older result no longer replaces the newer one. |

## 14. Marcus: 200 sources (`14-two-hundred-sources`)

| Should | Today |
|---|---|
| Import, open, list and search quickly | 200 notes imported and read in about 5 s; the project opens in under 10 ms (core) and 0.4 s in the window. |
| Find one file among 200 | No filter or sort in the sources list — see R3. |

## 15. Jordan: the assistant with no model, a stopped Ollama, strict isolation (`15-missing-model-strict-mode`)

| Should | Today |
|---|---|
| No model: say so and what to do | "No model is loaded. Load one in Models, or assign Ollama or LM Studio to this role." |
| Ollama assigned but not running: say that, plainly | **Fixed.** "Ollama is not running on this computer. Start Ollama, then ask again. Nothing was sent anywhere else." (and the same words in Models › Test). Before: "could not reach the local model server: Connection refused (os error 111)". |
| The AI statement must not count a failed request as use of a model | **Fixed.** A request that got no answer is no longer counted as an "exchange with a model"; the statement says "Sessions: 1 (1 in which no model answered, for example because it was not running)". Before: "Sessions: 1, Exchanges with a model: 1". |
| A model on another computer cannot be configured | Refused ("The model roles were not understood"): only a port on 127.0.0.1 can be given. |
| Online lookups refused in strict mode | Folio makes no online lookups at all; `network.status` reports 0 outbound requests. |

---

## 22. Ama, new to Folio: the guide and the tours (`22-guide-and-tour`)

**Goal.** Learn the window without guessing, in her own language. **Tries first.** F1, the ⓘ
beside the record, Help › Tour.

| Should | Today |
|---|---|
| Open a guide that works offline and find a section by searching | F1 opens the guide; "fingerprint compare" finds the section and Enter opens it with the focus on its heading; every picture has alt text and loads from the build (ADR-0066). |
| Follow an ⓘ to the right place | The status bar's ⓘ › "Read more in the guide" opens the record's section. |
| Take each tour while she keeps writing | All seven chapters run; every step lights its real control (only the start page's project list is passed over on a project window); text typed between steps goes into the paper; Esc pauses and Help › Tour › Resume picks it up; the spotlight does not animate. |
| Read the guide in Spanish | Start here and The window are in Spanish; other chapters are in English with a notice. axe finds nothing on the guide, a tour step or the Spanish guide. |

## Measured numbers

Debug build, 2-core Linux VM, Chrome; one run (see `$OUT/scenarios.md` for the latest). Release
builds are several times faster in the core.

| Measure | Value | Budget (test fails above) |
|---|---|---|
| Typing latency, 30,000-word paper, median (key → next frame) | 17–19 ms | 100 ms |
| Typing latency, 95th percentile | 20–48 ms | — |
| Long tasks (>50 ms) while typing | 0 | — |
| Open the 30,000-word paper in the editor | 0.35–0.66 s | 20 s |
| First save, 30,000 words (core) | 0.19–0.21 s | 15 s |
| Save after a one-paragraph edit (core) | 0.17–0.24 s | 5 s |
| Autosave after typing (1.2 s pause + save), 30,000 words | 1.8 s | 15 s |
| Writing check, fast pass, whole thesis (274 passages) | 1.1–1.4 s | 10 s |
| Writing check again, nothing changed (cache) | 20–30 ms | — |
| Writing check, deep pass, whole thesis | 4.2–4.9 s | 60 s |
| Originality check of the 30,000-word thesis (no sources in that project), as its report times it | 0.66 s | 30 s |
| Citation check, whole project | 85–96 ms | — |
| Export DOCX / PDF, 30,000 words | 0.05 s / 1.1–1.7 s | PDF 60 s |
| Import 8 good + 4 bad files at once | 0.6–0.8 s | — |
| Import and read a 300-page PDF | 0.3–0.8 s | 60 s |
| Search 300 pages | 3 ms | — |
| Import 200 Markdown notes | 5.4 s | 300 s |
| Open a project with 200 sources (core / window) | 7–15 ms / 0.3–0.4 s | 3 s / 10 s |
| OCR one photographed page | 0.8–1.6 s | — |
| Restart after kill -9 | 0.4–0.6 s | — |
| Seal / open a project file with a password | 2.2–3.1 s / 2.1–2.9 s | — |

## Release build (2 December 2026, ADR-0055)

The bridge built once with `cargo build --release -p folio --example screens_bridge` (11 min on
the 2-core VM; the release folder was deleted afterwards), the UI from `npm run build`, scenarios
11, 13 and 14 run against it (`BRIDGE=… node e2e/scenarios/run.mjs 11 13 14`), Chrome, same VM
with other builds running beside it. One run each; 0 problems.

| Measure | Release | Debug (above) |
|---|---|---|
| Cold start: process start → core ready (port open) | 205–209 ms | — |
| Cold start: process start → window shows Folio (empty data folder) | 0.51–0.60 s | — |
| Open a project with 200 sources (core) | 15 ms | 7–15 ms |
| Open that project in the window until 200 sources are listed | 0.29 s | 0.3–0.4 s |
| List / search 200 sources | 2.7 ms / 3.5 ms | — / 3 ms |
| Filter 200 sources to one by name (window) | 116 ms | — |
| Import 200 Markdown notes | 4.2 s | 5.4 s |
| Open the 30,000-word paper in the editor | 0.49–0.60 s | 0.35–0.66 s |
| First save, 30,000 words (core) | 25 ms | 0.19–0.21 s |
| Save after a one-paragraph edit (core) | 18 ms | 0.17–0.24 s |
| Read the paper back (`document.get`) | 5.8 ms | — |
| Autosave after typing (1.2 s pause + save), 30,000 words | 1.30 s | 1.8 s |
| Typing latency, median / 95th percentile (with live pagination on) | 17 ms / 40 ms | 17–19 ms / 20–48 ms |
| Writing check, fast pass / again (cache) / deep pass, whole thesis | 0.93 s / 9 ms / 3.0 s | 1.1–1.4 s / 20–30 ms / 4.2–4.9 s |
| Originality check of the latest save (report's own timing) | 77 ms | 0.66 s |
| Citation check, whole project | 19 ms | 85–96 ms |
| Export DOCX / PDF, 30,000 words | 14 ms / 0.18 s | 0.05 s / 1.1–1.7 s |
| Instructor report (short paper) | 56.5 KB | 57 KB |

The first release run measured typing at 32 ms median: the live page boundaries were recomputed
on every keystroke. They are now worked out only when new pages arrive or blocks are added or
removed, and mapped through ordinary typing; the rerun gave 17 ms (one task over 50 ms, 68 ms,
while typing).

## Fixes made from these scenarios

1. **Whole-work citations** (Paper › Cite): sources listed with an optional page; a clear next step when nothing can be cited yet.
2. **Closing never loses the last words**: autosavers register with `closeGuard.ts`; hiding the window saves at once; the desktop window closes after saving (once more if a save failed); a browser tab asks first. Adds `core:window:allow-destroy` to the window's capability.
3. **Citation check opens in the paper's style** and warns when the assignment asks for another.
4. **Files not imported are listed with reasons** (`ImportProblems.tsx`); a failed reading's reason shows under the file.
5. **Locked vs damaged PDFs** named apart, with what to do (extractor).
6. **CSV, TSV and LaTeX files** import as text (were refused).
7. **Paper tabs**: only tabs in the tab list (axe critical violation gone); **a new paper takes the focus**.
8. **Originality report race**: an older check finishing last no longer replaces a newer report.
9. **AI statement**: failed requests are not exchanges; sessions with no answer are named.
10. **"Model not running" in plain words**, with what to do, in answers and in Models › Test.

Tests: `ui/src/app/scenarios.test.tsx` (9), `crates/extractor/tests/pdf.rs` (locked vs damaged),
`crates/domain/tests/detection.rs` (CSV/TSV/TeX types), `crates/domain/src/originality/mod.rs`
(older check finishing last), `crates/domain/tests/assistant.rs` (unanswered sessions and
requests), `app/src/host/assist.rs` (failure words), and the scenarios themselves.

## Recommendations

**Status (ADR-0053):** R1, R2, R3, R4, R6, R7, R8 and R9 are built and their scenarios now prove
them (10, 01, 14, 11, 06/07, 05, CI job, the empty state); R5 belongs to the grammar workstream.
**ADR-0055:** R4 now reviews a `.folio` file without bringing it in; R7 shows the exact line OCR
read a quotation from (Tesseract's word boxes), the whole picture on request.

Priority: **P1** a student can lose work or be misrepresented; **P2** a common dead end or a lot
of friction; **P3** polish.

- **R1 (P1) A local draft journal for crashes.** When the whole app dies, words typed since the
  last save (up to 1.2 s, longer while a save is failing) are lost. Keep unsaved editor steps in a
  small local journal (in the project folder, written by the core on a short timer or by the
  window) and offer "Recover 12 words typed before Folio closed" on the next open, recorded as
  recovered. (Scenario 10.)
- **R2 (P2) Cite a file before it has details.** A just-imported PDF cannot be cited until the
  student opens Source details and saves them, even when Folio has already found the title and
  author in the file. Offer, in the Cite dialog, "Use the details found in the file" for files
  without a source, creating the source as from the file and unverified (as Source details does).
  (Scenario 1.)
- **R3 (P2) Find a source among many.** Add a filter box and sort (name, date added, kind,
  "not read") to the sources list once a project has more than ~15 files. (Scenario 14.)
- **R4 (P2) Instructor review mode.** Open a student's `.folio` read-only, with the report, the
  record check and the fingerprint at the top, so the instructor cannot change it by accident and
  their own reading is not mixed into the student's record. (Scenario 11.)
- **R5 (P2) Grammar for second-language writers.** Subject–verb agreement ("Many study shows",
  "feedback help", "learners doesn't") and fixed expressions ("In other hand") were not flagged.
  For the grammar workstream; the scenario lists the sentences. (Scenario 2.)
- **R6 (P2) Source kinds for social posts and user-generated sources.** APA 7 and MLA 9 cite
  posts with the handle and the first words as title; add a "social media post" kind, and a
  "user-generated / contested" mark on any source that reports and exports show (so a
  crowd-written dictionary is never presented as an authority). (Scenarios 6, 7.)
- **R7 (P3) OCR quotations checked against the picture.** When a quotation comes from OCR text,
  show the crop of the photograph beside it on saving and mark it "read by OCR — checked by you"
  only after the student confirms. (Scenario 5.)
- **R8 (P3) Run the scenarios in CI** on Linux next to the journey, and on Windows/macOS once the
  bridge builds there; keep the performance budgets as regression tests with release-build
  numbers.
- **R9 (P3) "No files yet" and the import dialog** now list every importable type; keep the two
  lists generated from `assets::media_type_for` so they cannot drift again.
