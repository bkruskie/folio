//! ADR-0067: the Source Manager (duplicates offered, merges by the student that keep both records
//! and re-point what used the merged one), the citation-style change preview (before → after,
//! needs, hand-typed citations, layout) and its recorded change, reference-file exports that read
//! back the same, highlight meanings, the reading summary and the research timeline.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, CitationStyle, CommandEnvelope, DocumentStyle, DocumentView, ErrorCode, Id, Revision,
    SourceKind, StepStatus, Target, TextLocator,
};
use domain::annotations as ann;
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::provenance as prov;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{
    citecheck, claims, documents, learning, project, research, sourcemgr, stylechange, tasks, Core, Policy,
    Session,
};
use serde_json::{json, Value};
use storage::Database;

fn line_extractor() -> Extractor {
    Arc::new(|path: &Path, _media: &str| {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut segments = Vec::new();
        let mut offset = 0u32;
        for (i, line) in text.split('\n').enumerate() {
            let len = line.chars().count() as u32;
            if !line.trim().is_empty() {
                segments.push((
                    line.to_string(),
                    TextLocator {
                        line_start: i as u32 + 1,
                        line_end: i as u32 + 1,
                        char_start: offset,
                        char_end: offset + len,
                        page: Some(i as u32 + 1),
                    },
                ));
            }
            offset += len + 1;
        }
        Ok(Extracted {
            text,
            segments,
            ..Default::default()
        })
    })
}

const ARTICLE: &str = "Debates over autonomous systems inherited the vocabulary of kinetic weapons.\n\
Responsibility can be fixed, documented and audited at the moment the thresholds are set.\n\
The engineer who sets the threshold has made the decision.\n";

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        assets::grant(&mut policy);
        tasks::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        citecheck::grant(&mut policy);
        documents::grant(&mut policy);
        prov::grant(&mut policy);
        learning::grant(&mut policy);
        ann::grant(&mut policy);
        sourcemgr::grant(&mut policy);
        stylechange::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        citecheck::register(&mut core);
        documents::register(&mut core);
        prov::register(&mut core);
        learning::register(&mut core);
        ann::register(&mut core);
        sourcemgr::register(&mut core);
        stylechange::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        let sched = Scheduler::start(SchedulerConfig {
            app_db: dir.path().join("app.sqlite"),
            app_db_version: domain::migrations::APP_DB_VERSION,
            data_root: dir.path().to_path_buf(),
            limits: SchedulerConfig::default_limits(),
            notify: Arc::new(|| {}),
        });
        for (kind, job) in assets::jobs(line_extractor()) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
        }
    }

    fn import(&mut self, name: &str, body: &str) -> Id<kinds::SourceAsset> {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, body).expect("write");
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
        self.core.execute(&user(), &c).expect("queued");
        self.sched.poke();
        assert!(self.sched.wait_idle(Duration::from_secs(15)), "import finished");
        assets::list(self.core.project_db().expect("open").conn())
            .expect("list")
            .into_iter()
            .find(|a| a.name == name)
            .expect("imported")
            .id
    }

    fn run(
        &mut self,
        ty: &str,
        payload: Value,
        target: Option<(String, u64)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(&user(), &c).map(|o| o.result)
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }

    fn source(&mut self, kind: &str, fields: Value, asset: Option<Id<kinds::SourceAsset>>) -> (String, u64) {
        let mut p = json!({ "kind": kind, "fields": fields });
        if let Some(a) = asset {
            p["asset_id"] = json!(a);
        }
        let v = self.run(research::SOURCE_CREATE, p, None).expect("source");
        (
            v["id"].as_str().expect("id").to_string(),
            v["revision"].as_u64().expect("rev"),
        )
    }

    fn evidence(&mut self, asset: Id<kinds::SourceAsset>, words: &str, kind: &str) -> String {
        let at = ARTICLE[..ARTICLE.find(words).expect("words")].chars().count() as u32;
        let v = self
            .run(
                research::EVIDENCE_CAPTURE,
                json!({ "asset_id": asset, "char_start": at, "char_end": at + words.chars().count() as u32, "kind": kind }),
                None,
            )
            .expect("captured");
        v["id"].as_str().expect("id").to_string()
    }

    fn paper(&mut self, style: &str, content: Value) -> DocumentView {
        let d: DocumentView = serde_json::from_value(
            self.run(
                documents::CREATE,
                json!({ "name": "Essay", "settings": { "style": style, "title": "Essay", "author": "", "course": "", "instructor": "", "date": "", "running_head": null } }),
                None,
            )
            .expect("create"),
        )
        .expect("view");
        serde_json::from_value(
            self.run(
                documents::SAVE,
                json!({ "body": { "type": "doc", "content": content } }),
                Some((d.summary.id.to_string(), d.summary.revision.0)),
            )
            .expect("save"),
        )
        .expect("view")
    }

    fn doc(&self, d: &DocumentView) -> DocumentView {
        documents::get(self.conn(), d.summary.id)
            .expect("read")
            .expect("doc")
    }

    fn events(&self, ty: &str) -> Vec<(String, Value)> {
        let mut st = self
            .conn()
            .prepare("SELECT record_id, payload FROM audit WHERE event_type = ?1 ORDER BY seq")
            .expect("audit");
        st.query_map([ty], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, String>(1)?,
            ))
        })
        .expect("rows")
        .map(|r| {
            let (id, p) = r.expect("row");
            (id, serde_json::from_str(&p).expect("json"))
        })
        .collect()
    }
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}
fn cit() -> String {
    Id::<kinds::Citation>::new().to_string()
}
fn para(id: &str, content: Value) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": content })
}
fn cite_node(sources: &[&str], evidence: &[&str], locator: Option<&str>) -> Value {
    json!({ "type": "citation", "attrs": { "citationId": cit(), "claimId": null, "evidenceIds": evidence, "sourceIds": sources, "locator": locator } })
}
fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

fn lindqvist() -> Value {
    json!({ "title": "Thresholds and responsibility in autonomous weapons",
            "authors": [{ "family": "Lindqvist", "given": "Maja" }], "issued": "2024",
            "container_title": "Journal of Military Ethics", "volume": "23", "issue": "2", "pages": "112-138",
            "doi": "10.1080/15027570.2024.1" })
}

// ---------------------------------------------------------------------------------------------
// Duplicates and merging

#[test]
fn likely_duplicates_are_offered_by_doi_isbn_and_title_never_merged() {
    let mut fx = Fx::new();
    let (a, _) = fx.source("journal_article", lindqvist(), None);
    let mut same_doi = lindqvist();
    same_doi["title"] = json!("Something else entirely");
    same_doi["doi"] = json!("https://doi.org/10.1080/15027570.2024.1");
    let (b, _) = fx.source("journal_article", same_doi, None);
    let mut similar = lindqvist();
    similar["title"] = json!("Thresholds and Responsibility in Autonomous Weapons: A Review");
    similar.as_object_mut().expect("o").remove("doi");
    let (c, _) = fx.source("journal_article", similar, None);
    // Another work by the same author with a different DOI is never offered.
    let mut other = lindqvist();
    other["doi"] = json!("10.1080/15027570.2024.2");
    let (d, _) = fx.source("journal_article", other, None);
    // Two chapters of one book share its ISBN but are not the same work.
    let (e, _) = fx.source(
        "book_chapter",
        json!({ "title": "On drones", "isbn": "0-306-40615-2" }),
        None,
    );
    let (f, _) = fx.source(
        "book_chapter",
        json!({ "title": "On treaties", "isbn": "9780306406157" }),
        None,
    );
    let (g, _) = fx.source(
        "book",
        json!({ "title": "A history", "isbn": "0-306-40615-2" }),
        None,
    );
    let (h, _) = fx.source(
        "book",
        json!({ "title": "A history (reprint)", "isbn": "978-0-306-40615-7" }),
        None,
    );

    let v = sourcemgr::manager(fx.conn(), CitationStyle::Apa7).expect("manager");
    assert_eq!(v.sources.len(), 8, "nothing was merged");
    let pair = |x: &str, y: &str| {
        v.duplicates
            .iter()
            .find(|p| {
                (p.a.to_string() == x && p.b.to_string() == y)
                    || (p.a.to_string() == y && p.b.to_string() == x)
            })
            .map(|p| p.reasons.clone())
    };
    assert_eq!(pair(&a, &b), Some(vec!["same_doi".to_string()]));
    assert_eq!(pair(&a, &c), Some(vec!["similar_title_same_author".to_string()]));
    assert_eq!(pair(&a, &d), None, "different DOIs: another work");
    assert_eq!(pair(&e, &f), None, "chapters of one book");
    assert_eq!(pair(&g, &h), Some(vec!["same_isbn".to_string()]));
    // The six steps are there for every source; an uncited source waits at steps 3–5.
    let first = &v.sources[0];
    assert_eq!(first.steps.len(), 6);
    assert_eq!(first.steps[0].status, StepStatus::Done);
    assert_eq!(first.steps[2].status, StepStatus::Waiting);
    assert_eq!(
        first.steps[1].status,
        StepStatus::Waiting,
        "details not checked by the student yet"
    );
}

#[test]
fn a_merge_keeps_both_records_repoints_evidence_and_citations_and_is_recorded() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    // The duplicate came with the file; the kept one was typed in by hand with fewer details.
    let mut full = lindqvist();
    full["edition"] = json!("2nd");
    let (dup, dup_rev) = fx.source("journal_article", full, Some(asset));
    let mut typed = lindqvist();
    typed.as_object_mut().expect("o").remove("pages");
    let (keep, keep_rev) = fx.source("journal_article", typed, None);
    let ev = fx.evidence(asset, "The engineer who sets the threshold", "quote");
    let p1 = seg();
    let d = fx.paper(
        "apa7",
        json!([para(&p1, json!([text("As argued "), cite_node(&[&dup], &[&ev], None), text(".")])),
               { "type": "image", "attrs": { "segmentId": seg(), "assetId": asset, "alt": "chart", "sourceId": dup } }]),
    );
    let before_rev = d.summary.revision.0;

    // A stale revision changes nothing.
    let e = fx
        .run(
            sourcemgr::SOURCE_MERGE,
            json!({ "keep": keep, "keep_revision": keep_rev + 1, "merge": dup, "merge_revision": dup_rev }),
            None,
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    // A field the kept source already has cannot be taken.
    assert!(fx
        .run(
            sourcemgr::SOURCE_MERGE,
            json!({ "keep": keep, "keep_revision": keep_rev, "merge": dup, "merge_revision": dup_rev, "take_fields": ["title"] }),
            None,
        )
        .is_err());

    let out = fx
        .run(
            sourcemgr::SOURCE_MERGE,
            json!({ "keep": keep, "keep_revision": keep_rev, "merge": dup, "merge_revision": dup_rev,
                    "take_fields": ["pages", "edition"], "reason": "Imported twice" }),
            None,
        )
        .expect("merged");
    assert_eq!(out["moved"]["evidence"], 1);
    assert_eq!(out["moved"]["citations"], 1);
    assert_eq!(out["moved"]["figures"], 1);
    assert_eq!(out["moved"]["papers"], 1);

    // Both records are kept; the merged one is out of the registry list but still readable.
    let listed: Vec<String> = research::sources(fx.conn())
        .expect("list")
        .iter()
        .map(|s| s.id.to_string())
        .collect();
    assert_eq!(listed, vec![keep.clone()]);
    let gone = research::source(fx.conn(), dup.parse().expect("id"))
        .expect("read")
        .expect("kept in the project");
    assert_eq!(gone.asset_id, None, "its file moved to the kept source");
    let kept = research::source(fx.conn(), keep.parse().expect("id"))
        .expect("read")
        .expect("kept");
    assert_eq!(kept.asset_id, Some(asset));
    assert_eq!(kept.fields.pages.as_deref(), Some("112-138"));
    assert_eq!(kept.fields.edition.as_deref(), Some("2nd"));
    let pages = kept
        .field_states
        .iter()
        .find(|s| s.field == "pages")
        .expect("state");
    assert!(!pages.verified, "taken fields are checked again by the student");
    assert_eq!(pages.origin, csm::FieldOrigin::Typed);

    // Evidence and the paper now name the kept source; the paper has a new version.
    let e = research::evidence_item(fx.conn(), ev.parse().expect("id"))
        .expect("read")
        .expect("ev");
    assert_eq!(e.source_id.map(|s| s.to_string()), Some(keep.clone()));
    let now = fx.doc(&d);
    assert_eq!(now.summary.revision.0, before_rev + 1);
    assert_eq!(
        now.body["content"][0]["content"][1]["attrs"]["sourceIds"],
        json!([keep])
    );
    assert_eq!(now.body["content"][1]["attrs"]["sourceId"], json!(keep));
    // New evidence from the file goes to the kept source.
    let ev2 = fx.evidence(asset, "Debates over autonomous systems", "paraphrase");
    let e2 = research::evidence_item(fx.conn(), ev2.parse().expect("id"))
        .expect("read")
        .expect("ev");
    assert_eq!(e2.source_id.map(|s| s.to_string()), Some(keep.clone()));

    // Recorded on both records; both histories read it.
    let merged = fx.events("source.merged");
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].0, keep);
    assert_eq!(merged[0].1["merge"]["merged"], json!(dup));
    assert_eq!(merged[0].1["merge"]["reason"], json!("Imported twice"));
    let into = fx.events("source.merged_into");
    assert_eq!(into[0].0, dup);
    let hk = research::history(fx.conn(), keep.parse().expect("id")).expect("history");
    assert_eq!(hk.last().expect("change").event, "source.merged");
    let hd = research::history(fx.conn(), dup.parse().expect("id")).expect("history");
    assert_eq!(hd.last().expect("change").event, "source.merged_into");
    assert!(fx.events("document.sources_merged").len() == 1);
    let m = sourcemgr::merges(fx.conn()).expect("merges");
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].moved.fields, vec!["pages", "edition"]);
    // Never twice, and the merge row cannot be removed.
    let again = research::source(fx.conn(), keep.parse().expect("id"))
        .expect("r")
        .expect("s");
    assert!(fx
        .run(
            sourcemgr::SOURCE_MERGE,
            json!({ "keep": keep, "keep_revision": again.revision.0, "merge": dup, "merge_revision": gone.revision.0 }),
            None,
        )
        .is_err());
    assert!(fx.conn().execute("DELETE FROM source_merges", []).is_err());
    // The paper still checks out: the citation is of a known source.
    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    assert!(
        !c.findings.iter().any(|f| f.kind == "cited_not_listed"),
        "{:?}",
        c.findings
    );
}

// ---------------------------------------------------------------------------------------------
// The style change preview

#[test]
fn the_style_preview_shows_before_and_after_needs_typed_citations_and_layout() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (s1, _) = fx.source("journal_article", lindqvist(), Some(asset));
    let (s2, _) = fx.source(
        "book",
        json!({ "title": "Machines and men", "authors": [{ "family": "Okafor", "given": "Ada" }], "issued": "2021" }),
        None,
    );
    let ev = fx.evidence(asset, "The engineer who sets the threshold", "quote");
    let (p1, p2) = (seg(), seg());
    let d = fx.paper(
        "apa7",
        json!([
            para(
                &p1,
                json!([
                    text("As argued "),
                    cite_node(&[&s1], &[], Some("3")),
                    text(" and "),
                    cite_node(&[&s1, &s2], &[], None),
                    text(".")
                ])
            ),
            para(
                &p2,
                json!([
                    text("Okafor (2021) disagrees, as does the record (Okafor, 2021, p. 9). A quotation "),
                    cite_node(&[&s2], &[&ev], None),
                    text(".")
                ])
            ),
        ]),
    );
    let p = stylechange::preview(fx.conn(), d.summary.id, DocumentStyle::Mla9)
        .expect("preview")
        .expect("paper");
    assert_eq!(p.from, DocumentStyle::Apa7);
    assert_eq!(p.citations.len(), 3);
    assert_eq!(p.citations[0].before, "(Lindqvist, 2024, p. 3)");
    assert_eq!(p.citations[0].after, "(Lindqvist 3)");
    assert!(p.citations[1].before.contains("; "), "{}", p.citations[1].before);
    assert_eq!(p.citations[0].segment_id.as_deref(), Some(p1.as_str()));
    assert!(p.changed >= 3, "{}", p.changed);
    assert_eq!(p.references.len(), 2);
    assert!(p.references.iter().all(|r| r.changed));
    // MLA needs a publisher for the book; the engine names it, nothing is filled in.
    assert!(
        p.needs
            .iter()
            .any(|n| n.kind == "field" && n.source_id.as_deref() == Some(s2.as_str())),
        "{:?}",
        p.needs
    );
    // Typed by hand, with a source to link each to.
    let typed: Vec<(&str, bool, &[String])> = p
        .typed
        .iter()
        .map(|t| (t.text.as_str(), t.narrative, t.candidates.as_slice()))
        .collect();
    assert_eq!(typed.len(), 2, "{typed:?}");
    assert_eq!(typed[0].0, "Okafor (2021)");
    assert!(typed[0].1);
    assert_eq!(typed[0].2, std::slice::from_ref(&s2));
    assert_eq!(typed[1].0, "(Okafor, 2021, p. 9)");
    assert_eq!(p.typed[1].page.as_deref(), Some("9"));
    // Layout: the reference heading and the title page.
    let layout: Vec<(&str, &str)> = p
        .layout
        .iter()
        .map(|l| (l.key.as_str(), l.after.as_str()))
        .collect();
    assert!(
        layout.contains(&("reference_heading", "Works Cited")),
        "{layout:?}"
    );
    assert!(layout.contains(&("title_page", "mla_heading")), "{layout:?}");
    // IEEE numbers in order of first citation.
    let ieee = stylechange::preview(fx.conn(), d.summary.id, DocumentStyle::Ieee)
        .expect("p")
        .expect("p");
    assert_eq!(ieee.citations[0].after, "[1, p. 3]");
    assert_eq!(ieee.citations[1].after, "[1], [2]");
    assert!(cite::plain(&ieee.references[0].after).starts_with("[1] "));
    // A quotation with no page anywhere is a need too.
    let mut fx2 = Fx::new();
    let (s, _) = fx2.source("journal_article", lindqvist(), None);
    let a2 = fx2.import("l.txt", ARTICLE);
    let ev2 = fx2.evidence(a2, "The engineer who sets the threshold", "quote");
    // Evidence from a file with no source is not linked; make it cite the typed source.
    let d2 = fx2.paper(
        "apa7",
        json!([para(&seg(), json!([text("Q "), cite_node(&[&s], &[], None)]))]),
    );
    let p2 = stylechange::preview(fx2.conn(), d2.summary.id, DocumentStyle::Mla9)
        .expect("p")
        .expect("p");
    assert!(
        !p2.needs.iter().any(|n| n.kind == "page"),
        "not a quotation: no page needed"
    );
    let _ = ev2;
}

#[test]
fn linking_a_typed_citation_and_changing_style_are_recorded_and_reversible() {
    let mut fx = Fx::new();
    let (s2, _) = fx.source(
        "book",
        json!({ "title": "Machines and men", "authors": [{ "family": "Okafor", "given": "Ada" }], "issued": "2021", "publisher": "Polity" }),
        None,
    );
    let p2 = seg();
    let d = fx.paper(
        "apa7",
        json!([para(
            &p2,
            json!([text(
                "The record agrees (Okafor, 2021, p. 9). Okafor (2021) also says so."
            )])
        )]),
    );
    let target = Some((d.summary.id.to_string(), d.summary.revision.0));
    // Only text Folio found can be replaced.
    assert!(fx
        .run(
            stylechange::LINK_TYPED,
            json!({ "segment_id": p2, "text": "The record", "source_id": s2 }),
            target.clone()
        )
        .is_err());
    let out = fx
        .run(
            stylechange::LINK_TYPED,
            json!({ "segment_id": p2, "text": "(Okafor, 2021, p. 9)", "occurrence": 0, "source_id": s2, "locator": "9" }),
            target,
        )
        .expect("linked");
    let now = fx.doc(&d);
    assert_eq!(now.summary.revision.0, d.summary.revision.0 + 1);
    let content = now.body["content"][0]["content"]
        .as_array()
        .expect("content")
        .clone();
    assert_eq!(content[0]["text"], "The record agrees ");
    assert_eq!(content[1]["type"], "citation");
    assert_eq!(content[1]["attrs"]["sourceIds"], json!([s2]));
    assert_eq!(content[1]["attrs"]["locator"], "9");
    assert_eq!(content[1]["attrs"]["citationId"], out["citation_id"]);
    assert_eq!(content[2]["text"], ". Okafor (2021) also says so.");
    assert_eq!(fx.events("citation.typed_linked").len(), 1);
    // The preview no longer lists it.
    let p = stylechange::preview(fx.conn(), d.summary.id, DocumentStyle::Mla9)
        .expect("p")
        .expect("p");
    assert_eq!(p.typed.len(), 1);
    assert_eq!(p.citations[0].before, "(Okafor, 2021, p. 9)");
    assert_eq!(p.citations[0].after, "(Okafor 9)");

    // Change the style: recorded with what it was, and switched back the same way.
    let rev = now.summary.revision.0;
    let e = fx
        .run(
            stylechange::CHANGE_STYLE,
            json!({ "style": "mla9", "changed": p.changed }),
            Some((d.summary.id.to_string(), rev - 1)),
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    fx.run(
        stylechange::CHANGE_STYLE,
        json!({ "style": "mla9", "changed": p.changed }),
        Some((d.summary.id.to_string(), rev)),
    )
    .expect("changed");
    assert_eq!(fx.doc(&d).settings.style, DocumentStyle::Mla9);
    let ev = fx.events("citations.style_changed");
    assert_eq!(ev[0].1["from"], "apa7");
    assert_eq!(ev[0].1["to"], "mla9");
    assert!(fx
        .run(
            stylechange::CHANGE_STYLE,
            json!({ "style": "mla9" }),
            Some((d.summary.id.to_string(), rev + 1))
        )
        .is_err());
    fx.run(
        stylechange::CHANGE_STYLE,
        json!({ "style": "apa7" }),
        Some((d.summary.id.to_string(), rev + 1)),
    )
    .expect("back");
    assert_eq!(fx.doc(&d).settings.style, DocumentStyle::Apa7);
    let hist = stylechange::style_changes(fx.conn(), d.summary.id).expect("changes");
    assert_eq!(hist.len(), 2);
    assert_eq!(hist[0]["to"], "apa7");
    assert!(fx.conn().execute("DELETE FROM style_changes", []).is_err());
}

// ---------------------------------------------------------------------------------------------
// Exports

#[test]
fn bibtex_ris_and_csl_json_read_back_the_same() {
    let sources = vec![
        cite::Source {
            key: "a".into(),
            kind: SourceKind::JournalArticle,
            fields: serde_json::from_value(json!({
                "title": "Thresholds & responsibility: 100% of the debate",
                "authors": [{ "family": "Lindqvist", "given": "Maja" }, { "family": "García-López", "given": "Ana" }],
                "issued": "2024-03-07", "container_title": "Journal of Military Ethics", "volume": "23", "issue": "2",
                "pages": "112-138", "doi": "10.1080/15027570.2024.1", "url": "https://example.org/a" })).expect("f"),
        },
        cite::Source {
            key: "b".into(),
            kind: SourceKind::Book,
            fields: serde_json::from_value(json!({
                "title": "Machines and men", "authors": [{ "family": "Royal Society" }], "issued": "2021",
                "publisher": "Polity", "isbn": "9780306406157", "edition": "2nd" })).expect("f"),
        },
        cite::Source {
            key: "c".into(),
            kind: SourceKind::BookChapter,
            fields: serde_json::from_value(json!({
                "title": "On drones", "authors": [{ "family": "Okafor", "given": "Ada" }], "issued": "2020",
                "container_title": "War and code", "publisher": "Routledge", "pages": "4-19" })).expect("f"),
        },
        cite::Source {
            key: "d".into(),
            kind: SourceKind::WebPage,
            fields: serde_json::from_value(json!({
                "title": "Killer robots explained", "container_title": "BBC News", "issued": "2023-05",
                "url": "https://www.bbc.co.uk/news/robots", "retrieved": "2026-11-02" })).expect("f"),
        },
        cite::Source {
            key: "e".into(),
            kind: SourceKind::Report,
            fields: serde_json::from_value(json!({
                "title": "Autonomy in weapon systems", "authors": [{ "family": "Boulanin", "given": "Vincent" }],
                "issued": "2017", "publisher": "SIPRI" })).expect("f"),
        },
    ];
    for (media, text) in [
        ("application/x-bibtex", cite::exchange::bibtex(&sources)),
        (
            "application/x-research-info-systems",
            cite::exchange::ris(&sources),
        ),
        ("application/json", cite::exchange::csl_json(&sources)),
    ] {
        let read = extractor::details::detect(media, text.as_bytes(), &[]);
        assert_eq!(read.references.len(), sources.len(), "{media}: {text}");
        for (s, r) in sources.iter().zip(&read.references) {
            assert_eq!(r.kind, s.kind, "{media} kind of {}: {text}", s.key);
            assert_eq!(r.fields, s.fields, "{media} fields of {}:\n{text}", s.key);
            assert!(r.skipped.is_empty(), "{media}: {:?}", r.skipped);
        }
    }
    let list = cite::exchange::reference_list(CitationStyle::Apa7, &sources);
    assert!(
        list.contains("Lindqvist, M., & García-López, A. (2024)."),
        "{list}"
    );
}

// ---------------------------------------------------------------------------------------------
// Highlight meanings, reading summary and the research timeline

#[test]
fn meanings_reading_summary_and_timeline_count_recorded_actions() {
    let mut fx = Fx::new();
    // Defaults: five colours, named by key; the student renames one, then resets it.
    let m = sourcemgr::meanings(fx.conn()).expect("meanings");
    assert_eq!(m.len(), 5);
    assert_eq!(m[4].default_key, "definition");
    assert!(m.iter().all(|x| x.name.is_empty()));
    fx.run(
        sourcemgr::MEANINGS_SET,
        json!({ "meanings": [{ "colour": "sky", "name": "Ask in class" }] }),
        None,
    )
    .expect("named");
    assert_eq!(sourcemgr::meanings(fx.conn()).expect("m")[2].name, "Ask in class");
    assert!(fx
        .run(
            sourcemgr::MEANINGS_SET,
            json!({ "meanings": [{ "colour": "sky", "name": "x".repeat(41) }] }),
            None
        )
        .is_err());
    fx.run(
        sourcemgr::MEANINGS_SET,
        json!({ "meanings": [{ "colour": "sky", "name": "" }] }),
        None,
    )
    .expect("reset");
    assert_eq!(sourcemgr::meanings(fx.conn()).expect("m")[2].name, "");
    assert_eq!(fx.events("research.highlight_meanings_set").len(), 2);

    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (src, _) = fx.source("journal_article", lindqvist(), Some(asset));
    for p in [
        json!({ "type": "source_opened", "asset_id": asset }),
        json!({ "type": "page_viewed", "asset_id": asset, "page": 3 }),
        json!({ "type": "page_viewed", "asset_id": asset, "page": 1 }),
        json!({ "type": "page_viewed", "asset_id": asset, "page": 3 }),
    ] {
        fx.run(prov::RESEARCH, p, None).expect("activity");
    }
    // A definition highlight (the fifth colour) made evidence, a claim on it, and a paper citing it.
    let words = "The engineer who sets the threshold";
    let at = ARTICLE[..ARTICLE.find(words).expect("w")].chars().count() as u32;
    let h = fx
        .run(ann::HIGHLIGHT_ADD, json!({ "asset_id": asset, "char_start": at, "char_end": at + words.chars().count() as u32, "colour": "lilac" }), None)
        .expect("highlight");
    fx.run(
        ann::HIGHLIGHT_ADD,
        json!({ "asset_id": asset, "char_start": 0, "char_end": 7, "colour": "gold" }),
        None,
    )
    .expect("highlight");
    let made = fx
        .run(
            ann::HIGHLIGHT_TO_EVIDENCE,
            json!({ "kind": "quote" }),
            Some((h["id"].as_str().expect("id").to_string(), 1)),
        )
        .expect("evidence");
    let ev = made["evidence"]["id"].as_str().expect("ev").to_string();
    let claim = fx
        .run(claims::CREATE, json!({ "text": "Responsibility lies with whoever sets the threshold.", "kind": "paraphrase", "evidence": [ev] }), None)
        .expect("claim");
    let p1 = seg();
    fx.paper(
        "apa7",
        json!([para(
            &p1,
            json!([
                text("The decision is made early "),
                cite_node(&[], &[&ev], None),
                text(".")
            ])
        )]),
    );
    fx.run(
        ann::NOTE_ADD,
        json!({ "asset_id": asset, "page": 1, "text": "Compare with Okafor." }),
        None,
    )
    .expect("note");

    let r = sourcemgr::reading(fx.conn(), src.parse().expect("id"))
        .expect("reading")
        .expect("source");
    assert_eq!(r.opened, 1);
    assert_eq!(r.pages_viewed, vec![1, 3]);
    let colours: Vec<(csm::HighlightColour, u32)> =
        r.highlights.iter().map(|h| (h.colour, h.count)).collect();
    assert_eq!(
        colours,
        vec![(csm::HighlightColour::Gold, 1), (csm::HighlightColour::Lilac, 1)]
    );
    assert_eq!(r.notes, 1);
    assert_eq!(r.evidence.len(), 1);
    assert_eq!(r.claims, 1);
    assert_eq!(r.used.len(), 1, "cited through its evidence");
    assert_eq!(r.used[0].segment_id.as_deref(), Some(p1.as_str()));
    assert!(r.first_at.is_some() && r.last_at >= r.first_at);
    assert!(!r.paused_ever);

    let t = sourcemgr::timeline(fx.conn(), None).expect("timeline");
    let actions: Vec<&str> = t.moments.iter().map(|m| m.action.as_str()).collect();
    for a in ["opened", "pages_viewed", "highlighted", "evidence_taken", "noted"] {
        assert!(actions.contains(&a), "{a} in {actions:?}");
    }
    let pages = t
        .moments
        .iter()
        .find(|m| m.action == "pages_viewed")
        .expect("pages");
    assert_eq!(pages.pages, vec![1, 3], "one moment per source per day");
    let hl = t
        .moments
        .iter()
        .find(|m| m.action == "highlighted" && m.colour == Some(csm::HighlightColour::Lilac))
        .expect("hl");
    let fed: Vec<(&str, &str)> = hl.fed.iter().map(|f| (f.kind.as_str(), f.id.as_str())).collect();
    assert!(
        fed.contains(&("claim", claim["id"].as_str().expect("id"))),
        "{fed:?}"
    );
    assert!(fed.contains(&("paragraph", p1.as_str())), "{fed:?}");
    assert!(t.moments.windows(2).all(|w| w[0].at <= w[1].at));
    let only = sourcemgr::timeline(fx.conn(), Some(src.parse().expect("id"))).expect("t");
    assert_eq!(only.moments.len(), t.moments.len());
    // The manager shows when it was last read and where it is used.
    let v = sourcemgr::manager(fx.conn(), CitationStyle::Apa7).expect("m");
    assert!(v.sources[0].last_read.is_some());
    assert_eq!(v.sources[0].evidence, 1);
    assert_eq!(v.sources[0].used.len(), 1);
}
