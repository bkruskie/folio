//! Folio's rules, each with a plain explanation and why it matters in academic writing.

use csm::{DocumentStyle, WritingCategory as C, WritingRuleInfo, WritingSeverity as S};

#[derive(Debug, Clone, Copy)]
pub enum On {
    Always,
    /// On only for these styles (off for the others, where the convention differs).
    For(&'static [DocumentStyle]),
}

#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub id: &'static str,
    pub category: C,
    pub severity: S,
    pub title: &'static str,
    pub explanation: &'static str,
    pub why: &'static str,
    pub on: On,
    /// Still checked inside quotations (it is about the quotation itself).
    pub in_quotes: bool,
}

impl Rule {
    pub fn default_on(&self, style: DocumentStyle) -> bool {
        match self.on {
            On::Always => true,
            On::For(list) => list.contains(&style),
        }
    }
    pub fn info(&self, style: DocumentStyle) -> WritingRuleInfo {
        WritingRuleInfo {
            id: self.id.into(),
            category: self.category,
            severity: self.severity,
            title: self.title.into(),
            explanation: self.explanation.into(),
            why: self.why.into(),
            default_on: self.default_on(style),
            engine: "folio".into(),
        }
    }
}

const fn r(
    id: &'static str,
    category: C,
    severity: S,
    title: &'static str,
    explanation: &'static str,
    why: &'static str,
) -> Rule {
    Rule {
        id,
        category,
        severity,
        title,
        explanation,
        why,
        on: On::Always,
        in_quotes: false,
    }
}

const fn only(mut rule: Rule, styles: &'static [DocumentStyle]) -> Rule {
    rule.on = On::For(styles);
    rule
}

const fn quoted(mut rule: Rule) -> Rule {
    rule.in_quotes = true;
    rule
}

use DocumentStyle::{Chicago17, Mla9};

pub const RULES: &[Rule] = &[
    // Spelling
    r("spelling", C::Spelling, S::Error, "Spelling",
      "Folio does not know this word. If it is a name or a term from your field, add it to the project's dictionary so it is accepted everywhere in this project.",
      "Misspellings distract a reader from your argument and can make careful work look careless; in names and technical terms they can also make a source hard to find."),
    r("dialect_spelling", C::Consistency, S::Suggestion, "US or UK spelling",
      "This spelling belongs to the other variety of English from the one chosen for this paper.",
      "Academic writing keeps to one variety of English. Mixing them (colour and color, analyse and analyze) reads as inconsistency rather than choice."),
    r("dialect_mix", C::Consistency, S::Suggestion, "Mixed US and UK spelling",
      "This paper mostly uses one variety of English; this word follows the other one.",
      "Keeping to one variety of English throughout is expected in academic writing. Folio follows the variety most of your paper already uses; you can choose one in the checker's settings."),
    r("repeated_word", C::Grammar, S::Error, "Repeated word",
      "The same word appears twice in a row.",
      "A doubled word is almost always a slip made while revising, and it is easy to miss on screen."),
    // Grammar
    r("a_an", C::Grammar, S::Error, "A or an",
      "Use \"an\" before a vowel sound and \"a\" before a consonant sound (a university, an hour).",
      "The article depends on the sound of the next word, not its first letter; a wrong one is a small error a reader notices."),
    r("its_its", C::Grammar, S::Error, "Its or it's",
      "\"Its\" shows possession (its purpose); \"it's\" means \"it is\" or \"it has\".",
      "This confusion is one of the most noticed errors in student writing; in a formal paper, write \"it is\" in full anyway."),
    r("agreement", C::Grammar, S::Error, "Subject and verb agreement",
      "The verb does not match its subject in number (\"they has\", \"one of the results are\").",
      "Agreement errors make a sentence harder to follow and can change which noun the reader thinks the claim is about."),
    r("could_of", C::Grammar, S::Error, "Could of / should of",
      "\"Could of\", \"should of\" and \"would of\" are mishearings of \"could have\", \"should have\" and \"would have\".",
      "These forms are not standard written English and are marked as errors in academic work."),
    r("then_than", C::Grammar, S::Error, "Then or than",
      "Use \"than\" in comparisons (more than, rather than) and \"then\" for time or sequence.",
      "In a comparison, \"then\" changes the meaning of the sentence or makes it ungrammatical."),
    r("affect_effect", C::Grammar, S::Error, "Affect or effect",
      "As a noun meaning a result, the word is usually \"effect\" (an effect on, the effect of).",
      "Precise word choice matters when you report what a study found; \"affect\" as a noun is a technical term in psychology."),
    r("less_fewer", C::Grammar, S::Suggestion, "Less or fewer, amount or number",
      "Formal writing uses \"fewer\", \"many\" and \"number\" for things you can count (fewer participants, a number of studies) and \"less\", \"much\" and \"amount\" for amounts (less time, an amount of funding).",
      "Readers of academic work, and many style guides, expect the distinction to be kept."),
    r("comma_splice", C::Grammar, S::Suggestion, "Comma splice",
      "Two complete sentences are joined only by a comma. Use a full stop, a semicolon, or a joining word (and, but, because).",
      "A comma splice blurs how two ideas relate; choosing the link (a new sentence, a semicolon, \"because\", \"however\") makes your reasoning explicit."),
    r("run_on", C::Grammar, S::Suggestion, "Possible run-on sentence",
      "This sentence strings several clauses together with little punctuation.",
      "Very long chains of clauses make the reader hold too much at once; splitting them shows which point is the main one."),
    r("fragment", C::Grammar, S::Suggestion, "Possible sentence fragment",
      "This starts like a dependent clause (Because…, Although…, Such as…) but has no main clause to complete it.",
      "A fragment leaves the reader waiting for the rest of the thought; attach it to the sentence before or after, or finish it."),
    r("there_their", C::Grammar, S::Error, "There, their or they're",
      "\"Their\" shows possession (their results), \"there\" says where or that something exists (there are), and \"they're\" means \"they are\".",
      "These sound alike but mean different things; a reader stops when the wrong one appears."),
    r("your_youre", C::Grammar, S::Error, "Your or you're",
      "\"Your\" shows possession (your sources); \"you're\" means \"you are\".",
      "A slip between them is one of the most noticed errors in writing."),
    r("verb_form", C::Grammar, S::Error, "Verb form",
      "The verb's form does not fit the word before it: after \"can\", \"should\", \"did not\" use the base form (can study); after \"has\" or \"was\" the participle (has written, was given).",
      "A wrong verb form makes the sentence ungrammatical and can blur when or whether something happened."),
    r("article", C::Grammar, S::Suggestion, "A, an or the",
      "An article is missing or not needed: a singular countable noun usually needs one (is a student), uncountable nouns take none (advice, information, evidence).",
      "Articles tell the reader whether you mean one thing, any thing or a known thing; slips here are common and noticeable."),
    r("pronoun_number", C::Grammar, S::Suggestion, "Pronoun and noun number",
      "A pronoun does not match the noun it refers to in number (the universities changed its rules).",
      "A mismatched pronoun makes the reader search for what it refers to."),
    r("double_negative", C::Grammar, S::Error, "Double negative",
      "Two negative words in one clause (not… no, can't hardly) cancel each other out in formal English.",
      "In academic writing a double negative can say the opposite of what you mean."),
    r("confusable", C::Grammar, S::Error, "Commonly confused words",
      "A word that is easily confused with another that sounds or looks alike (lose/loose, principle/principal, whether/weather, cite/site).",
      "The wrong word changes the meaning, and spelling checks cannot catch it because both are real words."),
    r("preposition", C::Grammar, S::Error, "Preposition after a word",
      "Some words take a fixed preposition: depend on, consistent with, responsible for, interested in, aware of, prior to, comply with; \"discuss\" and \"emphasise\" take none.",
      "The fixed pairings are part of standard academic English; the wrong preposition stands out to a reader, and a checker of single words cannot see it."),
    r("noun_number", C::Grammar, S::Error, "Singular or plural noun",
      "The noun's number does not fit the word before it: many, several, both, two and \"one of the\" take a plural (many studies, one of the reasons); every, each and another take a singular (every student); uncountable nouns such as information, evidence, research, advice and feedback have no plural.",
      "Number is marked on the noun in English, and readers use it to know how many things you mean; these slips are among the most common for writers whose first language marks number differently."),
    r("idiom", C::Grammar, S::Error, "Fixed expression",
      "This is a fixed expression whose words cannot change: on the other hand, despite (not despite of), mention or discuss (no about), listen to, suffer from, each other, make a mistake.",
      "Fixed expressions are learned as wholes; a changed word stands out to a reader even when the meaning is clear."),
    r("verb_pattern", C::Grammar, S::Error, "Verb pattern",
      "Some verbs are followed by an -ing form (avoid using, suggest organizing), some by an object and \"to\" (allow them to use), and make and let by an object and the bare verb (make them wait).",
      "Each verb has its own pattern; the wrong one makes a sentence read as unidiomatic even when every word is correct."),
    only(r("learner_tip", C::Grammar, S::Suggestion, "English learner tips",
      "Tips for writers whose first language is not English: patterns that are usually, though not always, wrong in English, such as the present tense with \"since\" (is here since 2010 → has been), question order inside a sentence (explain how can we → how we can), and prepositions that other languages use differently (related with → related to). Off by default; turn it on for this paper if you want them.",
      "Learner tips explain the English pattern behind a slip, so you can recognise it next time; because they are not always errors, Folio shows them only when you ask."), &[]),
    r("tense_shift", C::Readability, S::Info, "Tense changes in a paragraph",
      "The paragraph moves between past and present tense in its main verbs. That is often right (a study was done; its findings show), but check that each change is meant.",
      "Readers follow time through tense; an unplanned change makes them wonder when something happened. APA asks for past tense for what was done and present for what the results mean."),
    r("dangling_modifier", C::Grammar, S::Suggestion, "Possible dangling modifier",
      "An opening -ing or -ed phrase describes the subject that follows it; here the subject (\"it\", \"there\", \"this\") cannot be the one doing it.",
      "\"Having analysed the data, it was clear…\" leaves the reader asking who analysed the data. Naming who did it makes the method clear."),
    // Punctuation and spacing
    r("double_space", C::Punctuation, S::Error, "Extra spaces",
      "There is more than one space here.",
      "Extra spaces are invisible slips that show in the final layout; style guides use one space after a full stop."),
    r("space_before_punct", C::Punctuation, S::Error, "Space before punctuation",
      "Commas, full stops, colons, semicolons and question marks follow the word directly in English.",
      "A space before punctuation can split the mark onto the next line when the paper is laid out."),
    r("missing_space", C::Punctuation, S::Error, "Missing space",
      "A space is missing after this punctuation mark.",
      "Without the space, the two words read as one and spell checkers, search and screen readers stumble."),
    r("repeated_punct", C::Punctuation, S::Error, "Repeated punctuation",
      "The same punctuation mark appears twice.",
      "Doubled marks are usually typing slips; doubled exclamation or question marks are informal."),
    quoted(r("unmatched_quote", C::Punctuation, S::Error, "Quotation mark without a partner",
      "This quotation mark opens or closes a quotation that is never closed or opened.",
      "A reader cannot tell where the quoted words end and yours begin, which matters for honest quoting.")),
    r("unmatched_paren", C::Punctuation, S::Error, "Bracket without a partner",
      "This bracket is not closed (or opened) in the same paragraph.",
      "An unclosed bracket makes it unclear where an aside or a citation ends."),
    r("eg_ie_comma", C::Punctuation, S::Suggestion, "Comma after e.g. and i.e.",
      "APA and Chicago put a comma after \"e.g.\" and \"i.e.\"; APA also keeps them inside brackets and uses \"for example\" and \"that is\" in running text.",
      "Following the style's punctuation for these abbreviations is part of formatting the paper correctly."),
    r("heading_period", C::Punctuation, S::Suggestion, "Full stop after a heading",
      "Headings at these levels do not end with a full stop.",
      "Headings are labels, not sentences; the style guides format them without a final full stop."),
    r("quote_punct", C::Punctuation, S::Suggestion, "Full stop or comma outside the quotation",
      "In American English, full stops and commas go inside closing quotation marks (\"…end.\"), unless a citation follows the quotation.",
      "APA, MLA and Chicago follow the American convention; British usage places them by sense. Folio applies this only when the paper is in US English."),
    r("et_al", C::Punctuation, S::Error, "\"et al.\"",
      "Write \"et al.\" with one full stop, after \"al\" (it abbreviates \"et alii\").",
      "\"et al\" is checked by readers and markers in every citation; \"et. al.\" is a common, visible slip."),
    r("numeral_start", C::Punctuation, S::Suggestion, "Sentence starting with a numeral",
      "Spell out a number that begins a sentence, or reword so the sentence does not start with it.",
      "APA, MLA, Chicago and IEEE all avoid starting a sentence with a numeral; a reader can mistake it for a list number."),
    // Academic style
    r("contraction", C::Style, S::Suggestion, "Contraction",
      "Formal academic writing usually writes contractions out in full (do not, it is, cannot).",
      "Contractions read as conversational. Writing them out is a common expectation in academic papers, though some instructors allow them."),
    only(r("first_person", C::Style, S::Suggestion, "First person",
      "\"I\", \"me\", \"my\" and similar words put you in the sentence.",
      "MLA and Chicago allow the first person, but many instructors in those traditions prefer a more impersonal voice. APA 7 encourages \"I\" or \"we\" for what you did, so this check is off for APA and IEEE; turn it on or off to match your assignment."),
      &[Mla9, Chicago17]),
    r("second_person", C::Style, S::Suggestion, "Addressing the reader as \"you\"",
      "Academic writing rarely addresses the reader directly. Use a specific noun (students, readers, a participant) instead.",
      "\"You\" assumes who the reader is and makes general claims sound like advice; naming who you mean is more precise."),
    r("informal", C::Style, S::Suggestion, "Informal word",
      "This word or phrase is more conversational than academic writing usually is.",
      "A formal register signals that claims are considered and precise; informal words can make a careful argument sound casual."),
    r("vague_this", C::Style, S::Suggestion, "Vague \"this\" or \"it\"",
      "\"This\" or \"it\" here does not name what it refers to. Add the noun: \"This finding…\", \"This policy…\".",
      "When several ideas came before, a bare \"this\" makes the reader guess which one you mean; naming it keeps your reasoning traceable."),
    r("overclaim", C::Style, S::Suggestion, "Over-claiming",
      "Words like \"proves\", \"always\", \"never\" or \"obviously\" claim more certainty than evidence usually gives.",
      "Research supports, suggests or indicates; it rarely proves. Calibrating your claims to the evidence is central to academic honesty and makes your argument harder to dismiss."),
    r("hedge_stack", C::Style, S::Suggestion, "Too many hedges",
      "Several hedging words in one place (\"may possibly\", \"might perhaps suggest\") weaken the claim more than you probably mean.",
      "One well-placed hedge shows care; several in a row make it unclear what you actually think the evidence shows."),
    r("wordy", C::Style, S::Suggestion, "Wordy phrase",
      "This phrase can be said in fewer words without losing meaning.",
      "Concise sentences are easier to follow and leave more of the word limit for your argument."),
    r("nominalisation", C::Style, S::Suggestion, "Verb hidden in a noun",
      "A verb has been turned into a noun with a weak verb (\"make a decision\" for \"decide\").",
      "Using the verb itself makes sentences shorter and clearer about who did what."),
    r("exclamation", C::Style, S::Suggestion, "Exclamation mark",
      "Academic writing rarely uses exclamation marks outside quotations.",
      "Emphasis in academic prose comes from evidence and wording, not punctuation; an exclamation mark reads as informal."),
    r("heading_case", C::Consistency, S::Suggestion, "Heading capitalisation",
      "APA 7 headings use title case: capitalise major words and words of four or more letters. In other styles, Folio checks that your headings use one capitalisation pattern consistently.",
      "Consistent headings help a reader see the paper's structure; APA prescribes title case for every heading level."),
    r("ampersand", C::Consistency, S::Suggestion, "\"&\" in a narrative citation",
      "APA uses \"&\" between authors inside brackets (Smith & Lee, 2020) and \"and\" in running text (Smith and Lee (2020) found…).",
      "Getting the small conventions right in citations is part of formatting references the way markers check them."),
    // Consistency
    r("hyphen_mix", C::Consistency, S::Suggestion, "Same term written different ways",
      "This term appears elsewhere in the paper with different hyphenation or spacing (well-being, wellbeing, well being).",
      "Writing a term the same way every time tells the reader it is the same concept, which matters for key terms."),
    r("abbreviation", C::Consistency, S::Suggestion, "Abbreviation not defined at first use",
      "Write the full term the first time, with the abbreviation in brackets after it: \"World Health Organization (WHO)\".",
      "APA, MLA and Chicago expect abbreviations to be defined at first use; a reader outside your field may not know them."),
    r("percent_mix", C::Consistency, S::Suggestion, "\"%\" and \"percent\" both used",
      "The paper writes percentages both with \"%\" and with the word \"percent\".",
      "APA uses the symbol after numerals; MLA and Chicago's humanities style usually use the word. Choose one and use it throughout."),
    r("thousands_mix", C::Consistency, S::Suggestion, "Numbers with and without a thousands separator",
      "Numbers of 1,000 and more are written both with and without the comma (1,500 and 1500).",
      "APA, MLA and Chicago use a comma in numbers of 1,000 and above (years and page numbers aside); consistency makes figures easy to compare."),
    r("quote_style_mix", C::Consistency, S::Suggestion, "Straight and curly quotation marks mixed",
      "The paper uses both straight (\") and curly (\u{201C} \u{201D}) quotation marks.",
      "Mixed quotation marks show in the final layout and often come from pasted text; one style looks deliberate."),
    // Readability (information)
    r("long_sentence", C::Readability, S::Suggestion, "Long sentence",
      "This sentence has more than 40 words.",
      "Long sentences are not wrong, but readers retain less of them; consider whether one idea per sentence would be clearer."),
    r("sentence_starts", C::Readability, S::Info, "Several sentences start the same way",
      "Three or more sentences in a row begin with the same word.",
      "Varying how sentences open helps the paragraph flow and shows how each point connects to the last."),
    r("long_paragraph", C::Readability, S::Info, "Long paragraph",
      "This paragraph has more than 250 words.",
      "A paragraph usually develops one point; a very long one may hold two that would be clearer apart."),
    r("passive_share", C::Readability, S::Info, "Passive voice (information)",
      "Many sentences in this paragraph use the passive voice (\"was measured\", \"were found\").",
      "The passive is normal in methods sections and when the actor is unknown. When it dominates, readers may lose track of who did what; this is information, not an error."),
    // Evidence (Folio's claim-aware checks)
    r("statistic_uncited", C::Evidence, S::Suggestion, "Statistic without a citation",
      "This sentence gives a number (a percentage, a rate, a result) but no citation. Use Cite… to link it to the evidence it comes from.",
      "Readers and markers need to know where a figure comes from to judge it; an uncited statistic is one of the first things they check."),
    quoted(r("quote_uncited", C::Evidence, S::Suggestion, "Quotation without a citation",
      "These words are in quotation marks, but neither this sentence nor the next cites a source. Use Cite… to link the quotation to its passage.",
      "Quoting without a citation presents someone else's words without credit, which academic integrity policies treat seriously, even when it was an oversight.")),
    quoted(r("blockquote_uncited", C::Evidence, S::Suggestion, "Block quotation without a citation",
      "This block quotation has no citation, and the sentence introducing it has none either.",
      "A long quotation needs its source and page as much as a short one; the citation usually follows the quotation's final punctuation.")),
    r("vague_authority", C::Evidence, S::Suggestion, "\"Studies show\" without a citation",
      "Phrases like \"studies show\", \"research suggests\" or \"experts agree\" need the studies, research or experts cited.",
      "An appeal to unnamed research cannot be checked; citing the specific work turns it into evidence."),
    r("typed_citation", C::Evidence, S::Suggestion, "Citation typed by hand",
      "This looks like a citation typed as text. Folio cannot link it to a source, check it or format it; use Cite… instead.",
      "Citations inserted with Cite… point to the exact evidence, update with the style and appear in the reference list and provenance report."),
];

pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

/// The category and severity Folio gives a Harper rule, from Harper's own kind.
#[cfg(feature = "harper")]
pub fn harper_kind(kind: harper_core::linting::LintKind) -> (C, S) {
    use harper_core::linting::LintKind as K;
    match kind {
        K::Spelling | K::Typo => (C::Spelling, S::Error),
        K::Agreement | K::Grammar | K::WordOrder | K::BoundaryError | K::Malapropism | K::Eggcorn => {
            (C::Grammar, S::Error)
        }
        K::Usage | K::WordChoice | K::Nonstandard | K::Miscellaneous => (C::Grammar, S::Suggestion),
        K::Punctuation | K::Formatting | K::Capitalization => (C::Punctuation, S::Error),
        K::Regionalism => (C::Consistency, S::Suggestion),
        K::Style | K::Enhancement | K::Redundancy | K::Repetition => (C::Style, S::Suggestion),
        K::Readability => (C::Readability, S::Info),
    }
}

pub fn harper_why(category: C) -> &'static str {
    match category {
        C::Spelling => "Misspellings and typing slips distract a reader from your argument.",
        C::Grammar => {
            "Grammatical slips make a sentence harder to follow and can change what it seems to claim."
        }
        C::Punctuation => {
            "Punctuation tells the reader how the parts of a sentence relate; slips here blur the meaning."
        }
        C::Consistency => "Academic writing keeps to one convention throughout.",
        C::Style => "Precise, concise wording keeps the reader's attention on your argument.",
        C::Readability => "Clear sentences let the reader follow your reasoning.",
        C::Evidence => "Claims need their sources.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_valid() {
        let mut seen = std::collections::HashSet::new();
        for r in RULES {
            assert!(seen.insert(r.id), "duplicate {}", r.id);
            assert!(csm::writing::valid_rule_id(r.id), "{}", r.id);
            assert!(!r.explanation.is_empty() && !r.why.is_empty());
        }
    }
}
