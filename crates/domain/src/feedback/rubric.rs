//! Rubrics (instructor feedback, ADR-0070): criteria with levels and points, custom fields, and
//! templates. The instructor chooses every level and types every value; Folio only checks the
//! shape, adds up the points the instructor chose and drafts criteria from the assignment's
//! instructions by a plain, deterministic split that the instructor then edits. Folio never
//! scores a paper.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most criteria in one rubric.
pub const MAX_CRITERIA: usize = 40;
/// Most levels in one criterion.
pub const MAX_LEVELS: usize = 10;
/// Most custom fields.
pub const MAX_FIELDS: usize = 20;
/// Most passages linked to one criterion.
pub const MAX_PASSAGES: usize = 20;
/// Longest name or label.
pub const MAX_LABEL: usize = 200;
/// Longest description, comment or text field.
pub const MAX_TEXT: usize = 4_000;
/// Points are kept within this range (either sign).
pub const MAX_POINTS: f64 = 10_000.0;

/// A rubric: what is assessed, the levels for each criterion, and the instructor's own fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Rubric {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub criteria: Vec<Criterion>,
    #[serde(default)]
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Criterion {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub levels: Vec<Level>,
    /// The level the instructor chose (none: not yet assessed).
    #[serde(default)]
    pub chosen: Option<String>,
    /// The instructor's words on this criterion.
    #[serde(default)]
    pub comment: String,
    /// Where the paper addresses this criterion (the instructor's links).
    #[serde(default)]
    pub passages: Vec<PassageLink>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Level {
    pub id: String,
    pub label: String,
    pub points: f64,
    #[serde(default)]
    pub description: String,
}

/// A passage of the paper a criterion points to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassageLink {
    pub segment_id: String,
    #[serde(default)]
    pub quote: String,
}

/// What a custom field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Checkbox,
}

/// A field the instructor adds: an overall comment, a late penalty, a custom score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: FieldKind,
    /// Text: a string; number: a number; checkbox: a boolean; none when left empty.
    #[serde(default)]
    pub value: Value,
    /// A number field that is added to the total (a penalty is a negative number).
    #[serde(default)]
    pub counts: bool,
}

/// The points the instructor chose, added up (never a score Folio gives).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Total {
    /// Points of the levels chosen.
    pub chosen: f64,
    /// The highest level of every criterion, added up.
    pub possible: f64,
    /// Number fields that count, added up.
    pub adjustments: f64,
    /// chosen + adjustments.
    pub total: f64,
    /// Criteria with a level chosen, out of all.
    pub assessed: usize,
    pub criteria: usize,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Rubric {
    /// Check the rubric's shape and tidy its words. The reason is a sentence for the instructor.
    pub fn checked(mut self) -> Result<Rubric, String> {
        self.title = clean(&self.title);
        if chars(&self.title) > MAX_LABEL {
            return Err("A rubric's title can be up to 200 characters.".into());
        }
        if self.criteria.len() > MAX_CRITERIA {
            return Err(format!("A rubric can have up to {MAX_CRITERIA} criteria."));
        }
        if self.fields.len() > MAX_FIELDS {
            return Err(format!("A rubric can have up to {MAX_FIELDS} fields."));
        }
        let mut ids = std::collections::HashSet::new();
        for c in &mut self.criteria {
            if !id_ok(&c.id) || !ids.insert(c.id.clone()) {
                return Err("Every criterion needs its own id.".into());
            }
            c.name = clean(&c.name);
            c.description = clean(&c.description);
            c.comment = clean(&c.comment);
            if c.name.is_empty() {
                return Err("Every criterion needs a name.".into());
            }
            if chars(&c.name) > MAX_LABEL || chars(&c.description) > MAX_TEXT || chars(&c.comment) > MAX_TEXT
            {
                return Err(
                    "A criterion's words are too long (name 200, description and comment 4,000 characters)."
                        .into(),
                );
            }
            if c.levels.len() > MAX_LEVELS {
                return Err(format!("A criterion can have up to {MAX_LEVELS} levels."));
            }
            let mut lv = std::collections::HashSet::new();
            for l in &mut c.levels {
                if !id_ok(&l.id) || !lv.insert(l.id.clone()) {
                    return Err("Every level needs its own id.".into());
                }
                l.label = clean(&l.label);
                l.description = clean(&l.description);
                if l.label.is_empty() || chars(&l.label) > MAX_LABEL || chars(&l.description) > MAX_TEXT {
                    return Err("Every level needs a name (up to 200 characters).".into());
                }
                if !l.points.is_finite() || l.points.abs() > MAX_POINTS {
                    return Err("Points must be a number between -10,000 and 10,000.".into());
                }
            }
            if let Some(ch) = &c.chosen {
                if !c.levels.iter().any(|l| &l.id == ch) {
                    return Err("The chosen level is not one of the criterion's levels.".into());
                }
            }
            if c.passages.len() > MAX_PASSAGES {
                return Err(format!("A criterion can point to up to {MAX_PASSAGES} passages."));
            }
            for p in &mut c.passages {
                if !p.segment_id.starts_with("seg_") || p.segment_id.len() > 64 {
                    return Err("A linked passage must be a passage of the paper.".into());
                }
                p.quote = clean(&p.quote).chars().take(MAX_LABEL).collect();
            }
        }
        for f in &mut self.fields {
            if !id_ok(&f.id) || !ids.insert(f.id.clone()) {
                return Err("Every field needs its own id.".into());
            }
            f.label = clean(&f.label);
            if f.label.is_empty() || chars(&f.label) > MAX_LABEL {
                return Err("Every field needs a name (up to 200 characters).".into());
            }
            f.value = match (f.kind, &f.value) {
                (_, Value::Null) => Value::Null,
                (FieldKind::Text, Value::String(s)) => {
                    let s = clean(s);
                    if chars(&s) > MAX_TEXT {
                        return Err("A text field can be up to 4,000 characters.".into());
                    }
                    Value::String(s)
                }
                (FieldKind::Number, Value::Number(n)) => {
                    let x = n.as_f64().unwrap_or(f64::NAN);
                    if !x.is_finite() || x.abs() > MAX_POINTS {
                        return Err("A number field must be between -10,000 and 10,000.".into());
                    }
                    Value::Number(n.clone())
                }
                (FieldKind::Checkbox, Value::Bool(b)) => Value::Bool(*b),
                _ => return Err(format!("“{}” holds the wrong kind of value.", f.label)),
            };
            if f.counts && f.kind != FieldKind::Number {
                return Err("Only a number field can count towards the total.".into());
            }
        }
        Ok(self)
    }

    /// The same rubric with nothing assessed: no levels chosen, no comments, no passages, empty
    /// fields. What a template keeps.
    pub fn blank(&self) -> Rubric {
        let mut r = self.clone();
        for c in &mut r.criteria {
            c.chosen = None;
            c.comment.clear();
            c.passages.clear();
        }
        for f in &mut r.fields {
            f.value = Value::Null;
        }
        r
    }

    /// The instructor's chosen points added up.
    pub fn total(&self) -> Total {
        let mut t = Total {
            criteria: self.criteria.len(),
            ..Default::default()
        };
        for c in &self.criteria {
            t.possible += c.levels.iter().map(|l| l.points).fold(0.0_f64, f64::max);
            if let Some(l) = c
                .chosen
                .as_ref()
                .and_then(|id| c.levels.iter().find(|l| &l.id == id))
            {
                t.chosen += l.points;
                t.assessed += 1;
            }
        }
        for f in &self.fields {
            if f.counts && f.kind == FieldKind::Number {
                t.adjustments += f.value.as_f64().unwrap_or(0.0);
            }
        }
        t.total = t.chosen + t.adjustments;
        t
    }
}

/// The four levels a drafted criterion starts with (the instructor renames and re-scores them).
fn default_levels() -> Vec<Level> {
    [
        ("excellent", "Excellent", 4.0),
        ("good", "Good", 3.0),
        ("developing", "Developing", 2.0),
        ("beginning", "Beginning", 1.0),
    ]
    .into_iter()
    .map(|(id, label, points)| Level {
        id: id.into(),
        label: label.into(),
        points,
        description: String::new(),
    })
    .collect()
}

/// Words that mark a sentence of instructions as something to be assessed.
const REQUIRE: &[&str] = &[
    "must",
    "should",
    "include",
    "includes",
    "use",
    "cite",
    "provide",
    "explain",
    "discuss",
    "analy",
    "argue",
    "evaluate",
    "compare",
    "describe",
    "support",
    "demonstrate",
    "address",
    "identify",
    "debe",
    "deben",
    "incluir",
    "incluya",
    "usar",
    "use ",
    "citar",
    "cite ",
    "explicar",
    "explique",
    "analizar",
    "analice",
    "argumentar",
    "evaluar",
    "comparar",
    "describir",
    "apoyar",
    "demostrar",
];

fn bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    for p in ["- ", "* ", "• ", "– ", "— "] {
        if let Some(r) = t.strip_prefix(p) {
            return Some(r);
        }
    }
    // "1. ", "2) ", "a) "
    let mut it = t.char_indices();
    let mut end = 0;
    for (i, c) in it.by_ref() {
        if c.is_ascii_digit() || (i == 0 && c.is_ascii_lowercase()) {
            end = i + c.len_utf8();
            continue;
        }
        if end > 0 && (c == '.' || c == ')') {
            let rest = &t[i + 1..];
            if rest.starts_with(' ') {
                return Some(rest);
            }
        }
        break;
    }
    None
}

fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        cur.push(*c);
        let end = matches!(c, '.' | '!' | '?' | ';') && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        if end {
            out.push(std::mem::take(&mut cur));
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A short name for a criterion from a sentence of instructions: up to 80 characters, cut at a
/// word, without the trailing full stop.
fn short(s: &str) -> String {
    let s = s.trim().trim_end_matches(['.', ';', ':']).trim();
    if chars(s) <= 80 {
        return s.to_string();
    }
    let mut out = String::new();
    for w in s.split_whitespace() {
        if chars(&out) + w.chars().count() + 1 > 78 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    format!("{out}…")
}

/// Draft a rubric from the assignment's instructions: each bullet or numbered line, or else each
/// sentence that asks for something ("must", "include", "cite" …), becomes a criterion with four
/// levels (4, 3, 2, 1 points). Deterministic: the same instructions give the same draft. The
/// instructor edits everything; with nothing found, the draft is one criterion to rename.
pub fn draft(instructions: &str) -> Rubric {
    let lines: Vec<&str> = instructions.lines().collect();
    let bullets: Vec<String> = lines
        .iter()
        .filter_map(|l| bullet(l))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let picked: Vec<String> = if bullets.len() >= 2 {
        bullets
    } else {
        sentences(instructions)
            .into_iter()
            .filter(|s| {
                let l = s.to_lowercase();
                REQUIRE.iter().any(|w| l.contains(w))
            })
            .collect()
    };
    let mut criteria: Vec<Criterion> = Vec::new();
    for s in picked.into_iter().take(MAX_CRITERIA) {
        let name = short(&s);
        if name.is_empty() || criteria.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        criteria.push(Criterion {
            id: format!("c{}", criteria.len() + 1),
            name,
            description: if chars(&s) > 80 {
                clean(&s).chars().take(MAX_TEXT).collect()
            } else {
                String::new()
            },
            levels: default_levels(),
            ..Default::default()
        });
    }
    if criteria.is_empty() {
        criteria.push(Criterion {
            id: "c1".into(),
            name: "Criterion 1".into(),
            levels: default_levels(),
            ..Default::default()
        });
    }
    Rubric {
        title: String::new(),
        criteria,
        fields: vec![Field {
            id: "f_overall".into(),
            label: "Overall comment".into(),
            kind: FieldKind::Text,
            value: Value::Null,
            counts: false,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bullets_become_criteria_with_four_levels_and_the_same_text_gives_the_same_draft() {
        let text = "Write a 1,500-word essay on renewable energy.\n\n- Clear thesis in the introduction\n- Use at least five peer-reviewed sources\n2. Cite in APA 7 with page numbers\n";
        let r = draft(text);
        assert_eq!(r.criteria.len(), 3);
        assert_eq!(r.criteria[0].name, "Clear thesis in the introduction");
        assert_eq!(r.criteria[2].name, "Cite in APA 7 with page numbers");
        assert_eq!(r.criteria[0].levels.len(), 4);
        assert_eq!(r.total().possible, 12.0);
        assert_eq!(draft(text), r);
        assert!(r.clone().checked().is_ok());
    }

    #[test]
    fn sentences_that_ask_for_something_are_used_without_bullets() {
        let r = draft("This essay is about energy. You must state a clear thesis. Include a counterargument and cite three sources. Have fun.");
        let names: Vec<&str> = r.criteria.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "You must state a clear thesis",
                "Include a counterargument and cite three sources"
            ]
        );
        let none = draft("");
        assert_eq!(none.criteria.len(), 1);
    }

    #[test]
    fn totals_add_the_instructors_choices_and_counting_fields_only() {
        let mut r = draft("- A\n- B");
        r.criteria[0].chosen = Some("good".into());
        r.fields.push(Field {
            id: "late".into(),
            label: "Late penalty".into(),
            kind: FieldKind::Number,
            value: json!(-1.5),
            counts: true,
        });
        r.fields.push(Field {
            id: "bonus".into(),
            label: "Not counted".into(),
            kind: FieldKind::Number,
            value: json!(9),
            counts: false,
        });
        let r = r.checked().expect("ok");
        let t = r.total();
        assert_eq!(
            (
                t.chosen,
                t.possible,
                t.adjustments,
                t.total,
                t.assessed,
                t.criteria
            ),
            (3.0, 8.0, -1.5, 1.5, 1, 2)
        );
        let b = r.blank();
        assert_eq!(b.criteria[0].chosen, None);
        assert_eq!(b.fields[1].value, Value::Null);
        assert_eq!(b.criteria[0].levels, r.criteria[0].levels);
    }

    #[test]
    fn a_bad_shape_is_refused_with_a_reason() {
        let mut r = draft("- A\n- B");
        r.criteria[0].chosen = Some("nope".into());
        assert!(r.clone().checked().expect_err("refused").contains("chosen level"));
        r.criteria[0].chosen = None;
        r.criteria[1].id = r.criteria[0].id.clone();
        assert!(r.clone().checked().is_err());
        let mut r = draft("- A\n- B");
        r.fields.push(Field {
            id: "x".into(),
            label: "Done".into(),
            kind: FieldKind::Checkbox,
            value: json!("yes"),
            counts: false,
        });
        assert!(r.clone().checked().expect_err("refused").contains("wrong kind"));
        let mut r = draft("- A\n- B");
        r.criteria[0].levels[0].points = f64::INFINITY;
        assert!(r.checked().is_err());
    }
}
