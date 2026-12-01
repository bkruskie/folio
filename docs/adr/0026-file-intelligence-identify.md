# ADR-0026: File Intelligence starts with Identify, and identification only reads bytes

Status: accepted for the first slice (built). Part of the Studios plan (S1 foundation); the gated
capabilities in that plan (running code, network access) are untouched and still need the owner's
explicit decision and their own ADRs.

## Context

The owner's specification puts a shared File Intelligence under every studio: for any file, say
what it is and what Folio can do with it, at seven capability levels (Identify, Read,
Interpret, Analyze, Transform, Create, Modify), with every statement graded Confirmed, Derived,
Inferred or Unknown. "Folio owns the intelligence": this must work with no model loaded.

## Decision

1. **One registry** (`domain::fileintel::FORMATS`) lists the formats Folio recognizes, their
   signatures, and the highest capability level Folio reaches for each **today**. A level is
   listed only where a test in the repository proves it. Today: Identify for every format in the
   registry; Read (text extraction, search, quoting) for plain text, Markdown and PDF, which is
   what import already does. Nothing above Read is claimed for any format.
2. **Identification only reads bytes.** `identify` is a pure function of the name, the size and
   the first 64 KiB; `identify_path` reads the file once to hash it. Nothing is opened, unpacked,
   decompressed, parsed as a container, followed or run. A ZIP that the name calls `.docx` is
   reported as a ZIP that "probably holds a Word document" (Inferred), because the archive was not
   opened. Deeper reading (Interpret and up) will run in the sandbox, per the Studios plan.
3. **Four grades, on every fact** (`EvidenceGrade`, `FileFact`): Confirmed = read from the file's
   bytes at a stated place; Derived = computed by a stated method; Inferred = suggested by
   something that can be wrong (the name, a weak pattern); Unknown = said, never filled in. Each
   fact carries its basis in words. The interface shows the grade as a lamp **and** a word.
4. **The bytes decide.** When the name and the bytes disagree, the report says so as a warning and
   the format is what the bytes say. Bytes shared by two formats (CA FE BA BE) are reported as
   ambiguous rather than guessed.
5. **Where it is reached.** `file.identify { asset_id }` for a source already in the open Brain,
   and `identify_file_dialog` for any file the user picks in the system's open dialog. The window
   never supplies or learns a path. A picked file is not imported.
6. **Ownership.** File Intelligence writes nothing. It is a read model over files.

## Consequences

- The Intake Bay (in Workspace) works with no project open and no model loaded.
- The evidence grades now exist as a contract other studios can reuse; they sit beside the
  knowledge classes and do not replace them.
- Import still accepts only text, Markdown and PDF. Identification does not widen import.

## Not in this slice

A tray of several files, dropping files onto the tray, identifying files that import refused,
looking inside containers, "Ask about it" (a model with read-only tools), a hex view, comparison.
Where the Intake Bay lives in the rail (its own environment or inside Workspace) is an owner
decision recorded in the Studios document; today it sits at the foot of Workspace.
