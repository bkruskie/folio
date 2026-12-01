# ADR-0027: Claims — what kind of statement, what bears on it, and how Folio knows

Status: accepted (built, first slice).

## Context

Word-for-word checking says whether a quotation is in its source. Educational and integrity use
also needs to know what kind of statement each claim in a paper is (quotation, paraphrase,
synthesis, inference, conjecture…), what supports or challenges it, and whether a label is
something Folio observed, something the student declared, or only a suggestion.

## Decision

1. **Claim kinds** (`csm::ClaimKind`): quotation, paraphrase, summary, statistic, synthesis,
   interpretation, inference, assumption, hypothesis (or conjecture), argument, observation.
   The kind is the student's call. The assistant may only suggest one (`claim.suggest_kind`),
   shown as a suggestion beside the student's kind until the student sets it.
2. **Rules that hold when a claim is written** (refused otherwise, with the reason):
   source kinds (quotation, paraphrase, summary, statistic, synthesis, interpretation) cite
   accepted evidence, and an observation of the student's is not a source; a quotation appears
   word for word in accepted evidence that was itself found word for word; a synthesis cites at
   least two different sources.
3. **Relationships** (`claim_links`): supports, challenges, qualifies, rests on — to evidence or
   to another claim. The student's links are declared; the assistant's are proposed with a
   reason, count for nothing until the student accepts, and keep who first suggested them.
   Rejections need a reason. Links and claims are never deleted (triggers); claims are withdrawn.
4. **Basis** on every label and link: `observed` (Folio saw it), `declared` (the student said so
   or accepted it), `suggested` (unconfirmed). Reports never present a suggestion as fact.
5. **Standing**, computed on every read by stated rules: accepted evidence count, quotations
   found word for word, distinct sources, **contested** (any accepted challenge; challenges are
   listed, never folded in or hidden), unanswered challenges (a challenge from a claim is answered when another
   claim challenges the challenger; a link on X pointing at Y with `challenges` reads "Y challenges
   X". A challenge from evidence is answered when another claim qualifies the challenged claim), **tentative** (hypotheses and assumptions, whatever supports
   them), and **gaps** in words (unconfirmed kind, a source kind with no evidence, a quotation not
   matched, a synthesis with one source, an inference that does not say what it rests on, an
   unanswered challenge named by its own words).

## Consequences

- The provenance graph's research half exists: sentence → claim → evidence → place in the source.
- Next: claims anchored to text segments in the editor, the assistant's sessions recorded as the
  `Assistant` actor, and the student's position snapshots and reflections.
