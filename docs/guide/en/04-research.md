# Research {#research}

Folio keeps every source exactly as you brought it in, reads its text, and lets you save the
exact passages you rely on. Claims say what your evidence supports; maps show how it all connects.

## Importing sources {#importing}

![Research tab with the Import menu open.](img/start-import.webp)

**Research › Import** (or **Ctrl+O**, or drag files onto the window) brings in:

- PDF (with a text layer, or scanned and read by OCR), Word (.docx, .doc), OpenDocument (.odt),
  Rich Text (.rtf), slides, spreadsheets, CSV, Markdown, plain text, LaTeX and JSON;
- pictures and photographs of pages (read by OCR);
- saved web pages, and pages captured from your browser with Folio Capture;
- reference files: BibTeX and RIS.

Every file is stored exactly as it was, with its fingerprint. A file that cannot be imported is
listed with the reason: too large, locked with a password, damaged, or named .pdf but not a PDF.

### Folio Capture {#capture}

Folio Capture is a browser extension that sends a page, a selection or a snip to Folio on this
computer only. Turn it on in **File › Options › General › Folio Capture**, then pair the extension with the
six-digit code Folio shows. The page arrives as a sealed PDF with its address, title and the date
you captured it; a selection arrives as proposed evidence for you to accept.

## Sources {#sources}

Sources are the files you read and cite, each kept exactly as you brought it in. You see them in
two places: the **Source Manager**, for looking after all of them at once, and the **sources
panel** (**View › Sources panel**), a slim list beside the page for picking one to read.

![The sources panel: every file with its state, filters and details.](img/research-sources.webp)

### The Source Manager {#source-manager}

![The Source Manager: every source with its checks, and the chosen one's actions beside it.](img/research-manager.webp)

**Research › Sources** (also References › Manage sources) opens the Source Manager: a table of every
source with its year, its six citation checks, where it is used and when you last read it. Sort by
any column, filter by words, by kind or by what needs doing (details to check, not cited, possible
duplicates, cautions). The arrow keys move through the table; **Enter** uses a cell's control.

Beside the table, the chosen source has its actions (Read, Edit details, Cite at the caret, Merge
with…), its six steps in words, every place in your paper that uses it, and its **reading
summary**: times opened, pages viewed, highlights, notes and evidence, from the record. Time with a
source open is never counted as reading.

You can check the details of several sources at once (Folio lists each unchecked value; you tick
what you have checked), and export the sources as BibTeX, RIS, CSL-JSON or a formatted list.

### Possible duplicates {#duplicates}

The Source Manager offers sources that look like the same work: the same DOI, the same ISBN, or
the same title by the same first author and year. Folio never merges by itself. **Merge with…**
lets you choose which source to keep and which missing details to take from the other; evidence
and citations move to the kept source, the paper gets a new version, and the merged one stays in
the record.

### Source details {#source-details}

**Research › Source details** shows the details a citation needs: authors, title, date,
publisher or journal, DOI, ISBN, pages and address. Folio fills in what it can detect from the
file and says where each value came from (**From the file**, **Typed by you**, **Suggested by the assistant**). A missing or
uncertain value is shown as missing, never invented. Check each value against the original and choose **Verify**; a value you change is marked not verified until you check it.

## Reading a source {#reading}

![A source open beside the paper, with saved evidence in the side panel.](img/research-reader.webp)

**Research › Read source** opens the source in the middle with the evidence panel beside it. Use
the page buttons, search inside the source, and zoom. **View › Split** shows the paper and the
source side by side.

### Highlighting {#highlighting}

Select words in a source. The bar that appears saves them as evidence or highlights them. Click a
highlight to change its colour, add a note, turn it into evidence, or remove it (removing keeps the
fact that it existed in the record).

### Highlight meanings {#highlight-meanings}

Each of the five colours means something, and the swatches are named by meaning: **key point**
(gold), **agree** (sage), **disagree** (rose), **question** (sky) and **definition** (lilac). Rename
any of them for this project from the Source Manager; an empty name goes back to the default. The
reading summary counts highlights by meaning.

### OCR {#ocr}

A scanned page or a photograph has no text of its own, so Folio reads it with OCR (Tesseract, on
this computer). OCR text is less certain than a text layer, so evidence taken from it says **OCR**
and asks you to compare it with the picture before you rely on it word for word.

### Glass Screen {#glass-screen}

For pictures, charts and PDF pages, **Glass Screen** lets you drag over a region and save it as
figure evidence. Each figure keeps three layers apart: what Folio read from its pixels
(**observed**), your own description (**declared**), and what a vision model says
(**suggested**, never a fact). Only a number Folio read in the figure, and you confirmed, can back
a statistic.

## Evidence {#evidence}

Evidence is a passage you rely on, saved with its exact place: page, lines and characters. Kinds:
**Quote**, **Paraphrase**, **Statistic**, **Figure**, and **Your observation** (your own words,
not from a source). A quote is checked word for word against the source; the panel says **Found
word for word** or **Not in the source**.

Evidence the assistant or Folio Capture proposes waits for you: it counts for nothing until you
accept it.

## Claims {#claims}

![The claims panel with a claim and its evidence.](img/research-claims.webp)

A claim is a statement your paper makes. Choose **Research › Claims**, type it, pick its kind
(quotation, paraphrase, finding, interpretation, synthesis, argument, hypothesis and others) and
link the evidence behind it. Folio shows each claim's standing: supported, contested, tentative,
or with gaps. Claims can support, challenge, qualify or rest on each other.

## Maps {#maps}

![The argument map.](img/research-maps.webp)

**Research › Maps** draws your project five ways: the **argument map** (claims and how they relate),
the **evidence map** (which sources support which claims), the **source map** (sources and the
paper's sections), the **knowledge map** (concepts and connections) and the **contribution
timeline**. Click anything on a map to go to it. Drag between two items to draw a link (you
choose what kind).

### Insights {#insights}

**Research › Insights** shows the project as numbers and lists, all read from the record: sources
read, evidence saved, work sessions, the timeline, AI use and learning. Nothing is estimated.

## Learning {#learning}

Mark a word or phrase as a **Concept** when you meet it (**Research › Concept**, or select it in a
source). Add your own definition when you are ready; earlier definitions are kept, so you can see
how your understanding changed. **Question** records something you are unsure about.
**Show concepts** underlines marked concepts in the paper.

### Learning review {#learning-review}

**Research › Learning review** asks what you have learned so far: concepts met and defined,
questions still open, connections between sources, and your own reflections. It is a learning aid,
never a grade.

## Reference: dictionary, thesaurus, encyclopedia {#reference}

**Research › Reference** looks a word up in the dictionary and thesaurus, and in an offline
encyclopedia if you installed one (a ZIM file). **Synonyms** offers words for the selected one.
Nothing is looked up online.

## Search everything {#search}

![Search everything: results grouped by kind.](img/research-search.webp)

**Home › Search** (**Ctrl+Shift+E**) searches the paper and its earlier versions, notes,
highlights, evidence, claims, comments, concepts, source text and details, captures and
assistant conversations at once. Put a phrase in "quotes" to match it exactly. Results are grouped
by kind; ↑ and ↓ move through them and **Enter** opens one exactly where it was found.
