# ADR-0023: One research store per project, and nothing invented

Status: accepted (built). Replaces Blueprint's ADR-0023/0024 (Brains and the Cortex), which Folio
does not use.

## Context

Blueprint keeps knowledge in Brains that sit apart from projects and can be shared. Folio is for
one paper at a time: the owner asked for a store "more suited for Folio", where each project
holds its own sources, evidence and record and nothing mixes between projects.

## Decision

1. **One database per project** holds the paper's sources, evidence, imported files' text, search
   index and the record (audit log). The app database keeps only the project registry, tasks,
   settings and models. (Packaging a project as one encrypted `.folio` file is the next step.)
2. **Sources** (`research` module, `sources` table) keep bibliographic fields and, per field,
   where the value came from: `file`, `fetched`, `typed` or `assistant`, and whether the student
   verified it. Missing fields stay missing and are listed by what a citation of that kind needs.
   DOIs and ISBNs are checked (ISBN check digits), dates take `YYYY`, `YYYY-MM` or `YYYY-MM-DD`.
   Values read from a file or fetched online can only be recorded by Folio itself
   (`source.detected`, System actor), fill only empty fields, and never overwrite typed values.
   Changing a value makes it typed and unverified again. Only the student verifies.
3. **Evidence** is taken from the stored text, never typed:
   - `evidence.capture` (student) gives character positions; the core cuts the words from the
     stored text and records page, lines and characters. A passage may not span pages.
   - `evidence.propose` (assistant only) gives words; the core searches for them itself, word for
     word (whitespace aside). Not found means `not_found`, no place, and it can never be accepted
     as a quotation (also enforced by a CHECK constraint).
   - `evidence.decide` (student only) accepts or rejects; rejecting needs a reason, kept forever.
   - The words, place and author of evidence cannot be changed or deleted (database triggers).
4. **Actors:** `user` (the student), `system` (Folio), `assistant` (one recorded AI session).
   The assistant is granted proposals only.

## Consequences

- A paper's citations can always point at the exact place in the original.
- The quote check is the same rule Blueprint used (ADR-0020), applied to Folio's records.
- Claims, citations in the paper, concepts and questions are the next tables in this store.
