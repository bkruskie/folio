# ADR-0056: Knowledge development — concepts where they were met, connections, the knowledge map and the learning review

Status: accepted (built). Extends ADR-0028 §4 (learning record), ADR-0036 (maps) and ADR-0041
(assistant Learning mode).

## Context

The spec (§11) asks Folio to help students understand what they learn: concepts encountered,
definitions learned, questions raised, misconceptions corrected, connections between sources,
conclusions and remaining uncertainties, a learning review ("What have I learned so far?" …)
that is a learning aid and not an assessment, and the student's own reflections. §12 asks for a
knowledge map. ADR-0028 kept concepts with earlier definitions, questions and misconceptions, but
a concept had no place it was met, no links, no Reference entry; there were no uncertainties, no
connections between sources and no review. ADR-0036 left the knowledge map for later.

## Decision

1. **Concepts are marked where they were met.** `learning.concept.add` takes an optional
   `origin`: characters of a source's text (checked by the core: inside one segment, at most 200
   characters; the page comes from the file, not the window) or a passage of the paper (the
   segment must be in the saved paper). The window remembers the last selection in a source page
   (`.fo-page[data-asset-id]`, characters from each passage's `data-start`) or the paper
   (`[data-segment-id]`), so "Mark as a concept" works from the command palette, the Learning
   panel, a recurring word, or the Reference panel (which also offers its dictionary entry as the
   concept's `reference`, a `CiteEntry`). The origin is kept as first marked; an update cannot move
   it. Definitions stay the student's own words; every earlier one is kept (ADR-0028).
2. **A revised definition can be a corrected misconception.** `learning.concept.update` with
   `corrects_misconception` (and an optional `why_changed`) records a `misconception` learning
   entry linked to the concept: before = the earlier definition, now = the new one and the note.
   It is refused when the definition did not change.
3. **Links from concepts and questions** (`learning_links`, project migration 31, ids `rel_…`):
   `defines` (only an accepted evidence passage cut from a file: a definition from a source),
   `related` (concept ↔ claim, source, evidence, concept) and `about` (question ↔ concept, claim,
   source, evidence). Targets must exist; no duplicates; a concept is never "about". Links are never
   deleted or edited (triggers); `learning.link.remove` keeps them with the student's reason.
   Questions gain a kind, `question` or `uncertainty` (`learning.uncertainty_added`).
4. **Connections are computed and explained** (`domain::knowledge::connections`, read-only,
   query `learning.connections`), each `observed` with the rule in words:
   recurring terms (TF-IDF over the project's extracted source texts, on this computer: words and
   two-word phrases within one clause, stop words left out; a term in at least two sources, not in
   every one of four or more, at least three occurrences in all; ranked by summed TF-IDF weighted by
   ln(1 + occurrences); top 24, each with per-source counts and its first character so the source
   opens at the word; up to 2 M characters per source, said when cut); co-citation (sources whose
   accepted evidence supports or grounds the same claim, and sources cited together in one citation
   of the paper); shared concepts (a concept linked to two or more sources, directly or through
   evidence); disagreements (every accepted challenge in the claims, with the sources each side
   rests on, "no source yet" when none). Order: disagreements, suggestions waiting, co-citation,
   shared concepts, accepted suggestions, recurring terms.
5. **The assistant may suggest a connection**, through the existing suggestion flow: the student
   asks for a statement of a recorded answer to become one (`assistant.propose_connections`, a
   session action like `assistant.review_comments`); Folio runs `learning.connection.propose` as
   the assistant of that open session, which reads the statement, its label and the files of the
   passages it cites from the record (the assistant supplies only which statement; one with no
   cited passage is refused; once per statement). It is `suggested`, drawn dashed and counted for
   nothing until the student accepts (`learning.connection.decide`; then `declared`); rejected ones
   are not shown. The AI statement counts them under what the assistant did.
6. **Knowledge map** (`maps.knowledge`, fifth Maps tab): concepts, the student's definition
   (`<cpt>#definition`), source passages that define a concept, sources, claims and questions;
   edges `defines`, `related`, `about`, `mentions` (the concept's term counted by Folio in a source's
   text as whole words, ignoring case; `count` thickens the line), `taken_from`, `connected`
   (accepted or suggested). Only columns with something in them are drawn; same SVG, keyboard model
   and wording rules as ADR-0036; concepts and questions open in Learning.
7. **Learning review** (`domain::knowledge::review`, query `learning.review`, a tab in Project
   insights): the spec's questions, each with a summary of counts, the rule used, and a list of the
   records that open them — learned (misconceptions corrected, questions answered, the latest
   position), concepts explained in the student's own words (Folio says it cannot tell whether
   anyone understands), conclusions (argument, inference, synthesis, interpretation) with the
   claims' computed standing, assumptions not yet examined (no accepted supporting, grounding or
   challenging link), arguments developed independently (claims the student declared as their own
   argument whose words — normalised — match no assistant answer or suggestion on record; matches
   are listed apart, deleted sessions are said to be uncomparable; never style-based), open
   questions and uncertainties, and what to study further (sources never opened in Folio or set
   aside, concepts with no source, claims with gaps). Never a score or a grade. Reflections are
   written there. **Sharing is the student's choice**: `learning.review.share {include}` (audited,
   off by default) adds the review and the reflections to the provenance report and therefore the
   instructor PDF.
8. **Discuss with the assistant** puts a question in the assistant's box (Learning mode for a
   concept, Reasoning for a connection) and opens the panel; nothing is sent until the student asks.

## Consequences

- Project migration 31 (`learning_knowledge`); no new record kinds (links reuse `rel`,
  suggestions `rfl`). New contracts in `csm::knowledge`; `MapNodeKind`, `MapRelation` and `MapFlag`
  gained variants.
- The term counts read every source's text on each query; fine for hundreds of files, to be cached
  per file digest if projects grow larger.
- Not yet: concept origins drawn as marks in the source viewer and paper, editing links from the
  map, linking learning entries to sources.
