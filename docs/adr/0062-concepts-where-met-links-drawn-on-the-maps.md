# ADR-0062: Where concepts were met, links drawn on the maps, and the review of both

Status: accepted (built). Finishes what ADR-0057 left ("Not yet: concept origins drawn as marks in
the source viewer and paper, editing links from the map") and ADR-0036 §Consequences ("editing
links from the map").

## Context

ADR-0057 kept where a concept was marked (a source passage or a passage of the paper), but the
window showed it only in the Learning panel; a term first heard in a lecture, read in an answer of
the assistant or thought of by the student had no place at all. Marking needed a definition at
once, so "mark it now, define it later" was not possible. The maps drew links but the student could
not draw, relabel or remove one there, links between concepts had no type ("is a kind of",
"causes"…), the map did not say who drew a link, and the assistant could not suggest a link
between two concepts. The learning review had no answer to "which concepts did I use in my paper,
and where did I meet them?" or "which links did I draw myself?".

## Decision

1. **Where a concept was met** (`ConceptOrigin`): a source passage, a passage of the saved paper,
   **an answer of the assistant** (`assistant {session_id, message_id}`: the answer must be on
   record, in that session, and contain the term as whole words, ignoring case), **a lecture**
   (`lecture {note}`, the student's words) or **the student's own idea** (`own_idea {note?}`).
   `ConceptOrigin::basis()`: the first three are `observed` (Folio checked the words are in a stored
   record), the last two `declared`. `ConceptView` gains `origin_basis`, `origin_words` ("page 1 of
   article.txt", "an explanation from the assistant (model)", "a lecture: Week 3") and
   `origin_excerpt` (the marked words, or the sentence of the paper or answer holding the term),
   read from the record on each view, never stored twice.
2. **Marking in one step.** `learning.concept.add` accepts an empty definition: the term and where
   it was met are kept now, the student's words come later. An empty definition is never counted as
   explained (review §2 says "N still to define"; the knowledge map draws no definition node); the
   first definition written later is not a revision (no earlier definition is kept), and a
   corrected misconception needs an earlier and a new definition. The window marks in one step from
   the source viewer's selection bar ("Mark as a concept"), the paper's toolbar, Ctrl/⌘+Shift+K
   anywhere (source, paper, or an answer of the assistant: `[data-ai-message][data-ai-session]`),
   and the command palette; the concept dialog asks where it was met (the selection, a lecture, my
   own idea, or not said).
3. **Shown where they were met.** The source viewer draws a small mark in the margin of the passage
   holding a concept's first character: an empty button (no text, so selection and character
   counting in the passage are unchanged) named "Concept “X”: you first met it here", opening the
   concept. The paper has an optional **concept layer** (toolbar "Concepts", palette, a setting of
   this window only): every concept's term is underlined where it occurs (whole words, ignoring
   case, the longest term first; the same rule as the core's counts) as ProseMirror **decorations
   only** — the document, its saved body, its history and every export are untouched (tested:
   `getJSON()` is identical with the layer on and off). Hover shows the term, the student's
   definition (or "not defined yet") and where it was met; the caret inside a term shows the same
   in a polite status line with "Open the concept", for keyboard and screen-reader users.
4. **Typed links between concepts** (`ConceptRelation`: related to, is a kind of, is part of, is an
   example of, causes, depends on, contrasts with), project migration 34 (`learning_map_links`):
   `learning_links` gains `relation`, `state` (`proposed | accepted | rejected`, default accepted),
   `suggested_by`, `message_id`, `replaces`, `decided_at`, `decided_note`. A relation is only for a
   concept-to-concept `related` link; one pair is linked once, either way round. Triggers keep the
   relation, author and replacement fixed and let a suggestion be decided once.
   - `learning.link.relabel` (student; target: the link): links are never edited; the old one is
     removed with the reason "Relabelled: causes → depends on. <why>" and a new one naming it
     (`replaces`) is added in the same command, keeping who first suggested it. Event
     `learning.link_relabelled`.
   - `learning.link.propose` (assistant only, inside its session): the assistant names one
     statement of a recorded answer; Folio reads it and suggests an untyped link between each pair
     of the student's concepts whose terms it uses (at most 6, pairs already linked skipped; fewer
     than two concepts named is refused). Suggested links count for nothing — not in the knowledge
     map's declared lines, not in the review, not in a concept's sources — until the student
     decides with `learning.link.decide` (accept: then counted, `suggested_by` kept; reject: kept,
     not drawn). A waiting suggestion cannot be removed or relabelled, only decided. The window asks
     through the session action `assistant.propose_concept_links` ("Suggest links between your
     concepts named here", shown on statements naming two or more concepts).
   - Every new command has a reviewed row in `app/src/host/policy_audit.rs`
     (`learning.link.relabel` u/window, `learning.link.decide` u/window, `learning.link.propose`
     a/not window); `learning.link.propose` is in `ASSISTANT_MAY`.
5. **Who drew each link.** `MapEdge` gains `drawn_by` (`student`, `assistant_accepted`,
   `assistant` (waiting), `folio` (computed by a stated rule)), `link_kind` (`claim` or `learning`:
   the edge is that record, `id` is its `rel_…`, and the student can change it from the map) and
   `concept_relation`. Claim links: the student's unless a session suggested them. Edges the window
   cannot change from the map (a concept's listed sources, a link drawn to an evidence passage's
   source, mentions, taken-from, cites) carry no `link_kind`.
6. **Editing links on the maps** (evidence, argument and knowledge maps; not in review mode). Only
   the core's existing commands are sent: `claim.link` / `claim.withdraw_link` (with
   `replace_with` to relabel; a reason is required) / `claim.decide_link` (a rejection needs a
   reason) for claims and evidence, and `learning.link.add` / `.relabel` / `.remove` / `.decide`
   for concepts and questions. What may be drawn: on the argument map, a claim supports,
   challenges, qualifies or grounds another claim; on the evidence map also accepted evidence; on
   the knowledge map, a concept to another concept (typed), a claim, a registered source or a
   passage that defines it, and a question about a concept, claim, source or question. Three ways,
   one model:
   - **Mouse**: "Draw a link from here" in the details, then click the other item.
   - **Keyboard**: on a focused item press **L**, move with the arrow keys (items that can be
     linked say "Can be linked: press Enter"), **Enter**, choose how in the dialog; **Esc** stops.
     A status line says a link is being drawn.
   - **A list and a form** under the map ("Links you can change"): every editable link in words
     with who drew it, "Change to…", remove (with a reason), accept/reject; and From / To / How /
     Why to add one — the same as drawing, without seeing the drawing.
   The details panel's connections carry the same controls and say who drew each link.
7. **Learning review** gains three questions, all counted from the record by a stated rule:
   "Which concepts have I used in my paper, and where did I meet them?" (the concept's term in the
   papers' saved text, not archived, whole words; each item says how often, in which paper, where it
   was met and whether Folio checked that, and opens the paper at its first use — "Using a word is
   not the same as explaining it"); "Which concepts have I met but not used yet?"; and "Which links
   have I drawn myself?" (claim and learning links in force; the assistant's suggestions the student
   accepted are listed after the student's own and say so; waiting and removed ones are not
   counted). Never a score. A link item (`ReviewItemKind::Link`) opens the claim or concept it
   starts from (`opens`); a used concept carries `document_id`/`segment_id`.

## Consequences

- Project migration 34; no new record kinds (links keep `rel`). New contracts: `ConceptRelation`,
  `RelabelLearningLink`, `DecideLearningLink`, `EdgeAuthor`, `MapLinkKind`; `ConceptOrigin`,
  `ConceptView`, `LearningLinkView` (`state` is required), `AddLearningLink`, `MapEdge`,
  `ReviewItem`, `ReviewItemKind`, `ReviewTopic` gained fields or variants (optional in JSON).
- The concept layer and the source marks read the concept list the window already loads
  (`learning.view`), kept in one shared store (`ui/src/app/learning/conceptStore.ts`).
- In a group project the "links you drew" list filters by person through the record ids its items
  carry; a claim link's event names its claim, so one person's view lists that person's learning
  links but not their claim links (a known limit).
- Not yet: moving a link's end from one item to another by dragging (remove and draw again), and
  the assistant suggesting a *type* for a concept link (it suggests "related to" only).
