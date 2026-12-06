//! Layout in the paper (ADR-0047): every formatting feature is kept exactly and checked by the
//! core, older papers are unchanged, and formatting is recorded as formatting, never as
//! authorship.

use csm::{kinds, Actor, CommandEnvelope, DocumentView, ErrorCode, Id, Revision, SegmentChange, Target};
use domain::migrations::APP;
use domain::{claims, documents, project, research, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

struct Fx {
    _dir: tempfile::TempDir,
    core: Core,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn para(id: &str, text: &str) -> Value {
    if text.is_empty() {
        return json!({ "type": "paragraph", "attrs": { "segmentId": id } });
    }
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": text }] })
}

fn doc(blocks: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": blocks })
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        documents::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        documents::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut c = Fx {
            _dir: dir,
            core,
            project: id,
        };
        c.open();
        c
    }
    fn open(&mut self) {
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: self.project.to_string(),
            expected_revision: None,
        });
        project::open(&mut self.core, &user(), &open).expect("open");
    }
    fn run(
        &mut self,
        who: &Session,
        ty: &str,
        payload: Value,
        target: Option<(String, u64)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }
    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }
    fn create(&mut self, name: &str) -> DocumentView {
        serde_json::from_value(
            self.run(&user(), documents::CREATE, json!({ "name": name }), None)
                .expect("create"),
        )
        .expect("view")
    }
    fn save(
        &mut self,
        d: &DocumentView,
        body: Value,
        origins: Value,
    ) -> Result<DocumentView, csm::ErrorEnvelope> {
        self.run(
            &user(),
            documents::SAVE,
            json!({ "body": body, "origins": origins }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .map(|v| serde_json::from_value(v).expect("view"))
    }
    fn changes(&self, d: &DocumentView, segment: &str) -> Vec<SegmentChange> {
        documents::segment_history(self.conn(), d.summary.id, segment)
            .expect("history")
            .versions
            .into_iter()
            .map(|v| v.change)
            .collect()
    }
}

impl Fx {
    fn events(&self, ty: &str) -> Vec<Value> {
        let mut st = self
            .conn()
            .prepare("SELECT payload FROM audit WHERE event_type = ?1 ORDER BY rowid")
            .expect("audit");
        let rows = st
            .query_map([ty], |r| r.get::<_, String>(0))
            .expect("rows")
            .map(|p| serde_json::from_str(&p.expect("row")).expect("json"))
            .collect();
        rows
    }
    fn set_settings(
        &mut self,
        d: &DocumentView,
        settings: Value,
    ) -> Result<DocumentView, csm::ErrorEnvelope> {
        self.run(
            &user(),
            documents::SET_SETTINGS,
            json!({ "settings": settings }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .map(|v| serde_json::from_value(v).expect("view"))
    }
}

fn text(t: &str, marks: Value) -> Value {
    json!({ "type": "text", "text": t, "marks": marks })
}

/// A body using every layout feature: formatted text, paragraph settings, styles, lists, a
/// table with merged and shaded cells, a section break with its page setup, contents lists,
/// a rule, a bookmark and cross-references.
fn rich(ids: &[String]) -> Value {
    let (a, h, l, li, lp, t, r, c1, c2, cp1, cp2, sb, toc, hr, x) = (
        &ids[0], &ids[1], &ids[2], &ids[3], &ids[4], &ids[5], &ids[6], &ids[7], &ids[8], &ids[9], &ids[10],
        &ids[11], &ids[12], &ids[13], &ids[14],
    );
    doc(vec![
        json!({ "type": "tableOfContents", "attrs": { "segmentId": toc, "kind": "contents", "levels": 3, "title": "Contents" } }),
        json!({ "type": "heading", "attrs": { "segmentId": h, "level": 5, "textAlign": "center", "bookmark": "methods" },
                "content": [text("Methods", json!([]))] }),
        json!({ "type": "paragraph", "attrs": { "segmentId": a, "textAlign": "justify", "lineHeight": 1.15, "spaceBefore": 6, "spaceAfter": 12,
                "indentLeft": 18, "indentRight": 0, "indentFirst": -18, "keepNext": true, "keepLines": false, "pageBreakBefore": false,
                "widowControl": true, "styleId": "abstract", "tabs": [72, 144] },
                "content": [
                    text("Big", json!([{ "type": "textStyle", "attrs": { "fontFamily": "arial", "fontSize": 14.5, "color": "#2e5a88" } }])),
                    text(" H2O", json!([{ "type": "subscript" }, { "type": "strike" }])),
                    text(" x2", json!([{ "type": "superscript" }, { "type": "smallCaps" }, { "type": "highlight", "attrs": { "color": "#f5df9e" } }])),
                    text(" site", json!([{ "type": "link", "attrs": { "href": "https://example.org", "target": "_blank", "rel": null, "class": null } }])),
                    { "type": "crossRef", "attrs": { "targetId": t, "show": "label" } },
                    { "type": "crossRef", "attrs": { "targetId": h, "show": "page" } },
                ] }),
        json!({ "type": "orderedList", "attrs": { "segmentId": l, "start": 3, "listStyle": "lowerRomanParen", "continueNumbering": false, "type": null },
                "content": [{ "type": "listItem", "attrs": { "segmentId": li }, "content": [para(lp, "Item")] }] }),
        json!({ "type": "table", "attrs": { "segmentId": t, "borders": "all", "borderColor": "#000000", "repeatHeader": true, "tableTitle": "Incidents by year" },
                "content": [{ "type": "tableRow", "attrs": { "segmentId": r }, "content": [
                    { "type": "tableHeader", "attrs": { "segmentId": c1, "colspan": 2, "rowspan": 1, "colwidth": [120, 80], "align": "center", "valign": "middle", "background": "#cde0f3" }, "content": [para(cp1, "Year")] },
                    { "type": "tableCell", "attrs": { "segmentId": c2, "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [para(cp2, "14")] }]}]}),
        json!({ "type": "sectionBreak", "attrs": { "segmentId": sb, "kind": "nextPage",
                "setup": { "orientation": "landscape", "columns": 2, "page_number_format": "lower_roman", "page_number_start": 1,
                           "header": { "left": "{title}", "center": "", "right": "{page}" }, "line_numbers": true } } }),
        json!({ "type": "horizontalRule", "attrs": { "segmentId": hr } }),
        para(x, "After"),
    ])
}

#[test]
fn layout_is_kept_and_checked_and_formatting_is_recorded_as_formatting() {
    let mut fx = Fx::new();
    let d = fx.create("Layout");
    let ids: Vec<String> = (0..15).map(|_| seg()).collect();
    let body = rich(&ids);
    let d = fx
        .save(&d, body.clone(), json!([]))
        .expect("every layout feature is accepted");
    assert_eq!(d.body, body, "kept exactly");
    // An older paper (no layout at all) is still accepted unchanged.
    let old = doc(vec![para(&seg(), "Plain")]);
    let d = fx.save(&d, old.clone(), json!([])).expect("old shape");
    let d = fx.save(&d, body.clone(), json!([])).expect("again");

    // Refusals: each changes nothing.
    let bad = |f: &dyn Fn(&mut Value)| {
        let mut b = body.clone();
        f(&mut b);
        b
    };
    let cases: Vec<(&str, Value)> = vec![
        (
            "unknown mark",
            bad(&|b| b["content"][2]["content"][0]["marks"] = json!([{ "type": "blink" }])),
        ),
        (
            "bad font",
            bad(&|b| b["content"][2]["content"][0]["marks"][0]["attrs"]["fontFamily"] = json!("comic")),
        ),
        (
            "bad size",
            bad(&|b| b["content"][2]["content"][0]["marks"][0]["attrs"]["fontSize"] = json!(11.3)),
        ),
        (
            "bad colour",
            bad(&|b| b["content"][2]["content"][0]["marks"][0]["attrs"]["color"] = json!("red")),
        ),
        (
            "highlight without colour",
            bad(&|b| b["content"][2]["content"][2]["marks"][2]["attrs"] = json!({})),
        ),
        (
            "javascript link",
            bad(&|b| {
                b["content"][2]["content"][3]["marks"][0]["attrs"]["href"] = json!("javascript:alert(1)")
            }),
        ),
        (
            "mark with extra attr",
            bad(&|b| b["content"][2]["content"][1]["marks"][0]["attrs"] = json!({ "x": 1 })),
        ),
        (
            "bad alignment",
            bad(&|b| b["content"][2]["attrs"]["textAlign"] = json!("diagonal")),
        ),
        (
            "bad spacing",
            bad(&|b| b["content"][2]["attrs"]["lineHeight"] = json!(9)),
        ),
        (
            "bad indent",
            bad(&|b| b["content"][2]["attrs"]["indentFirst"] = json!(5000)),
        ),
        (
            "heading style",
            bad(&|b| b["content"][1]["attrs"]["styleId"] = json!("title")),
        ),
        (
            "unknown style",
            bad(&|b| b["content"][2]["attrs"]["styleId"] = json!("fancy")),
        ),
        (
            "bad bookmark",
            bad(&|b| b["content"][1]["attrs"]["bookmark"] = json!("1 two")),
        ),
        (
            "heading 7",
            bad(&|b| b["content"][1]["attrs"]["level"] = json!(7)),
        ),
        (
            "bad numbering",
            bad(&|b| b["content"][3]["attrs"]["listStyle"] = json!("emoji")),
        ),
        (
            "bad border",
            bad(&|b| b["content"][4]["attrs"]["borders"] = json!("wavy")),
        ),
        (
            "bad shading",
            bad(&|b| b["content"][4]["content"][0]["content"][0]["attrs"]["background"] = json!("blue")),
        ),
        (
            "break without kind",
            bad(&|b| b["content"][5]["attrs"]["kind"] = Value::Null),
        ),
        (
            "four columns",
            bad(&|b| b["content"][5]["attrs"]["setup"]["columns"] = json!(4)),
        ),
        (
            "unknown setup field",
            bad(&|b| b["content"][5]["attrs"]["setup"]["bleed"] = json!(1)),
        ),
        (
            "other object attribute",
            bad(&|b| b["content"][6]["attrs"]["setup"] = json!({})),
        ),
        (
            "bad contents kind",
            bad(&|b| b["content"][0]["attrs"]["kind"] = json!("glossary")),
        ),
        (
            "dangling cross-reference",
            bad(&|b| b["content"][2]["content"][4]["attrs"]["targetId"] = json!(seg())),
        ),
    ];
    for (why, b) in cases {
        let e = fx.save(&d, b, json!([])).expect_err(why);
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{why}");
    }
    let again = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    assert_eq!(
        again.summary.revision, d.summary.revision,
        "refusals changed nothing"
    );

    // Formatting only: bold a word, centre a paragraph, change a list's numbering, add a rule.
    let before_history = fx.changes(&d, &ids[0]);
    let mut f = body.clone();
    f["content"][2]["content"][0]["marks"] = json!([{ "type": "bold" }]);
    f["content"][2]["attrs"]["textAlign"] = json!("center");
    f["content"][3]["attrs"]["listStyle"] = json!("upperRoman");
    let rule = seg();
    f["content"]
        .as_array_mut()
        .expect("content")
        .push(json!({ "type": "horizontalRule", "attrs": { "segmentId": rule } }));
    let d = fx
        .save(
            &d,
            f,
            json!([{ "segment_id": ids[0], "origin": { "type": "typed" } }]),
        )
        .expect("formatting");
    assert_eq!(
        fx.changes(&d, &ids[0]),
        before_history,
        "formatting is not authorship: no segment history"
    );
    let ev = fx.events("document.formatted");
    let last = ev.last().expect("a formatting event");
    let passages = last["passages"].as_array().expect("passages");
    let of = |s: &str| passages.iter().find(|p| p["segment_id"] == s).cloned();
    let a = of(&ids[0]).expect("the paragraph");
    assert_eq!(a["attrs"], json!(["textAlign"]));
    assert_eq!(a["marks"], true);
    assert_eq!(of(&ids[2]).expect("the list")["attrs"], json!(["listStyle"]));
    assert_eq!(
        last["layout_added"],
        json!([{ "segment_id": rule, "type": "horizontalRule" }])
    );
    assert_eq!(last["revision"], d.summary.revision.0);

    // A change of words with formatting is an edit (history), and not a mark-only change.
    let mut e = d.body.clone();
    e["content"][2]["content"][0] = text("Bigger", json!([{ "type": "italic" }]));
    let d = fx.save(&d, e, json!([])).expect("edit");
    assert_eq!(fx.changes(&d, &ids[0]).last(), Some(&SegmentChange::Edited));
    let n = fx.events("document.formatted").len();

    // Page setup and styles in the settings: checked, kept, recorded as a layout change.
    let mut settings = serde_json::to_value(&d.settings).expect("settings");
    settings["layout"] = json!({
        "preset": "mla9",
        "page": { "size": "a4", "margin_left": 90, "mirror_margins": true, "columns": 1,
                  "different_first_page": true, "first_header": { "left": "", "center": "", "right": "" },
                  "page_number_format": "upper_roman" },
        "styles": { "normal": { "font": "arial", "size": 11, "line_spacing": 1.5 },
                    "heading1": { "align": "left", "color": "#7a2418", "keep_next": true } }
    });
    let d = fx.set_settings(&d, settings.clone()).expect("layout");
    let layout = d.settings.layout.clone().expect("kept");
    assert_eq!(layout.styles["normal"].size, Some(11.0));
    let lc = fx.events("document.layout_changed");
    assert_eq!(lc.len(), 1);
    assert_eq!(
        lc[0]["changed"],
        json!(["preset", "page", "style:heading1", "style:normal"])
    );
    assert_eq!(
        fx.events("document.formatted").len(),
        n,
        "settings are not a body formatting event"
    );
    for (why, bad) in [
        ("unknown style", json!({ "styles": { "fancy": {} } })),
        ("bad size", json!({ "styles": { "normal": { "size": 0 } } })),
        ("bad margin", json!({ "page": { "margin_top": 1000 } })),
        ("unknown field", json!({ "page": { "bleed": 3 } })),
        ("custom without size", json!({ "page": { "size": "custom" } })),
    ] {
        let mut s = settings.clone();
        s["layout"] = bad;
        let e = fx.set_settings(&d, s).expect_err(why);
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{why}");
    }
    // The same settings again: nothing changed in the layout, no layout event.
    let _ = fx.set_settings(&d, settings).expect("same");
    assert_eq!(fx.events("document.layout_changed").len(), 1);
}
