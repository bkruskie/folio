// How two concepts relate, in words (as `csm::ConceptRelation::words`), for the Learning panel,
// the knowledge map and its link form.
import type { ConceptRelation } from "../../contracts/ConceptRelation";
import type { EdgeAuthor } from "../../contracts/EdgeAuthor";
import { t, useT } from "../../i18n/index.ts";

export const CONCEPT_RELATIONS: ConceptRelation[] = ["related_to", "kind_of", "part_of", "example_of", "causes", "depends_on", "contrasts_with"];
/** "A … B". */
export const RELATION_WORD: Record<ConceptRelation, string> = {
  get related_to() { return t("learning.isRelatedTo"); }, get kind_of() { return t("learning.isAKindOf"); }, get part_of() { return t("learning.isPartOf"); }, get example_of() { return t("learning.isAnExampleOf"); },
  causes: "causes", get depends_on() { return t("learning.dependsOn"); }, get contrasts_with() { return t("learning.contrastsWith"); },
};
/** "B … A" (read from the other end). */
export const RELATION_BACK: Record<ConceptRelation, string> = {
  get related_to() { return t("learning.isRelatedTo"); }, get kind_of() { return t("learning.hasAsAKind"); }, get part_of() { return t("learning.hasAsAPart"); }, get example_of() { return t("learning.hasAsAnExample"); },
  get causes() { return t("learning.isCausedBy"); }, get depends_on() { return t("learning.isDependedOnBy"); }, get contrasts_with() { return t("learning.contrastsWith"); },
};
export const AUTHOR_WORD: Record<EdgeAuthor, string> = {
  get student() { return t("learning.drawnByYou"); }, get assistant_accepted() { return t("learning.suggestedByTheAssistantAccepted"); },
  get assistant() { return t("learning.suggestedByTheAssistantNot"); }, get folio() { return t("learning.foundByFolioInYour"); },
};
