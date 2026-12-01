# ADR-0036: Research maps are views of stored records, laid out by Folio

Status: accepted (built, first slice).

## Context

Phase 5 asks for research visualizations: an evidence map, an argument map, a source map and a
contribution timeline. They are optional, must never replace the editor, and every node must lead
back to what it stands for (source, passage, claim, section). The risk is a picture that looks
like knowledge but is not in the record: an inferred link, a guessed origin, a suggestion drawn
as fact.

## Decision

1. **The core builds the maps; nothing new is stored.** `domain::maps` reads claims (with their
   computed standing), claim links, evidence, sources, files, `documents.body`, `segment_history`,
   `ai_sessions`, milestones and work sessions, and returns `MapGraph` / `MapTimeline`
   (`csm::maps`, ts-rs). No migration, no command, no event: reading a map changes nothing.
   Host queries: `maps.evidence`, `maps.argument`, `maps.sources`, `maps.timeline {writing_limit?}`.
2. **Every node is a record and carries its id**, so the window can open it. Sources are drawn as
   their registry entry when one exists for the file, otherwise as the file ("no source details
   yet"). Sections are the paper's top-level headings (id = the heading's `seg_…`); text before the
   first heading is one section `<doc>#start`.
3. **Every edge carries its basis.** Accepted claim links are declared; proposed ones are
   suggested and stay so until the student accepts (rejected links are not drawn). Evidence →
   source is observed when the words were cut from the file by position. A section cites a source
   directly or through cited evidence (observed: it is in the paper) or through a cited claim's
   accepted evidence (declared: it rests on the student's links). Edges run from the thing that
   bears on a claim to the claim, as `ClaimRelation` documents ("the evidence or claim supports
   this claim").
4. **Standing is not recomputed differently.** Contested, unanswered challenge, tentative and gaps
   come from `claims::standing`; an edge is `unanswered` by the same rule (answered when another
   claim challenges the challenger).
5. **The timeline never guesses an origin.** Writing changes keep every origin the window declared;
   none is "origin not reported". The newest `writing_limit` changes are drawn (default 3,000); the
   counts by origin cover all of them and a note says how many were left out.
6. **Layout is the window's, and deterministic.** A small columnar layout (`ui/src/app/mapLayout.ts`,
   no dependency): fixed columns keep the core's order, others are ordered by one barycentre sweep.
   SVG, one tab stop per map with arrow keys inside, Enter opens, accessible names in words,
   suggested lines and nodes dashed (never colour alone), colours checked at 4.5:1.

## Consequences

- The maps can be trusted as far as the record can; they add no claims of their own.
- Opening a section scrolls the open paper to the segment; choosing which paper to show is left to
  the editor (the Paper component has no "open document X" entry yet).
- Not yet: a knowledge map (concepts), editing links from the map, export of a map as an image.
