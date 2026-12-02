//! Whether a word starts with a vowel sound (for "a" or "an"). Spelling rules with the usual
//! exceptions: a silent "h" (an hour), "u" and "eu" read as "you" (a university, a European),
//! "one" (a one-off), and abbreviations read letter by letter (an MRI, a UN report).

/// Some(true) for a vowel sound, Some(false) for a consonant sound, None when unsure.
pub fn vowel_sound(word: &str) -> Option<bool> {
    let w: String = word
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '\'' || *c == '\u{2019}')
        .collect();
    let first = w.chars().next()?;
    if !first.is_alphabetic() {
        return None;
    }
    let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
    let all_upper = letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase());
    if all_upper && read_as_letters(&letters) || letters.len() == 1 {
        // The name of the first letter: "an F", "an MRI", "a UN", "a US".
        return Some(matches!(
            first.to_ascii_uppercase(),
            'A' | 'E' | 'F' | 'H' | 'I' | 'L' | 'M' | 'N' | 'O' | 'R' | 'S' | 'X'
        ));
    }
    let lw = w.to_lowercase();
    const CONSONANT_SOUND: &[&str] = &[
        "uni", "use", "usu", "usa", "uti", "ufo", "uran", "urin", "ure", "uro", "ubiq", "ukr", "ukulele",
        "eu", "ewe", "one", "once", "ouija", "unanim", "uterus", "utopi",
    ];
    const NOT_CONSONANT: &[&str] = &["unin", "unim", "union-", "unid", "uniden", "unill", "unio"];
    const VOWEL_SOUND: &[&str] = &["hour", "honest", "honor", "honour", "heir", "herb"];
    if VOWEL_SOUND.iter().any(|p| lw.starts_with(p)) {
        return Some(true);
    }
    if lw.starts_with("uni") && NOT_CONSONANT.iter().any(|p| lw.starts_with(p)) && !lw.starts_with("union") {
        return Some(true);
    }
    if CONSONANT_SOUND.iter().any(|p| lw.starts_with(p)) {
        // "unless", "until" are fine either way; "us" (the word) never follows "a".
        return Some(false);
    }
    Some(matches!(first.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
}

/// Abbreviations spoken letter by letter: short ones, or ones without a vowel after the first
/// letter (MRI, FBI, NHS). NATO, NASA, UNESCO are read as words.
fn read_as_letters(l: &[char]) -> bool {
    const WORDS: &[&str] = &[
        "NATO", "NASA", "UNESCO", "UNICEF", "AIDS", "COVID", "OPEC", "OFSTED", "FIFA",
    ];
    let s: String = l.iter().collect();
    if WORDS.contains(&s.as_str()) {
        return false;
    }
    l.len() <= 3 || !l[1..].iter().any(|c| matches!(c, 'A' | 'E' | 'I' | 'O' | 'U'))
}

#[cfg(test)]
mod tests {
    use super::vowel_sound;

    #[test]
    fn sounds() {
        for w in [
            "important",
            "hour",
            "honest",
            "MRI",
            "F",
            "NHS",
            "unusual",
            "uninformed",
            "OECD",
        ] {
            assert_eq!(vowel_sound(w), Some(true), "{w}");
        }
        for w in [
            "university",
            "European",
            "one-page",
            "useful",
            "UN",
            "US",
            "NATO",
            "house",
            "unique",
        ] {
            assert_eq!(vowel_sound(w), Some(false), "{w}");
        }
    }
}
