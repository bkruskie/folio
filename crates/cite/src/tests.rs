//! Known-correct examples. APA examples follow the APA Publication Manual (7th ed.) and the
//! APA Style website's reference examples; MLA the MLA Handbook (9th ed.); Chicago the Chicago
//! Manual of Style (17th ed.) quick guide; IEEE the IEEE Reference Guide.

use super::*;
use csm::Author;

fn p(family: &str, given: &str) -> Author {
    Author {
        family: family.into(),
        given: Some(given.into()),
    }
}
fn o(name: &str) -> Author {
    Author {
        family: name.into(),
        given: None,
    }
}
fn src(key: &str, kind: SourceKind, f: SourceFields) -> Source {
    Source {
        key: key.into(),
        kind,
        fields: f,
    }
}

fn article() -> Source {
    src(
        "s1",
        SourceKind::JournalArticle,
        SourceFields {
            title: Some("Thermal tolerance of reef-building corals".into()),
            authors: vec![p("Lindqvist", "Anna Maria"), p("Okafor", "Chidi")],
            issued: Some("2021".into()),
            container_title: Some("Marine Biology Letters".into()),
            volume: Some("14".into()),
            issue: Some("2".into()),
            pages: Some("112-138".into()),
            doi: Some("10.1234/mbl.2021.014".into()),
            ..Default::default()
        },
    )
}

fn book() -> Source {
    src(
        "b1",
        SourceKind::Book,
        SourceFields {
            title: Some("The coral reef crisis".into()),
            authors: vec![p("Reyes", "Tomás")],
            issued: Some("2019".into()),
            publisher: Some("Harbor Press".into()),
            ..Default::default()
        },
    )
}

fn authors(n: usize) -> Vec<Author> {
    (1..=n).map(|i| p(&format!("Author{i}"), "Bea")).collect()
}

fn apa(s: &Source) -> Formatted {
    format(CitationStyle::Apa7, s)
}

// --- APA 7: authors --------------------------------------------------------------------------

#[test]
fn apa_journal_article_two_authors() {
    let f = apa(&article());
    assert_eq!(
        f.text(),
        "Lindqvist, A. M., & Okafor, C. (2021). Thermal tolerance of reef-building corals. \
         Marine Biology Letters, 14(2), 112\u{2013}138. https://doi.org/10.1234/mbl.2021.014"
    );
    assert!(f.complete());
    // Journal name and volume italic; issue and pages roman.
    let italic: Vec<&str> = f
        .runs
        .iter()
        .filter(|r| r.italic)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(italic, vec!["Marine Biology Letters, 14"]);
}

#[test]
fn apa_one_author_book_italic_title() {
    let f = apa(&book());
    assert_eq!(f.text(), "Reyes, T. (2019). The coral reef crisis. Harbor Press.");
    let italic: Vec<&str> = f
        .runs
        .iter()
        .filter(|r| r.italic)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(italic, vec!["The coral reef crisis"]);
}

#[test]
fn apa_three_to_twenty_authors_all_listed_with_ampersand() {
    let mut s = book();
    s.fields.authors = authors(3);
    assert!(apa(&s)
        .text()
        .starts_with("Author1, B., Author2, B., & Author3, B. (2019)."));
    s.fields.authors = authors(20);
    let t = apa(&s).text();
    assert!(t.contains("Author19, B., & Author20, B. (2019)."), "{t}");
    assert!(!t.contains(". . ."));
}

#[test]
fn apa_twenty_one_or_more_authors_first_nineteen_ellipsis_last() {
    let mut s = book();
    s.fields.authors = authors(25);
    let t = apa(&s).text();
    assert!(
        t.contains("Author18, B., Author19, B., . . . Author25, B. (2019)."),
        "{t}"
    );
    assert!(!t.contains("Author20"));
    assert!(!t.contains('&'));
}

#[test]
fn apa_hyphenated_and_multiple_given_names() {
    assert_eq!(styles::initials("Jean-Paul"), "J.-P.");
    assert_eq!(styles::initials("Anna Maria"), "A. M.");
    assert_eq!(styles::initials("A."), "A.");
}

#[test]
fn apa_organisation_author_and_publisher_not_repeated() {
    let s = src(
        "r1",
        SourceKind::Report,
        SourceFields {
            title: Some("Global coral status report".into()),
            authors: vec![o("World Health Organization")],
            issued: Some("2020".into()),
            publisher: Some("World Health Organization".into()),
            url: Some("https://example.org/report".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        apa(&s).text(),
        "World Health Organization. (2020). Global coral status report. https://example.org/report"
    );
}

#[test]
fn apa_no_date_uses_nd_and_reports_missing() {
    let mut s = book();
    s.fields.issued = None;
    let f = apa(&s);
    assert_eq!(f.text(), "Reyes, T. (n.d.). The coral reef crisis. Harbor Press.");
    assert_eq!(f.missing, vec!["publication date"]);
    assert!(!f.complete());
}

#[test]
fn apa_no_author_moves_title_to_author_position() {
    let mut s = book();
    s.fields.authors.clear();
    let f = apa(&s);
    assert_eq!(f.text(), "The coral reef crisis. (2019). Harbor Press.");
    assert_eq!(f.missing, vec!["author"]);
}

#[test]
fn apa_missing_title_is_visible_never_invented() {
    let mut s = book();
    s.fields.title = None;
    let f = apa(&s);
    assert!(f.text().contains("[no title]"));
    assert_eq!(f.missing, vec!["title"]);
}

#[test]
fn apa_title_ending_in_question_mark_takes_no_period() {
    let mut s = book();
    s.fields.title = Some("Can reefs recover?".into());
    assert_eq!(
        apa(&s).text(),
        "Reyes, T. (2019). Can reefs recover? Harbor Press."
    );
}

#[test]
fn apa_webpage_full_date_and_no_retrieval_date_when_dated() {
    let s = src(
        "w1",
        SourceKind::WebPage,
        SourceFields {
            title: Some("Bleaching events in 2024".into()),
            authors: vec![p("Chen", "Li")],
            issued: Some("2024-03-07".into()),
            container_title: Some("Reef Watch".into()),
            url: Some("https://reefwatch.example/bleaching".into()),
            retrieved: Some("2024-05-01".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        apa(&s).text(),
        "Chen, L. (2024, March 7). Bleaching events in 2024. Reef Watch. https://reefwatch.example/bleaching"
    );
}

#[test]
fn apa_undated_webpage_has_retrieval_date() {
    let s = src(
        "w2",
        SourceKind::WebPage,
        SourceFields {
            title: Some("Reef map".into()),
            authors: vec![o("Reef Watch")],
            container_title: Some("Reef Watch".into()),
            url: Some("https://reefwatch.example/map".into()),
            retrieved: Some("2024-05-01".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        apa(&s).text(),
        "Reef Watch. (n.d.). Reef map. Retrieved May 1, 2024, from https://reefwatch.example/map"
    );
}

#[test]
fn apa_book_chapter() {
    let s = src(
        "c1",
        SourceKind::BookChapter,
        SourceFields {
            title: Some("Corals under heat".into()),
            authors: vec![p("Ito", "Ken")],
            issued: Some("2018".into()),
            container_title: Some("Ocean futures".into()),
            publisher: Some("Tide Books".into()),
            pages: Some("45-67".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        apa(&s).text(),
        "Ito, K. (2018). Corals under heat. In Ocean futures (pp. 45\u{2013}67). Tide Books."
    );
}

#[test]
fn apa_incomplete_article_lists_every_missing_field() {
    let s = src(
        "x",
        SourceKind::JournalArticle,
        SourceFields {
            title: Some("Only a title".into()),
            ..Default::default()
        },
    );
    let f = apa(&s);
    assert_eq!(
        f.missing,
        vec![
            "author",
            "publication date",
            "journal, book or site name",
            "volume"
        ]
    );
}

#[test]
fn apa_personal_communication_is_not_listed() {
    let s = src(
        "pc",
        SourceKind::Personal,
        SourceFields {
            authors: vec![p("Smith", "Jo")],
            issued: Some("2024-04-18".into()),
            ..Default::default()
        },
    );
    let b = Bibliography::new(CitationStyle::Apa7, &[s]);
    assert!(!b.entries()[0].formatted.listed);
    assert_eq!(
        b.in_text("pc", None, false).expect("entry"),
        "(J. Smith, personal communication, April 18, 2024)"
    );
}

// --- APA 7: in-text --------------------------------------------------------------------------

#[test]
fn apa_in_text_forms() {
    let mut one = book();
    let b = Bibliography::new(CitationStyle::Apa7, std::slice::from_ref(&one));
    assert_eq!(b.in_text("b1", None, false).expect("entry"), "(Reyes, 2019)");
    assert_eq!(b.in_text("b1", None, true).expect("entry"), "Reyes (2019)");
    assert_eq!(
        b.in_text("b1", Some(&Locator::Page("7".into())), false)
            .expect("entry"),
        "(Reyes, 2019, p. 7)"
    );
    assert_eq!(
        b.in_text("b1", Some(&Locator::Page("7-9".into())), false)
            .expect("entry"),
        "(Reyes, 2019, pp. 7\u{2013}9)"
    );
    assert_eq!(
        b.in_text("b1", Some(&Locator::Paragraph("4".into())), true)
            .expect("entry"),
        "Reyes (2019, para. 4)"
    );

    let b = Bibliography::new(CitationStyle::Apa7, &[article()]);
    assert_eq!(
        b.in_text("s1", None, false).expect("entry"),
        "(Lindqvist & Okafor, 2021)"
    );
    assert_eq!(
        b.in_text("s1", None, true).expect("entry"),
        "Lindqvist and Okafor (2021)"
    );

    one.fields.authors = authors(3);
    let b = Bibliography::new(CitationStyle::Apa7, &[one.clone()]);
    assert_eq!(
        b.in_text("b1", None, false).expect("entry"),
        "(Author1 et al., 2019)"
    );

    one.fields.issued = None;
    let b = Bibliography::new(CitationStyle::Apa7, &[one]);
    assert_eq!(
        b.in_text("b1", None, false).expect("entry"),
        "(Author1 et al., n.d.)"
    );
}

#[test]
fn apa_no_author_in_text_uses_title() {
    let mut s = book();
    s.fields.authors.clear();
    let b = Bibliography::new(CitationStyle::Apa7, &[s]);
    assert_eq!(
        b.in_text("b1", None, false).expect("entry"),
        "(The coral reef crisis, 2019)"
    );
    let mut a = article();
    a.fields.authors.clear();
    let b = Bibliography::new(CitationStyle::Apa7, &[a]);
    assert_eq!(
        b.in_text("s1", None, false).expect("entry"),
        "(\u{201C}Thermal tolerance of reef-building corals\u{201D}, 2021)"
    );
}

#[test]
fn apa_same_author_same_year_gets_suffixes_by_title() {
    let mut x = book();
    x.key = "x".into();
    x.fields.title = Some("Zooxanthellae".into());
    let mut y = book();
    y.key = "y".into();
    y.fields.title = Some("The algae".into()); // sorts as "algae"
    let b = Bibliography::new(CitationStyle::Apa7, &[x, y]);
    let keys: Vec<&str> = b.entries().iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["y", "x"]);
    assert_eq!(b.in_text("y", None, false).expect("entry"), "(Reyes, 2019a)");
    assert_eq!(b.in_text("x", None, false).expect("entry"), "(Reyes, 2019b)");
    assert!(b.entry("x").expect("entry").formatted.text().contains("(2019b)."));
}

#[test]
fn apa_sorting_alphabetical_then_date_with_nd_first() {
    let mut a = book();
    a.key = "a".into();
    a.fields.authors = vec![p("Zhou", "Wei")];
    let mut b1 = book();
    b1.key = "b1".into();
    b1.fields.issued = Some("2020".into());
    let mut b0 = book();
    b0.key = "b0".into();
    b0.fields.issued = None;
    b0.fields.title = Some("Another".into());
    let mut c = article(); // Lindqvist
    c.key = "c".into();
    let bib = Bibliography::new(CitationStyle::Apa7, &[a, b1, b0, c]);
    let keys: Vec<&str> = bib.entries().iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["c", "b0", "b1", "a"]);
}

#[test]
fn letter_suffixes_continue_past_z() {
    assert_eq!(letter_suffix(0), "a");
    assert_eq!(letter_suffix(25), "z");
    assert_eq!(letter_suffix(26), "aa");
}

// --- MLA 9 -----------------------------------------------------------------------------------

#[test]
fn mla_article_two_authors() {
    let f = format(CitationStyle::Mla9, &article());
    assert_eq!(
        f.text(),
        "Lindqvist, Anna Maria, and Chidi Okafor. \u{201C}Thermal tolerance of reef-building corals.\u{201D} \
         Marine Biology Letters, vol. 14, no. 2, 2021, pp. 112\u{2013}138. https://doi.org/10.1234/mbl.2021.014."
    );
    let italic: Vec<&str> = f
        .runs
        .iter()
        .filter(|r| r.italic)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(italic, vec!["Marine Biology Letters"]);
}

#[test]
fn mla_book_and_et_al() {
    assert_eq!(
        format(CitationStyle::Mla9, &book()).text(),
        "Reyes, Tomás. The coral reef crisis. Harbor Press, 2019."
    );
    let mut s = book();
    s.fields.authors = authors(3);
    assert!(format(CitationStyle::Mla9, &s)
        .text()
        .starts_with("Author1, Bea, et al. The coral"));
}

#[test]
fn mla_undated_web_has_access_date_and_no_scheme() {
    let s = src(
        "w",
        SourceKind::WebPage,
        SourceFields {
            title: Some("Reef map".into()),
            container_title: Some("Reef Watch".into()),
            url: Some("https://reefwatch.example/map".into()),
            retrieved: Some("2024-05-01".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        format(CitationStyle::Mla9, &s).text(),
        "\u{201C}Reef map.\u{201D} Reef Watch. reefwatch.example/map. Accessed 1 May 2024."
    );
}

#[test]
fn mla_in_text() {
    let b = Bibliography::new(CitationStyle::Mla9, &[article(), book()]);
    assert_eq!(
        b.in_text("s1", Some(&Locator::Page("115".into())), false)
            .expect("entry"),
        "(Lindqvist and Okafor 115)"
    );
    assert_eq!(b.in_text("b1", None, false).expect("entry"), "(Reyes)");
    assert_eq!(
        b.in_text("b1", Some(&Locator::Page("4".into())), true)
            .expect("entry"),
        "Reyes (4)"
    );
}

// --- Chicago 17 ------------------------------------------------------------------------------

#[test]
fn chicago_author_date_article_and_in_text() {
    let f = format(CitationStyle::Chicago17AuthorDate, &article());
    assert_eq!(
        f.text(),
        "Lindqvist, Anna Maria, and Chidi Okafor. 2021. \u{201C}Thermal tolerance of reef-building corals.\u{201D} \
         Marine Biology Letters 14 (2): 112\u{2013}138. https://doi.org/10.1234/mbl.2021.014."
    );
    let b = Bibliography::new(CitationStyle::Chicago17AuthorDate, &[article()]);
    assert_eq!(
        b.in_text("s1", Some(&Locator::Page("115".into())), false)
            .expect("entry"),
        "(Lindqvist and Okafor 2021, 115)"
    );
}

#[test]
fn chicago_author_date_book() {
    assert_eq!(
        format(CitationStyle::Chicago17AuthorDate, &book()).text(),
        "Reyes, Tomás. 2019. The coral reef crisis. Harbor Press."
    );
}

#[test]
fn chicago_notes_bibliography_and_notes() {
    assert_eq!(
        format(CitationStyle::Chicago17Notes, &book()).text(),
        "Reyes, Tomás. The coral reef crisis. Harbor Press, 2019."
    );
    assert_eq!(
        format(CitationStyle::Chicago17Notes, &article()).text(),
        "Lindqvist, Anna Maria, and Chidi Okafor. \u{201C}Thermal tolerance of reef-building corals.\u{201D} \
         Marine Biology Letters 14, no. 2 (2021): 112\u{2013}138. https://doi.org/10.1234/mbl.2021.014."
    );
    let b = Bibliography::new(CitationStyle::Chicago17Notes, &[book(), article()]);
    let loc = Locator::Page("22".into());
    assert_eq!(
        b.note("b1", Some(&loc)).expect("entry"),
        "Tomás Reyes, The coral reef crisis (Harbor Press, 2019), 22."
    );
    assert_eq!(
        b.in_text("b1", Some(&loc), false).expect("entry"),
        "Reyes, The coral reef crisis, 22."
    );
    assert_eq!(
        b.in_text("s1", None, false).expect("entry"),
        "Lindqvist and Okafor, \u{201C}Thermal tolerance of reef-building.\u{201D}"
    );
}

#[test]
fn chicago_more_than_ten_authors_seven_then_et_al() {
    let mut s = book();
    s.fields.authors = authors(11);
    let t = format(CitationStyle::Chicago17AuthorDate, &s).text();
    assert!(t.contains("Bea Author7, et al. 2019."), "{t}");
    assert!(!t.contains("Author8"));
}

// --- IEEE ------------------------------------------------------------------------------------

#[test]
fn ieee_numbered_in_citation_order() {
    let b = Bibliography::new(CitationStyle::Ieee, &[book(), article()]);
    assert_eq!(b.entries()[0].key, "b1");
    assert_eq!(b.entries()[0].number, Some(1));
    assert_eq!(b.entries()[1].number, Some(2));
    assert_eq!(b.in_text("s1", None, false).expect("entry"), "[2]");
    assert_eq!(
        b.in_text("s1", Some(&Locator::Page("115".into())), false)
            .expect("entry"),
        "[2, p. 115]"
    );
}

#[test]
fn ieee_article_and_book() {
    assert_eq!(
        format(CitationStyle::Ieee, &article()).text(),
        "A. M. Lindqvist and C. Okafor, \u{201C}Thermal tolerance of reef-building corals,\u{201D} \
         Marine Biology Letters, vol. 14, no. 2, pp. 112\u{2013}138, 2021, doi: 10.1234/mbl.2021.014."
    );
    assert_eq!(
        format(CitationStyle::Ieee, &book()).text(),
        "T. Reyes, The coral reef crisis. Harbor Press, 2019."
    );
    let mut s = book();
    s.fields.authors = authors(3);
    assert!(format(CitationStyle::Ieee, &s)
        .text()
        .starts_with("B. Author1, B. Author2, and B. Author3,"));
    s.fields.authors = authors(7);
    assert!(format(CitationStyle::Ieee, &s)
        .text()
        .starts_with("B. Author1 et al.,"));
}

// --- All styles ------------------------------------------------------------------------------

#[test]
fn every_style_flags_missing_fields_and_never_fills_them() {
    let empty = src("e", SourceKind::Book, SourceFields::default());
    for style in CitationStyle::ALL {
        let f = format(style, &empty);
        assert!(!f.complete(), "{style:?}");
        assert!(f.missing.contains(&"title".to_string()), "{style:?}");
        let t = f.text();
        assert!(t.contains("[no title]"), "{style:?}: {t}");
        assert!(!t.contains("Anonymous"), "{style:?}");
    }
}

#[test]
fn doi_rendered_as_https_url_in_author_date_styles() {
    for style in [
        CitationStyle::Apa7,
        CitationStyle::Mla9,
        CitationStyle::Chicago17AuthorDate,
    ] {
        assert!(
            format(style, &article())
                .text()
                .contains("https://doi.org/10.1234/mbl.2021.014"),
            "{style:?}"
        );
    }
}

#[test]
fn style_names_round_trip() {
    for s in CitationStyle::ALL {
        assert_eq!(CitationStyle::parse(s.as_str()), Some(s));
    }
    assert_eq!(
        CitationStyle::parse("chicago17"),
        Some(CitationStyle::Chicago17AuthorDate)
    );
}

#[test]
fn figure_labels_and_credits_follow_the_style() {
    assert_eq!(figure_label(CitationStyle::Apa7, 2), "Figure 2");
    assert_eq!(figure_label(CitationStyle::Mla9, 2), "Fig. 2.");
    assert_eq!(figure_label(CitationStyle::Ieee, 3), "Fig. 3.");
    assert_eq!(figure_label(CitationStyle::Chicago17Notes, 1), "Figure 1.");

    // APA 7 copyright attribution for a figure from a journal article.
    let a = figure_credit(CitationStyle::Apa7, &article(), Some("120"));
    assert_eq!(
        a.text(),
        "Note. From \u{201C}Thermal tolerance of reef-building corals,\u{201D} by A. M. Lindqvist and C. Okafor, 2021, Marine Biology Letters, 14(2), p. 120 (https://doi.org/10.1234/mbl.2021.014)."
    );
    assert!(a.runs[0].italic && a.runs[0].text == "Note", "{:?}", a.runs);
    assert!(a
        .runs
        .iter()
        .any(|r| r.italic && r.text == "Marine Biology Letters, 14"));
    assert!(a.complete());
    // From a book: the page follows the italic title.
    let b = figure_credit(CitationStyle::Apa7, &book(), Some("45"));
    assert_eq!(
        b.text(),
        "Note. From The coral reef crisis (p. 45), by T. Reyes, 2019, Harbor Press."
    );
    // MLA: "Source:" and the whole works-cited entry.
    let m = figure_credit(CitationStyle::Mla9, &book(), None);
    assert!(m.text().starts_with("Source: Reyes, Tomás. "), "{}", m.text());
    assert!(m
        .runs
        .iter()
        .any(|r| r.italic && r.text.contains("The coral reef crisis")));
    // Chicago: the page is added to the entry.
    let c = figure_credit(CitationStyle::Chicago17AuthorDate, &book(), Some("45"));
    assert!(c.text().starts_with("Source: Reyes, Tomás. "), "{}", c.text());
    assert!(c.text().ends_with(", 45."), "{}", c.text());

    // Nothing is invented: no author, no date.
    let bare = src(
        "x",
        SourceKind::WebPage,
        SourceFields {
            title: Some("Bleaching map".into()),
            url: Some("https://example.org/map".into()),
            ..Default::default()
        },
    );
    let n = figure_credit(CitationStyle::Apa7, &bare, None);
    assert_eq!(
        n.text(),
        "Note. From Bleaching map, n.d. (https://example.org/map)."
    );
    assert!(n.missing.contains(&"author".to_string()), "{:?}", n.missing);
    assert!(!n.complete());
}

// ---------------------------------------------------------------------------------------------
// Dictionary and encyclopedia entries (APA 10.3 dictionary/Wikipedia examples, MLA 9 reference
// works, CMOS 14.233 "s.v.", IEEE reference guide for online sources)

fn online_dictionary() -> Source {
    src(
        "d1",
        SourceKind::DictionaryEntry,
        SourceFields {
            title: Some("culture".into()),
            authors: vec![o("Merriam-Webster")],
            container_title: Some("Merriam-Webster.com dictionary".into()),
            publisher: Some("Merriam-Webster".into()),
            url: Some("https://www.merriam-webster.com/dictionary/culture".into()),
            retrieved: Some("2019-09-09".into()),
            ..Default::default()
        },
    )
}

fn print_dictionary() -> Source {
    src(
        "d2",
        SourceKind::DictionaryEntry,
        SourceFields {
            title: Some("litmus test".into()),
            container_title: Some("Merriam-Webster's collegiate dictionary".into()),
            edition: Some("11th ed.".into()),
            publisher: Some("Merriam-Webster".into()),
            issued: Some("2003".into()),
            pages: Some("727".into()),
            ..Default::default()
        },
    )
}

fn wikipedia() -> Source {
    src(
        "w1",
        SourceKind::EncyclopediaEntry,
        SourceFields {
            title: Some("Oil painting".into()),
            container_title: Some("Wikipedia".into()),
            issued: Some("2019-12-03".into()),
            url: Some("https://en.wikipedia.org/wiki/Oil_painting".into()),
            ..Default::default()
        },
    )
}

fn slang() -> Source {
    src(
        "u1",
        SourceKind::DictionaryEntry,
        SourceFields {
            title: Some("rizz".into()),
            authors: vec![o("lexi_writes")],
            container_title: Some("Urban Dictionary".into()),
            issued: Some("2022-03-14".into()),
            url: Some("https://www.urbandictionary.com/define.php?term=rizz".into()),
            retrieved: Some("2026-12-02".into()),
            ..Default::default()
        },
    )
}

fn wordnet_entry() -> Source {
    src(
        "n1",
        SourceKind::DictionaryEntry,
        SourceFields {
            title: Some("dog".into()),
            container_title: Some("WordNet".into()),
            edition: Some("3.1".into()),
            publisher: Some("Princeton University".into()),
            issued: Some("2011".into()),
            url: Some("https://wordnet.princeton.edu/".into()),
            ..Default::default()
        },
    )
}

fn text(style: CitationStyle, s: &Source) -> String {
    format(style, s).text()
}

#[test]
fn apa_reference_works() {
    assert_eq!(
        text(CitationStyle::Apa7, &online_dictionary()),
        "Merriam-Webster. (n.d.). culture. In Merriam-Webster.com dictionary. Retrieved September 9, 2019, from https://www.merriam-webster.com/dictionary/culture"
    );
    let f = format(CitationStyle::Apa7, &online_dictionary());
    assert!(f
        .runs
        .iter()
        .any(|r| r.italic && r.text == "Merriam-Webster.com dictionary"));
    assert!(f.complete());
    assert_eq!(
        text(CitationStyle::Apa7, &print_dictionary()),
        "litmus test. (2003). In Merriam-Webster's collegiate dictionary (11th ed., p. 727). Merriam-Webster."
    );
    assert_eq!(
        text(CitationStyle::Apa7, &wikipedia()),
        "Oil painting. (2019, December 3). In Wikipedia. https://en.wikipedia.org/wiki/Oil_painting"
    );
    assert_eq!(
        text(CitationStyle::Apa7, &slang()),
        "lexi_writes. (2022, March 14). rizz. In Urban Dictionary. https://www.urbandictionary.com/define.php?term=rizz"
    );
    assert_eq!(
        text(CitationStyle::Apa7, &wordnet_entry()),
        "dog. (2011). In WordNet (Version 3.1). Princeton University. https://wordnet.princeton.edu/"
    );
    let b = Bibliography::new(CitationStyle::Apa7, &[wikipedia(), online_dictionary()]);
    assert_eq!(
        b.in_text("w1", None, false).as_deref(),
        Some("(\u{201C}Oil painting\u{201D}, 2019)")
    );
    assert_eq!(
        b.in_text("d1", None, false).as_deref(),
        Some("(Merriam-Webster, n.d.)")
    );
}

#[test]
fn mla_reference_works() {
    assert_eq!(
        text(CitationStyle::Mla9, &online_dictionary()),
        "Merriam-Webster. \u{201C}culture.\u{201D} Merriam-Webster.com dictionary, www.merriam-webster.com/dictionary/culture. Accessed 9 Sept. 2019."
    );
    assert_eq!(
        text(CitationStyle::Mla9, &print_dictionary()),
        "\u{201C}litmus test.\u{201D} Merriam-Webster's collegiate dictionary, 11th ed., Merriam-Webster, 2003, p. 727."
    );
    assert_eq!(
        text(CitationStyle::Mla9, &wikipedia()),
        "\u{201C}Oil painting.\u{201D} Wikipedia, 3 Dec. 2019, en.wikipedia.org/wiki/Oil_painting."
    );
    let b = Bibliography::new(CitationStyle::Mla9, &[wikipedia()]);
    assert_eq!(
        b.in_text("w1", None, false).as_deref(),
        Some("(\u{201C}Oil painting\u{201D})")
    );
}

#[test]
fn chicago_reference_works() {
    assert_eq!(
        text(CitationStyle::Chicago17Notes, &wikipedia()),
        "Wikipedia. S.v. \u{201C}Oil painting.\u{201D} Last modified December 3, 2019. https://en.wikipedia.org/wiki/Oil_painting."
    );
    assert_eq!(
        text(CitationStyle::Chicago17Notes, &print_dictionary()),
        "Merriam-Webster's collegiate dictionary. 11th ed. S.v. \u{201C}litmus test.\u{201D} Merriam-Webster. 2003."
    );
    assert_eq!(
        text(CitationStyle::Chicago17AuthorDate, &print_dictionary()),
        "Merriam-Webster's collegiate dictionary. 2003. 11th ed. S.v. \u{201C}litmus test.\u{201D} Merriam-Webster."
    );
    let b = Bibliography::new(CitationStyle::Chicago17Notes, &[wikipedia(), print_dictionary()]);
    assert_eq!(
        b.note("w1", None).as_deref(),
        Some("Wikipedia, s.v. \u{201C}Oil painting,\u{201D} last modified December 3, 2019, https://en.wikipedia.org/wiki/Oil_painting.")
    );
    assert_eq!(
        b.note("d2", None).as_deref(),
        Some("Merriam-Webster's collegiate dictionary, 11th ed. (Merriam-Webster, 2003), s.v. \u{201C}litmus test.\u{201D}")
    );
}

#[test]
fn ieee_reference_works() {
    assert_eq!(
        text(CitationStyle::Ieee, &online_dictionary()),
        "Merriam-Webster, \u{201C}culture,\u{201D} in Merriam-Webster.com dictionary, n.d. Accessed: Sep. 9, 2019. [Online]. Available: https://www.merriam-webster.com/dictionary/culture"
    );
    assert_eq!(
        text(CitationStyle::Ieee, &print_dictionary()),
        "\u{201C}litmus test,\u{201D} in Merriam-Webster's collegiate dictionary, 11th ed., Merriam-Webster, 2003, p. 727."
    );
}

#[test]
fn reference_works_report_what_is_missing() {
    let mut s = wikipedia();
    s.fields.container_title = None;
    let f = format(CitationStyle::Apa7, &s);
    assert_eq!(f.missing, vec!["journal, book or site name"]);
    let mut s = wikipedia();
    s.fields.title = None;
    assert!(text(CitationStyle::Apa7, &s).starts_with("[no title]."));
}

fn post(with_name: bool) -> Source {
    src(
        "sp",
        SourceKind::SocialPost,
        SourceFields {
            title: Some("Reef surveys this week found bleaching on every transect we checked, the worst since we started counting in 2016".into()),
            authors: if with_name { vec![p("Okafor", "Chidi")] } else { vec![] },
            handle: Some("@reefwatch".into()),
            issued: Some("2024-03-07".into()),
            container_title: Some("X".into()),
            url: Some("https://x.com/reefwatch/status/1".into()),
            retrieved: Some("2024-03-08".into()),
            ..Default::default()
        },
    )
}

#[test]
fn social_posts_are_cited_with_handle_date_first_words_and_platform() {
    let apa = format(CitationStyle::Apa7, &post(true)).text();
    assert_eq!(
        apa,
        "Okafor, C. [@reefwatch]. (2024, March 7). Reef surveys this week found bleaching on every transect we checked, the worst since we started counting in 2016 [Post]. X. https://x.com/reefwatch/status/1"
    );
    let r = format(CitationStyle::Apa7, &post(true));
    assert!(r
        .runs
        .iter()
        .any(|x| x.italic && x.text.starts_with("Reef surveys")));
    assert!(r.complete());
    let apa_handle = format(CitationStyle::Apa7, &post(false)).text();
    assert!(
        apa_handle.starts_with("@reefwatch. (2024, March 7)."),
        "{apa_handle}"
    );

    let mla = format(CitationStyle::Mla9, &post(true)).text();
    assert!(
        mla.starts_with("Okafor, Chidi [@reefwatch]. \u{201C}Reef surveys"),
        "{mla}"
    );
    assert!(
        mla.contains("2016.\u{201D} X, 7 Mar. 2024, x.com/reefwatch/status/1. Accessed 8 Mar. 2024."),
        "{mla}"
    );

    let chi = format(CitationStyle::Chicago17AuthorDate, &post(true)).text();
    assert!(
        chi.starts_with("Okafor, Chidi (@reefwatch). 2024. \u{201C}Reef surveys"),
        "{chi}"
    );
    assert!(
        chi.ends_with("X, March 7, 2024. https://x.com/reefwatch/status/1."),
        "{chi}"
    );

    let ieee = format(CitationStyle::Ieee, &post(true)).text();
    assert!(
        ieee.starts_with("C. Okafor (@reefwatch), \u{201C}Reef surveys"),
        "{ieee}"
    );
    assert!(
        ieee.ends_with("X, Mar. 7, 2024. [Online]. Available: https://x.com/reefwatch/status/1"),
        "{ieee}"
    );

    // Without a handle and a date, they are reported missing, never invented.
    // A post that ends with a full stop does not get a second one.
    let mut dotted = post(true);
    dotted.fields.title = Some("Reefs bleached again.".into());
    assert!(format(CitationStyle::Mla9, &dotted)
        .text()
        .contains("\u{201C}Reefs bleached again.\u{201D} X,"));
    assert!(!format(CitationStyle::Chicago17AuthorDate, &dotted)
        .text()
        .contains(".."));
    let mut bare = post(false);
    bare.fields.handle = None;
    bare.fields.issued = None;
    let f = format(CitationStyle::Apa7, &bare);
    assert!(
        f.missing.contains(&"account handle".to_string())
            && f.missing.contains(&"publication date".to_string())
    );
    assert!(f.text().contains("(n.d.)."));

    // In the text: the handle when there is no name.
    let b = Bibliography::new(CitationStyle::Apa7, &[post(false)]);
    assert_eq!(b.in_text("sp", None, false).expect("cited"), "(@reefwatch, 2024)");
    let n = Bibliography::new(CitationStyle::Chicago17Notes, &[post(true)]);
    let note = n.note("sp", None).expect("cited");
    assert!(
        note.starts_with("Chidi Okafor (@reefwatch), \u{201C}Reef surveys"),
        "{note}"
    );
}
