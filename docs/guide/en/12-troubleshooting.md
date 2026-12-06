# Troubleshooting {#troubleshooting}

## Opening Folio the first time {#trouble-unsigned}

Folio is free, and its downloads are not signed with a paid certificate, so your system warns the
first time you open it. The warning is about the missing signature, not about anything Folio does.
Check the file first (below), then:

- **Windows**: SmartScreen says "Windows protected your PC". Choose **More info**, then **Run
  anyway**.
- **macOS**: drag Folio to Applications, then right-click (Control-click) it and choose **Open**,
  and **Open** again. Or try to open it once, then choose **Open Anyway** in **System Settings ›
  Privacy & Security**. In Terminal, `xattr -dr com.apple.quarantine /Applications/Folio.app`
  does the same.
- **Linux**: make the AppImage executable (`chmod +x Folio_*.AppImage`, or tick "Allow executing
  file as program" in its properties), then open it.

### Check the download {#trouble-checksum}

Each release also has a file named `SHA256SUMS`: one line per download, with its SHA-256
fingerprint and its name. Save it in the same folder as your download, then:

- Linux: `sha256sum -c SHA256SUMS --ignore-missing`
- macOS (Terminal): `shasum -a 256 -c SHA256SUMS --ignore-missing`
- Windows (PowerShell): `Get-FileHash` followed by the file's name, then compare the hash with
  that file's line in `SHA256SUMS` (PowerShell shows it in capital letters; it is the same).

**OK**, or the same hash, means the file is exactly the one the build published. If not, download
it again and do not open it.

## A file was not imported {#trouble-import}

Folio lists each file it could not import, with the reason:

- **Locked with a password**: save or print an unlocked copy, then import that.
- **Damaged or incomplete**: download it again.
- **Named .pdf but is not a PDF**: it is probably a Word file or a web page; rename it or open it in
  the program that made it and save as PDF.
- **Larger than 256 MB**: split it, or import the chapters you need.
- **A type Folio cannot read yet**: save it as PDF or Word.

## A scanned page has no text {#trouble-ocr}

Folio reads scanned pages and photographs with OCR on this computer. If a page still shows no
text, the picture may be too small or blurred: scan at 300 dpi or photograph it in good light.
Compare OCR text with the picture before you quote it.

## "Not saved" {#trouble-saving}

If Folio cannot save, the status bar says **Not saved** with **Try again**. Your words stay on the
page. Check that the disk is not full and that the project's folder is still there (a removed USB
drive, for example). If Folio closed unexpectedly, it reopens with the paper as last saved and the
record intact.

## The assistant does not answer {#trouble-assistant}

![Models: each model's state and a test.](img/assistant-models.webp)

Open **Models** in the assistant panel. It says whether a model is set up, whether it is running
and what went wrong. Common causes: no model file chosen, a model too large for this computer's
memory, or Ollama or LM Studio not running. **Test** checks the connection. Everything else in Folio
works without a model.

## Folio Capture does not connect {#trouble-capture}

In **File › Options › Folio Capture**, check that Capture is on. If the panel says the port is
taken, another program is using Folio's address; close it and try again (no pairing code is shown
until Folio holds the port). Pair again if you reinstalled the extension.

## The record says "altered" {#trouble-record}

If the shield shows the record was altered at an event, something changed the project's files
outside Folio (a restore from an old backup over a newer copy, a sync program, or an edit). Folio
shows where the chain breaks. Restore the project from a backup (**File › Files and backups**) or
keep it as it is and explain; Folio does not hide it.

## The window is too small or text too large {#trouble-display}

**File › Options › Accessibility** sets the interface text size (90–200%), the page size on screen,
contrast, a reading font (Atkinson Hyperlegible), underlined links and larger targets. The ribbon
shrinks to fit narrow windows; **Ctrl+F1** folds it.

## The interface language {#trouble-language}

**File › Options › Accessibility › Interface language** chooses English or Spanish, or follows the
system. The paper's own language (for spelling) is separate: **Review › Language**.

## Getting help {#trouble-help}

- **F1** opens this guide; type in its search box.
- **Ctrl+K** finds any action by name.
- **Help › Tour** shows the window one part at a time.
