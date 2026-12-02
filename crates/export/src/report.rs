//! The citation verification report: every citation's six steps, what needs attention and how
//! to fix it, and the reference list, in Markdown or HTML. It reports the check as it stands;
//! it is not a certificate.

use csm::{CitationCheck, FindingSeverity, ReferenceEntry, StepStatus};

use crate::html::esc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Markdown,
    Html,
}

fn mark(s: StepStatus) -> &'static str {
    match s {
        StepStatus::Done => "\u{2713}",
        StepStatus::Attention | StepStatus::Problem => "!",
        StepStatus::Waiting => "\u{25CB}",
    }
}

fn word(s: StepStatus) -> &'static str {
    match s {
        StepStatus::Done => "done",
        StepStatus::Attention => "needs attention",
        StepStatus::Problem => "problem",
        StepStatus::Waiting => "waiting",
    }
}

fn md_italic(e: &ReferenceEntry) -> String {
    e.runs
        .iter()
        .map(|r| {
            if r.italic && !r.text.trim().is_empty() {
                format!("*{}*", r.text)
            } else {
                r.text.clone()
            }
        })
        .collect()
}

fn html_runs(e: &ReferenceEntry) -> String {
    e.runs
        .iter()
        .map(|r| {
            if r.italic {
                format!("<em>{}</em>", esc(&r.text))
            } else {
                esc(&r.text)
            }
        })
        .collect()
}

/// Write the report. `project` names the project or paper in the heading.
pub fn citation_report(
    project: &str,
    check: &CitationCheck,
    refs: &[ReferenceEntry],
    fmt: ReportFormat,
) -> String {
    match fmt {
        ReportFormat::Markdown => markdown(project, check, refs),
        ReportFormat::Html => html(project, check, refs),
    }
}

fn summary(check: &CitationCheck) -> String {
    let problems = check
        .findings
        .iter()
        .filter(|f| f.severity == FindingSeverity::Problem)
        .count();
    format!(
        "{} citations checked in {}. {} with all six steps done; {} waiting for your relevance decision; {} problem{} to fix.",
        check.units.len(),
        check.style.label(),
        check.fully_checked,
        check.waiting_for_you,
        problems,
        if problems == 1 { "" } else { "s" }
    )
}

const LEGEND: &str = "\u{2713} done \u{00B7} ! needs attention or a fix \u{00B7} \u{25CB} waiting. \
Steps: 1 source identified, 2 metadata verified, 3 evidence extracted, 4 evidence linked to a claim, \
5 relevance reviewed (yours alone), 6 formatting validated.";

fn markdown(project: &str, check: &CitationCheck, refs: &[ReferenceEntry]) -> String {
    let mut s = format!(
        "# Citation check: {project}\n\n{}\n\n{LEGEND}\n\n",
        summary(check)
    );
    if !check.findings.is_empty() {
        s.push_str("## What to fix\n\n");
        for f in &check.findings {
            let sev = if f.severity == FindingSeverity::Problem {
                "Problem"
            } else {
                "Attention"
            };
            s.push_str(&format!("- **{sev}:** {} *Fix:* {}\n", f.message, f.fix));
        }
        s.push('\n');
    }
    s.push_str("## Citations\n\n| Claim or citation | Cited as | 1 | 2 | 3 | 4 | 5 | 6 |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for u in &check.units {
        let what = u
            .claim_text
            .clone()
            .or_else(|| u.evidence_text.clone())
            .unwrap_or_else(|| "(citation in the paper)".into())
            .replace('|', "\\|");
        let marks: Vec<&str> = u.steps.iter().map(|st| mark(st.status)).collect();
        s.push_str(&format!(
            "| {what} | {} | {} |\n",
            u.in_text.clone().unwrap_or_default().replace('|', "\\|"),
            marks.join(" | ")
        ));
    }
    s.push_str("\n### Details\n\n");
    for (i, u) in check.units.iter().enumerate() {
        s.push_str(&format!(
            "{}. {}\n",
            i + 1,
            u.claim_text
                .as_deref()
                .or(u.in_text.as_deref())
                .unwrap_or("Citation")
        ));
        for st in &u.steps {
            s.push_str(&format!(
                "   - {} {} ({}): {}\n",
                mark(st.status),
                st.name,
                word(st.status),
                st.detail
            ));
        }
    }
    s.push_str("\n## References\n\n");
    for e in refs.iter().filter(|e| e.listed) {
        let n = e.number.map(|n| format!("[{n}] ")).unwrap_or_default();
        let miss = if e.missing.is_empty() {
            String::new()
        } else {
            format!(" *(missing: {})*", e.missing.join(", "))
        };
        s.push_str(&format!("- {n}{}{miss}\n", md_italic(e)));
    }
    s
}

fn html(project: &str, check: &CitationCheck, refs: &[ReferenceEntry]) -> String {
    let mut s = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Citation check: {p}</title><style>\
         body{{font-family:Georgia,'Times New Roman',serif;background:#f6f1e7;color:#1f1d1a;max-width:52rem;margin:2rem auto;padding:0 1rem;line-height:1.5}}\
         h1,h2{{color:#1d3557}} table{{border-collapse:collapse;width:100%}} td,th{{border-bottom:1px solid #d8cfbf;padding:.3rem .5rem;text-align:left;vertical-align:top}}\
         .done{{color:#2d6a4f}} .attention,.problem{{color:#9a3412;font-weight:bold}} .waiting{{color:#5c574f}}\
         .ref{{padding-left:2em;text-indent:-2em}} .missing{{color:#9a3412}}</style></head><body>\n\
         <h1>Citation check: {p}</h1>\n<p>{}</p>\n<p><small>{}</small></p>\n",
        esc(&summary(check)),
        esc(LEGEND),
        p = esc(project)
    );
    if !check.findings.is_empty() {
        s.push_str("<h2>What to fix</h2>\n<ul>\n");
        for f in &check.findings {
            let (cls, sev) = if f.severity == FindingSeverity::Problem {
                ("problem", "Problem")
            } else {
                ("attention", "Attention")
            };
            s.push_str(&format!(
                "<li><span class=\"{cls}\">{sev}:</span> {} <em>Fix:</em> {}</li>\n",
                esc(&f.message),
                esc(&f.fix)
            ));
        }
        s.push_str("</ul>\n");
    }
    s.push_str(
        "<h2>Citations</h2>\n<table><tr><th>Claim or citation</th><th>Cited as</th><th>Steps</th></tr>\n",
    );
    for u in &check.units {
        let what = u
            .claim_text
            .clone()
            .or_else(|| u.evidence_text.clone())
            .unwrap_or_else(|| "(citation in the paper)".into());
        let steps: String = u
            .steps
            .iter()
            .map(|st| {
                let cls = word(st.status).replace(' ', "-").replace("needs-", "");
                format!(
                    "<div class=\"{cls}\" title=\"{}\">{} {} \u{2014} {}</div>",
                    esc(word(st.status)),
                    mark(st.status),
                    esc(&st.name),
                    esc(&st.detail)
                )
            })
            .collect();
        s.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{steps}</td></tr>\n",
            esc(&what),
            esc(u.in_text.as_deref().unwrap_or(""))
        ));
    }
    s.push_str("</table>\n<h2>References</h2>\n");
    for e in refs.iter().filter(|e| e.listed) {
        let n = e.number.map(|n| format!("[{n}] ")).unwrap_or_default();
        let miss = if e.missing.is_empty() {
            String::new()
        } else {
            format!(
                " <span class=\"missing\">(missing: {})</span>",
                esc(&e.missing.join(", "))
            )
        };
        s.push_str(&format!("<p class=\"ref\">{n}{}{miss}</p>\n", html_runs(e)));
    }
    s.push_str("</body></html>\n");
    s
}

/// The citation verification report as report blocks, for the instructor PDF: the summary,
/// what to fix, each citation with its six steps in words, and the reference list.
pub fn citation_report_blocks(
    project: &str,
    check: &CitationCheck,
    refs: &[ReferenceEntry],
) -> Vec<crate::ReportBlock> {
    use crate::ReportBlock as B;
    let mut b = vec![
        B::Heading {
            level: 1,
            text: format!("Citation check: {project}"),
        },
        B::Paragraph {
            text: summary(check),
        },
        B::Paragraph {
            text: "Steps: 1 source identified, 2 metadata verified, 3 evidence extracted, 4 evidence linked to a claim, 5 relevance reviewed (the student's decision alone), 6 formatting validated. This reports the check as it stands; it is not a certificate.".into(),
        },
    ];
    if !check.findings.is_empty() {
        b.push(B::Heading {
            level: 2,
            text: "What to fix".into(),
        });
        b.push(B::Bullets {
            items: check
                .findings
                .iter()
                .map(|f| {
                    let sev = if f.severity == FindingSeverity::Problem {
                        "Problem"
                    } else {
                        "Attention"
                    };
                    format!("{sev}: {} Fix: {}", f.message, f.fix)
                })
                .collect(),
        });
    }
    b.push(B::Heading {
        level: 2,
        text: "Citations".into(),
    });
    if check.units.is_empty() {
        b.push(B::Paragraph {
            text: "No citations recorded.".into(),
        });
    }
    for (i, u) in check.units.iter().enumerate() {
        let what = u
            .claim_text
            .clone()
            .or_else(|| u.evidence_text.clone())
            .unwrap_or_else(|| "(citation in the paper)".into());
        b.push(B::Paragraph {
            text: format!(
                "{}. {what}{}",
                i + 1,
                u.in_text
                    .as_deref()
                    .map(|t| format!(" — cited as {t}"))
                    .unwrap_or_default()
            ),
        });
        b.push(B::Bullets {
            items: u
                .steps
                .iter()
                .map(|st| format!("{} {}: {}. {}", st.step, st.name, word(st.status), st.detail))
                .collect(),
        });
    }
    b.push(B::Heading {
        level: 2,
        text: "References".into(),
    });
    let listed: Vec<String> = refs
        .iter()
        .filter(|e| e.listed)
        .map(|e| {
            let n = e.number.map(|n| format!("[{n}] ")).unwrap_or_default();
            let text: String = e.runs.iter().map(|r| r.text.as_str()).collect();
            let miss = if e.missing.is_empty() {
                String::new()
            } else {
                format!(" (missing: {})", e.missing.join(", "))
            };
            format!("{n}{text}{miss}")
        })
        .collect();
    b.push(if listed.is_empty() {
        B::Paragraph {
            text: "No references listed.".into(),
        }
    } else {
        B::Bullets { items: listed }
    });
    b
}
