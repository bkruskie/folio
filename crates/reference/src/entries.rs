//! Reference entries as sources: the kind, the details the data itself gives (never more), and a
//! plain-text copy of what Folio showed, kept in the project so the student can quote it as
//! evidence like any other source.

use csm::{PackEntry, PackView, SourceFields, SourceKind, WordEntry};

/// A source to create for an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySource {
    pub kind: SourceKind,
    /// Details from the data (recorded as from the file, unverified until the student checks).
    pub fields: SourceFields,
    /// The text copy's file name (`.txt`).
    pub file_name: String,
    /// The text copy.
    pub text: String,
}

fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let c: String = cleaned.chars().take(60).collect();
    if c.is_empty() {
        "Entry".into()
    } else {
        c
    }
}

fn header(
    title: &str,
    work: &str,
    licence: &str,
    attribution: &str,
    url: Option<&str>,
    date_line: &str,
    kept: &str,
) -> String {
    let mut t = format!("{title}\n{work}\n\nLicence: {licence}\nAttribution: {attribution}\n");
    if let Some(u) = url {
        t.push_str(&format!("Address: {u}\n"));
    }
    if !date_line.is_empty() {
        t.push_str(date_line);
        t.push('\n');
    }
    t.push_str(&format!(
        "Kept by Folio on {kept} from the copy on this computer.\n\n"
    ));
    t
}

/// A built-in dictionary entry (WordNet 3.1). `today` is `YYYY-MM-DD`.
pub fn dictionary(entries: &[WordEntry], word: &str, today: &str) -> Option<EntrySource> {
    let first = entries.first()?;
    let w = crate::wordnet_work();
    let mut text = header(
        &first.lemma,
        "WordNet 3.1 (Princeton University)",
        &w.licence,
        &w.attribution,
        None,
        "",
        today,
    );
    for e in entries {
        text.push_str(&format!("{} ({})\n", e.lemma, e.class.word()));
        if let Some(f) = &e.form_of {
            text.push_str(&format!("  {word}: {f}\n"));
        }
        for s in &e.senses {
            text.push_str(&format!("  {}. {}\n", s.number, s.definition));
            for x in &s.examples {
                text.push_str(&format!("     \u{201C}{x}\u{201D}\n"));
            }
            if !s.synonyms.is_empty() {
                text.push_str(&format!("     Synonyms: {}\n", s.synonyms.join(", ")));
            }
            if !s.antonyms.is_empty() {
                text.push_str(&format!("     Antonyms: {}\n", s.antonyms.join(", ")));
            }
        }
        text.push('\n');
    }
    Some(EntrySource {
        kind: SourceKind::DictionaryEntry,
        fields: SourceFields {
            title: Some(first.lemma.clone()),
            container_title: Some("WordNet".into()),
            edition: Some("3.1".into()),
            publisher: w.publisher.clone(),
            issued: w.issued.clone(),
            url: w.url.clone(),
            ..SourceFields::default()
        },
        file_name: format!("{} (WordNet 3.1 entry).txt", safe_name(&first.lemma)),
        text,
    })
}

/// An entry of an installed dictionary pack. Its date is the pack's data date (when the extract
/// was made), stated as such; the entry's own date is not in the data.
pub fn pack_entry(
    pack: &PackView,
    entries: &[PackEntry],
    url: Option<&str>,
    today: &str,
) -> Option<EntrySource> {
    let first = entries.first()?;
    let date_line = pack
        .data_date
        .as_deref()
        .map(|d| {
            format!(
                "Data date: {d} (when the pack's data was taken from the source; entries change over time)."
            )
        })
        .unwrap_or_default();
    let mut text = header(
        &first.word,
        &format!("{} (version {})", pack.name, pack.version),
        &pack.licence,
        &pack.attribution,
        url,
        &date_line,
        today,
    );
    for e in entries {
        text.push_str(&first.word);
        if let Some(p) = &e.pos {
            text.push_str(&format!(" ({p})"));
        }
        text.push('\n');
        for (i, s) in e.senses.iter().enumerate() {
            let labels = if s.labels.is_empty() {
                String::new()
            } else {
                format!("({}) ", s.labels.join(", "))
            };
            text.push_str(&format!("  {}. {labels}{}\n", i + 1, s.glosses.join("; ")));
            for x in &s.examples {
                text.push_str(&format!("     \u{201C}{x}\u{201D}\n"));
            }
        }
        if let Some(et) = &e.etymology {
            text.push_str(&format!("  Etymology: {et}\n"));
        }
        text.push('\n');
    }
    // A full date is the day the data was retrieved from the site.
    let retrieved = pack.data_date.clone().filter(|d| d.len() == 10);
    Some(EntrySource {
        kind: SourceKind::DictionaryEntry,
        fields: SourceFields {
            title: Some(first.word.clone()),
            container_title: Some(pack_work_name(pack)),
            publisher: pack.publisher.clone(),
            url: url.map(str::to_string),
            retrieved,
            ..SourceFields::default()
        },
        file_name: format!(
            "{} ({} entry).txt",
            safe_name(&first.word),
            safe_name(&pack_work_name(pack))
        ),
        text,
    })
}

/// The work's name for citing ("Wiktionary" for "Wiktionary (English), extracted by …").
pub fn pack_work_name(pack: &PackView) -> String {
    pack.name
        .split([',', '('])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&pack.name)
        .to_string()
}

/// An encyclopedia article read from a ZIM file. The snapshot date is when the copy was made
/// (cited as the date retrieved); the article's own revision date is unknown unless the file
/// says.
#[allow(clippy::too_many_arguments)]
pub fn article(
    pack: &PackView,
    work_name: &str,
    publisher: Option<&str>,
    title: &str,
    sections: &[csm::ArticleSection],
    url: Option<&str>,
    snapshot: Option<&str>,
    today: &str,
) -> EntrySource {
    let date_line = snapshot
        .map(|d| format!("Snapshot date: {d} (the date of the offline copy; the article's own revision date is not in the file)."))
        .unwrap_or_default();
    let mut text = header(
        title,
        &format!("{} ({})", work_name, pack.name),
        &pack.licence,
        &pack.attribution,
        url,
        &date_line,
        today,
    );
    for s in sections {
        if let Some(h) = &s.heading {
            text.push_str(&format!("\n{h}\n"));
        }
        for p in &s.paragraphs {
            text.push_str(p);
            text.push_str("\n\n");
        }
    }
    let retrieved = snapshot.filter(|d| d.len() == 10).map(str::to_string);
    EntrySource {
        kind: SourceKind::EncyclopediaEntry,
        fields: SourceFields {
            title: Some(title.to_string()),
            container_title: Some(work_name.to_string()),
            publisher: publisher.map(str::to_string),
            url: url.map(str::to_string),
            retrieved,
            ..SourceFields::default()
        },
        file_name: format!("{} ({} article).txt", safe_name(title), safe_name(work_name)),
        text,
    }
}
