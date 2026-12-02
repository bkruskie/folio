//! Sentence length and variety per paragraph. Information for the student, never a score of
//! the paper: the grade level is shown as a rough guide only.

use csm::ParagraphStats;

use crate::rules::is_passive;
use crate::text::{syllables, Text, Tk};
use crate::Found;

pub fn run(t: &Text, segment_id: &str, out: &mut Vec<Found>) -> ParagraphStats {
    let lens: Vec<usize> = t.sentences.iter().map(|s| s.words).collect();
    let words: usize = lens.iter().sum();
    for s in &t.sentences {
        if s.words > 40 {
            out.push(Found {
                start: s.start,
                end: s.end,
                rule: "long_sentence".into(),
                message: format!("This sentence has {} words.", s.words),
                suggestions: vec![],
                ..Default::default()
            });
        }
    }
    // Three or more sentences in a row starting with the same word.
    let firsts: Vec<Option<(String, usize, usize)>> = t
        .sentences
        .iter()
        .map(|s| {
            (s.t0..s.t1)
                .find(|&i| t.toks[i].kind == Tk::Word)
                .map(|i| (t.tok_lower(i), t.toks[i].start, t.toks[i].end))
        })
        .collect();
    let mut run = 1;
    for n in 1..firsts.len() {
        match (&firsts[n], &firsts[n - 1]) {
            (Some(a), Some(b)) if a.0 == b.0 => {
                run += 1;
                if run == 3 {
                    out.push(Found {
                        start: a.1,
                        end: a.2,
                        rule: "sentence_starts".into(),
                        message: format!("Three sentences in a row start with \"{}\".", t.slice(a.1, a.2)),
                        suggestions: vec![],
                        ..Default::default()
                    });
                }
            }
            _ => run = 1,
        }
    }
    if words > 250 {
        if let Some(s) = t.sentences.first() {
            out.push(Found {
                start: s.start,
                end: s.end,
                rule: "long_paragraph".into(),
                message: format!("This paragraph has {words} words."),
                suggestions: vec![],
                ..Default::default()
            });
        }
    }
    let passive: Vec<usize> = (0..t.sentences.len())
        .filter(|&i| is_passive(t, &t.sentences[i]))
        .collect();
    if passive.len() >= 3 && passive.len() * 2 > t.sentences.len() {
        let s = &t.sentences[passive[0]];
        out.push(Found {
            start: s.start,
            end: s.end,
            rule: "passive_share".into(),
            message: format!(
                "{} of {} sentences in this paragraph are in the passive voice.",
                passive.len(),
                t.sentences.len()
            ),
            suggestions: vec![],
            ..Default::default()
        });
    }
    let syl: usize = t
        .toks
        .iter()
        .filter(|k| k.kind == Tk::Word)
        .map(|k| syllables(&t.slice(k.start, k.end)))
        .sum();
    let n_words = t.toks.iter().filter(|k| k.kind == Tk::Word).count();
    let grade = (words >= 30 && !lens.is_empty() && n_words > 0).then(|| {
        let g = 0.39 * (words as f32 / lens.len() as f32) + 11.8 * (syl as f32 / n_words as f32) - 15.59;
        (g.max(0.0) * 10.0).round() / 10.0
    });
    ParagraphStats {
        segment_id: segment_id.to_string(),
        sentences: lens.len() as u32,
        words: words as u32,
        average_sentence_words: if lens.is_empty() {
            0.0
        } else {
            ((words as f32 / lens.len() as f32) * 10.0).round() / 10.0
        },
        longest_sentence_words: lens.iter().copied().max().unwrap_or(0) as u32,
        grade_level: grade,
    }
}
