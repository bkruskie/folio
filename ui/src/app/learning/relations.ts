// How two concepts relate, in words (as `csm::ConceptRelation::words`), for the Learning panel,
// the knowledge map and its link form.
import type { ConceptRelation } from "../../contracts/ConceptRelation";
import type { EdgeAuthor } from "../../contracts/EdgeAuthor";

export const CONCEPT_RELATIONS: ConceptRelation[] = ["related_to", "kind_of", "part_of", "example_of", "causes", "depends_on", "contrasts_with"];
/** "A … B". */
export const RELATION_WORD: Record<ConceptRelation, string> = {
  related_to: "is related to", kind_of: "is a kind of", part_of: "is part of", example_of: "is an example of",
  causes: "causes", depends_on: "depends on", contrasts_with: "contrasts with",
};
/** "B … A" (read from the other end). */
export const RELATION_BACK: Record<ConceptRelation, string> = {
  related_to: "is related to", kind_of: "has as a kind", part_of: "has as a part", example_of: "has as an example",
  causes: "is caused by", depends_on: "is depended on by", contrasts_with: "contrasts with",
};
export const AUTHOR_WORD: Record<EdgeAuthor, string> = {
  student: "drawn by you", assistant_accepted: "suggested by the assistant, accepted by you",
  assistant: "suggested by the assistant — not accepted", folio: "found by Folio in your records",
};
