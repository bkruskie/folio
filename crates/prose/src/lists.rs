//! Word and phrase lists behind the style rules. Each entry is (phrase, replacements); an empty
//! replacement list means "explain only" (the wording depends on the sentence).

pub const CONTRACTIONS: &[(&str, &str)] = &[
    ("aren't", "are not"), ("can't", "cannot"), ("couldn't", "could not"), ("didn't", "did not"),
    ("doesn't", "does not"), ("don't", "do not"), ("hadn't", "had not"), ("hasn't", "has not"),
    ("haven't", "have not"), ("isn't", "is not"), ("mightn't", "might not"), ("mustn't", "must not"),
    ("needn't", "need not"), ("shouldn't", "should not"), ("wasn't", "was not"), ("weren't", "were not"),
    ("won't", "will not"), ("wouldn't", "would not"), ("i'm", "I am"), ("i've", "I have"), ("i'll", "I will"),
    ("i'd", "I would"), ("you're", "you are"), ("you've", "you have"), ("you'll", "you will"),
    ("we're", "we are"), ("we've", "we have"), ("we'll", "we will"), ("they're", "they are"),
    ("they've", "they have"), ("they'll", "they will"), ("it'll", "it will"), ("that'll", "that will"),
    ("let's", "let us"), ("that's", "that is"), ("there's", "there is"), ("here's", "here is"),
    ("what's", "what is"), ("who's", "who is"), ("he's", "he is"), ("she's", "she is"), ("it's", "it is"),
    ("would've", "would have"), ("could've", "could have"), ("should've", "should have"),
    ("might've", "might have"), ("must've", "must have"), ("ain't", "is not"), ("y'all", "you all"),
];

pub const INFORMAL: &[(&str, &[&str])] = &[
    ("a lot of", &["many", "much", "a great deal of"]), ("lots of", &["many", "much"]), ("a lot", &["considerably", "often"]),
    ("tons of", &["many", "a large amount of"]), ("kind of", &["somewhat", "rather"]), ("sort of", &["somewhat", "rather"]),
    ("stuff", &["material", "items"]), ("pretty much", &["largely", "almost"]), ("really", &[]), ("basically", &[]),
    ("totally", &["completely", "entirely"]), ("super", &["very", "extremely"]), ("okay", &["acceptable", "adequate"]),
    ("gonna", &["going to"]), ("wanna", &["want to"]), ("gotta", &["have to", "must"]), ("kids", &["children"]),
    ("guys", &["people"]), ("awesome", &["impressive", "remarkable"]), ("nowadays", &["currently", "today"]),
    ("anyways", &["in any case"]), ("cool", &[]), ("huge", &["substantial", "considerable"]), ("till", &["until"]),
    ("a bit", &["slightly", "somewhat"]), ("big deal", &["significant issue"]), ("get rid of", &["remove", "eliminate"]),
    ("figure out", &["determine", "establish"]), ("come up with", &["develop", "propose"]), ("on the other hand", &[]),
    ("in a nutshell", &["in short", "in summary"]), ("at the end of the day", &["ultimately"]),
    ("crazy", &[]), ("whole bunch of", &["many"]), ("bunch of", &["several", "a group of"]),
];

/// Over-claiming words: (word, replacements).
pub const OVERCLAIM: &[(&str, &[&str])] = &[
    ("proves", &["suggests", "indicates", "supports the view"]),
    ("prove", &["suggest", "indicate", "support the view"]),
    ("proved", &["suggested", "indicated", "showed"]),
    ("proven", &["shown", "demonstrated"]),
    ("always", &["often", "consistently", "typically"]),
    ("never", &["rarely", "seldom"]),
    ("undeniably", &[]), ("undoubtedly", &[]), ("unquestionably", &[]), ("without a doubt", &[]),
    ("it is a fact that", &[]), ("everyone knows", &[]), ("everybody knows", &[]), ("obviously", &[]),
    ("definitely", &[]), ("certainly", &[]), ("of course", &[]), ("no one can deny", &[]),
];

pub const HEDGES: &[&str] = &[
    "may", "might", "could", "possibly", "perhaps", "potentially", "seem", "seems", "seemed", "appear",
    "appears", "appeared", "somewhat", "likely", "arguably", "probably", "presumably", "apparently", "conceivably",
];

/// Two hedges in a row: (phrase, replacement).
pub const DOUBLE_HEDGES: &[(&str, &str)] = &[
    ("may possibly", "may"), ("might possibly", "might"), ("could possibly", "could"), ("may perhaps", "may"),
    ("might perhaps", "might"), ("could potentially", "could"), ("may potentially", "may"),
    ("might potentially", "might"), ("seems to suggest", "suggests"), ("appears to suggest", "suggests"),
    ("possibly may", "may"), ("perhaps may", "may"), ("it would appear that", "it appears that"),
    ("may be likely to", "may"), ("could perhaps", "could"),
];

pub const WORDY: &[(&str, &[&str])] = &[
    ("in order to", &["to"]), ("due to the fact that", &["because"]), ("owing to the fact that", &["because"]),
    ("in light of the fact that", &["because"]), ("in spite of the fact that", &["although"]),
    ("despite the fact that", &["although"]), ("at this point in time", &["now", "currently"]),
    ("at the present time", &["currently", "now"]), ("a large number of", &["many"]), ("a majority of", &["most"]),
    ("the majority of", &["most"]), ("has the ability to", &["can"]), ("have the ability to", &["can"]),
    ("is able to", &["can"]), ("are able to", &["can"]), ("for the purpose of", &["to", "for"]),
    ("in the event that", &["if"]), ("with regard to", &["about", "regarding"]), ("with respect to", &["about", "regarding"]),
    ("in regard to", &["about", "regarding"]), ("it is important to note that", &[""]), ("it should be noted that", &[""]),
    ("it is interesting to note that", &[""]), ("it is worth noting that", &[""]), ("there is no doubt that", &[""]),
    ("each and every", &["each", "every"]), ("first and foremost", &["first"]), ("past history", &["history"]),
    ("end result", &["result"]), ("basic fundamentals", &["fundamentals"]), ("completely eliminate", &["eliminate"]),
    ("absolutely essential", &["essential"]), ("in close proximity to", &["near"]), ("prior to", &["before"]),
    ("subsequent to", &["after"]), ("in the near future", &["soon"]), ("on a daily basis", &["daily"]),
    ("on a regular basis", &["regularly"]), ("until such time as", &["until"]), ("the reason why is because", &["because"]),
    ("the reason is because", &["the reason is that"]), ("whether or not", &["whether"]), ("in the process of", &[""]),
    ("a number of", &["several", "some"]), ("in terms of", &[]), ("as a matter of fact", &["in fact"]),
    ("at all times", &["always"]), ("by means of", &["by"]), ("in excess of", &["more than"]),
    ("with the exception of", &["except"]), ("is indicative of", &["indicates"]), ("are indicative of", &["indicate"]),
    ("in a timely manner", &["promptly"]), ("so as to", &["to"]), ("future plans", &["plans"]),
    ("close proximity", &["proximity"]), ("new innovation", &["innovation"]), ("still remains", &["remains"]),
];

/// Nominalisations: phrase → the verb (US spelling; localised for UK papers).
pub const NOMINALISATIONS: &[(&str, &[&str])] = &[
    ("make a decision", &["decide"]), ("made a decision", &["decided"]), ("makes a decision", &["decides"]),
    ("conduct an investigation of", &["investigate"]), ("conduct an investigation into", &["investigate"]),
    ("conducted an investigation of", &["investigated"]), ("conducted an investigation into", &["investigated"]),
    ("give consideration to", &["consider"]), ("gave consideration to", &["considered"]),
    ("take into consideration", &["consider"]), ("took into consideration", &["considered"]),
    ("make an assumption", &["assume"]), ("made an assumption", &["assumed"]), ("reach a conclusion", &["conclude"]),
    ("reached a conclusion", &["concluded"]), ("come to a conclusion", &["conclude"]), ("came to a conclusion", &["concluded"]),
    ("perform an analysis of", &["analyze"]), ("performed an analysis of", &["analyzed"]),
    ("conduct an analysis of", &["analyze"]), ("conducted an analysis of", &["analyzed"]),
    ("carry out an analysis of", &["analyze"]), ("carried out an analysis of", &["analyzed"]),
    ("provide an explanation of", &["explain"]), ("provided an explanation of", &["explained"]),
    ("provide an explanation for", &["explain"]), ("have a discussion about", &["discuss"]),
    ("had a discussion about", &["discussed"]), ("make a recommendation", &["recommend"]),
    ("made a recommendation", &["recommended"]), ("come to an agreement", &["agree"]), ("came to an agreement", &["agreed"]),
    ("make an attempt to", &["try to", "attempt to"]), ("made an attempt to", &["tried to", "attempted to"]),
    ("carry out an evaluation of", &["evaluate"]), ("carried out an evaluation of", &["evaluated"]),
    ("is in agreement with", &["agrees with"]), ("are in agreement with", &["agree with"]),
    ("make reference to", &["refer to"]), ("made reference to", &["referred to"]), ("give an indication of", &["indicate"]),
    ("gives an indication of", &["indicates"]), ("achieve a reduction in", &["reduce"]), ("make an improvement to", &["improve"]),
    ("have an impact on", &["affect"]), ("has an impact on", &["affects"]), ("had an impact on", &["affected"]),
    ("make use of", &["use"]), ("made use of", &["used"]), ("makes use of", &["uses"]), ("is dependent on", &["depends on"]),
    ("are dependent on", &["depend on"]), ("is reliant on", &["relies on"]), ("are reliant on", &["rely on"]),
    ("provide assistance to", &["help", "assist"]), ("make a comparison between", &["compare"]),
    ("made a comparison between", &["compared"]), ("give a description of", &["describe"]), ("gave a description of", &["described"]),
];

pub const VAGUE_AUTHORITY: &[&str] = &[
    "studies show", "studies have shown", "studies suggest", "studies have found", "studies prove",
    "research shows", "research has shown", "research suggests", "research proves", "research has found",
    "research indicates", "experts say", "experts agree", "experts believe", "scientists say", "scientists agree",
    "scientists believe", "it is well known that", "it is known that", "it is widely known that",
    "it is widely accepted that", "it is widely believed that", "it is generally accepted that",
    "many scholars argue", "many researchers argue", "many people believe", "according to research",
    "according to studies", "according to experts", "evidence shows", "the literature shows", "statistics show",
];

/// Verbs that make a sentence-initial "This/It" a vague reference.
pub const REFERENCE_VERBS: &[&str] = &[
    "is", "was", "are", "were", "shows", "showed", "suggests", "suggested", "means", "meant", "demonstrates",
    "demonstrated", "indicates", "indicated", "can", "could", "will", "would", "has", "had", "leads", "led",
    "results", "resulted", "makes", "made", "proves", "proved", "highlights", "reflects", "implies", "causes",
    "caused", "creates", "created", "allows", "explains", "matters", "affects", "may", "might", "helps",
];

pub const IRREGULAR_PARTICIPLES: &[&str] = &[
    "shown", "given", "taken", "written", "known", "seen", "found", "made", "done", "held", "built", "chosen",
    "drawn", "driven", "grown", "hidden", "led", "left", "lost", "meant", "paid", "said", "sent", "spent",
    "taught", "thought", "told", "understood", "won", "brought", "bought", "caught", "felt", "kept", "begun",
    "broken", "spoken", "undertaken", "withdrawn", "overseen", "sought", "set", "put", "cut", "run", "read",
    "seen", "forgotten", "drawn", "thrown", "worn", "born", "borne", "beaten", "bound", "fed", "fought", "hung",
    "laid", "lent", "met", "sold", "shot", "struck", "sworn", "torn", "woven", "arisen", "proven", "become",
];

pub const BE_FORMS: &[&str] = &["is", "are", "was", "were", "be", "been", "being"];

pub const SUBORDINATORS: &[&str] = &[
    "because", "although", "though", "since", "whereas", "unless", "while", "even though", "such as",
    "especially", "including", "which",
];

/// Common abbreviations readers know without a definition (APA treats dictionary words, e.g.
/// IQ and AIDS, as words).
pub const KNOWN_ABBREVIATIONS: &[&str] = &[
    "US", "USA", "UK", "EU", "UN", "IQ", "AIDS", "HIV", "DNA", "RNA", "OK", "TV", "CEO", "NASA", "PhD", "BC",
    "AD", "BCE", "CE", "AM", "PM", "APA", "MLA", "IEEE", "PDF", "URL", "DOI", "ISBN", "ISSN", "USB", "GPS", "ID",
    "COVID", "NATO", "UNESCO", "UNICEF", "FBI", "CIA", "BBC", "CNN", "NHS", "MD", "BA", "BSc", "MA", "MSc", "GDP",
    "LGBTQ", "LGBT", "ADHD", "I", "A", "II", "III", "IV", "VI", "VII", "VIII", "IX", "XI", "XII", "XX", "XXI",
    "AI", "IT", "HTML", "CPU", "SQL", "NGO", "UFO", "ATM", "PIN", "SMS", "FAQ", "VIP", "DIY", "ASAP", "RSVP",
];

pub const MINOR_WORDS_SHORT: &[&str] = &[
    "a", "an", "the", "and", "but", "or", "nor", "for", "so", "yet", "as", "at", "by", "in", "of", "off", "on",
    "per", "to", "up", "via", "vs",
];

/// Prepositions that Chicago and MLA lower-case in headline style whatever their length.
pub const PREPOSITIONS_LONG: &[&str] = &[
    "about", "above", "across", "after", "against", "along", "among", "around", "before", "behind", "below",
    "beneath", "beside", "between", "beyond", "despite", "down", "during", "except", "from", "inside", "into",
    "like", "near", "onto", "out", "outside", "over", "past", "since", "through", "throughout", "toward",
    "towards", "under", "underneath", "until", "upon", "with", "within", "without",
];

/// US → UK spellings for suggestions Folio writes itself.
pub fn localise(s: &str, uk: bool) -> String {
    if !uk {
        return s.to_string();
    }
    let pairs = [
        ("analyze", "analyse"), ("analyzed", "analysed"), ("emphasize", "emphasise"), ("summarize", "summarise"),
        ("organize", "organise"), ("recognize", "recognise"), ("utilize", "utilise"), ("prioritize", "prioritise"),
        ("minimize", "minimise"), ("maximize", "maximise"), ("criticize", "criticise"),
    ];
    let mut out = s.to_string();
    for (us, gb) in pairs {
        out = out.replace(us, gb);
    }
    out
}
