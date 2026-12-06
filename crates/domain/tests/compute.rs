//! Equations, code blocks, runs and proof checks in the record: the paper contract for the new
//! nodes, runs recorded only by Folio and only for the saved code, re-runs compared, origins of
//! the code kept (typed or from an AI suggestion), records never changed, outputs in the paper
//! checked, and the reports listing them.

use base64::Engine;
use csm::{kinds, Actor, CommandEnvelope, DocumentView, ErrorCode, Id, Revision, Target};
use domain::migrations::APP;
use domain::{compute, documents, project, provreport, Core, Policy, Session};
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
fn system() -> Session {
    Session::new(Actor::System)
}
fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}
fn code(id: &str, lang: &str, text: &str) -> Value {
    json!({ "type": "codeBlock", "attrs": { "segmentId": id, "language": lang, "caption": "Fitting the model", "lineNumbers": true },
            "content": [{ "type": "text", "text": text }] })
}
fn para(id: &str, content: Value) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": content })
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
        documents::grant(&mut policy);
        compute::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        documents::register(&mut core);
        compute::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Stats" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        Fx {
            _dir: dir,
            core,
            project: id,
        }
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
    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }
    fn create(&mut self) -> DocumentView {
        serde_json::from_value(
            self.run(&user(), documents::CREATE, json!({ "name": "Paper" }), None)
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
    fn record(
        &mut self,
        d: &DocumentView,
        segment: &str,
        code: &str,
        stdout: &str,
        png: Option<&[u8]>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let outputs: Vec<Value> = png
            .map(|b| {
                vec![
                    json!({ "kind": "image", "name": "figure-1.png", "media_type": "image/png",
                    "data": base64::engine::general_purpose::STANDARD.encode(b) }),
                ]
            })
            .unwrap_or_default();
        self.run(
            &system(),
            compute::RECORD,
            json!({
                "kind": "run", "document_id": d.summary.id.to_string(), "segment_id": segment,
                "language": "python", "code": code, "interpreter": "/usr/bin/python3",
                "interpreter_version": "Python 3.13.1", "started_at": 1_000, "finished_at": 1_500,
                "ended": "exited:0", "exit_code": 0, "isolation": "network_namespace",
                "limits": { "time_s": 30, "memory_mb": 1024 }, "stdout": stdout, "stderr": "",
                "outputs": outputs
            }),
            None,
        )
    }
}

#[test]
fn equations_code_and_outputs_follow_the_contract() {
    let mut fx = Fx::new();
    let d = fx.create();
    let (p, e1, e2) = (seg(), seg(), seg());
    let body = doc(vec![
        para(
            &p,
            json!([{ "type": "text", "text": "By " }, { "type": "eqref", "attrs": { "label": "eq:energy" } },
                        { "type": "text", "text": ", " }, { "type": "math", "attrs": { "latex": "E = mc^2" } }, { "type": "text", "text": " holds." }]),
        ),
        json!({ "type": "mathBlock", "attrs": { "segmentId": e1, "latex": "E = mc^2", "label": "eq:energy", "numbered": true } }),
        json!({ "type": "mathBlock", "attrs": { "segmentId": e2, "latex": "a^2+b^2=c^2", "label": null, "numbered": false } }),
    ]);
    let d = fx.save(&d, body, json!([])).expect("saved");
    // Prose words only: "By", the reference, ",", the equation (one each) and "holds.".
    assert_eq!(d.summary.words, 5);
    let h = documents::segment_history(fx.conn(), d.summary.id, &e1).expect("history");
    assert_eq!(
        h.versions[0].text, "$$E = mc^2$$",
        "a display equation's LaTeX is followed like text"
    );

    // Two equations with one label, and an output of a run that does not exist, are refused.
    let dup = doc(vec![
        json!({ "type": "mathBlock", "attrs": { "segmentId": seg(), "latex": "x", "label": "eq:a" } }),
        json!({ "type": "mathBlock", "attrs": { "segmentId": seg(), "latex": "y", "label": "eq:a" } }),
    ]);
    let e = fx.save(&d, dup, json!([])).expect_err("duplicate label");
    assert!(e.summary.contains("share the label"), "{}", e.summary);
    let ghost = doc(vec![
        json!({ "type": "computedOutput", "attrs": { "segmentId": seg(),
        "runId": Id::<kinds::CodeRun>::new().to_string(), "output": 0 } }),
    ]);
    let e = fx.save(&d, ghost, json!([])).expect_err("no such run");
    assert!(e.summary.contains("computed output"), "{}", e.summary);
}

#[test]
fn runs_are_recorded_by_folio_for_the_saved_code_and_compared() {
    let mut fx = Fx::new();
    let d = fx.create();
    let c = seg();
    let src = "import math\nprint(math.pi)\n";
    // An assistant suggestion the student accepted (its session is the assistant module's; the
    // rows are written here as that module would leave them).
    let sug = Id::<kinds::AiSuggestion>::new().to_string();
    let (ais, msg) = (Id::<kinds::AiSession>::new(), Id::<kinds::Message>::new());
    fx.conn()
        .execute_batch(&format!(
            "INSERT INTO ai_sessions (id, mode, model, backend, model_name, started_at, revision)
                 VALUES ('{ais}', 'writing', '{{}}', 'folio', 'tiny', 1, 1);
             INSERT INTO ai_messages (id, session_id, seq, role, created_at) VALUES ('{msg}', '{ais}', 1, 'assistant', 1);
             INSERT INTO ai_suggestions (id, session_id, message_id, text, state, revision, created_at, updated_at)
                 VALUES ('{sug}', '{ais}', '{msg}', 'import math\nprint(math.pi)\n', 'accepted', 1, 1, 1);"
        ))
        .expect("suggestion");
    let d = fx
        .save(
            &d,
            doc(vec![code(&c, "python", src)]),
            json!([{ "segment_id": c, "origin": { "type": "ai_inserted", "suggestion_id": sug } }]),
        )
        .expect("saved");

    // The window (the student's actor) cannot record a run.
    let e = fx
        .run(&user(), compute::RECORD, json!({}), None)
        .expect_err("not the student");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    // Code other than what is saved in that block is refused.
    let e = fx
        .record(&d, &c, "print(1)\n", "1\n", None)
        .expect_err("other code");
    assert!(e.summary.contains("not the code saved"), "{}", e.summary);
    let e = fx.record(&d, &seg(), src, "", None).expect_err("no such block");
    assert!(e.summary.contains("not in the saved paper"));

    let png = b"\x89PNG\r\n\x1a\nfake";
    let first = fx
        .record(&d, &c, src, "3.141592653589793\n", Some(png))
        .expect("recorded");
    assert_eq!(first["code_sha256"], compute::sha256_hex(src.as_bytes()));
    assert_eq!(
        first["outputs_changed"],
        Value::Null,
        "nothing to compare the first run with"
    );
    assert_eq!(first["outputs"][0]["sha256"], compute::sha256_hex(png));
    assert_eq!(
        first["code_origins"][0]["type"], "ai_inserted",
        "the code came from an AI suggestion"
    );
    let second = fx
        .record(&d, &c, src, "3.141592653589793\n", Some(png))
        .expect("again");
    assert_eq!(second["outputs_changed"], false);
    assert_eq!(second["previous_run_id"], first["id"]);
    let third = fx.record(&d, &c, src, "3.14\n", Some(png)).expect("changed");
    assert_eq!(third["outputs_changed"], true);

    // Records are never changed or deleted.
    assert!(fx
        .conn()
        .execute("UPDATE code_runs SET stdout = 'x'", [])
        .is_err());
    assert!(fx.conn().execute("DELETE FROM code_outputs", []).is_err());

    // The audited event names the code's hash and that it came from an AI suggestion.
    let (payload,): (String,) = fx
        .conn()
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'code.run.recorded' ORDER BY seq LIMIT 1",
            [],
            |r| Ok((r.get(0)?,)),
        )
        .expect("audited");
    let payload: Value = serde_json::from_str(&payload).expect("json");
    assert_eq!(payload["code_from_ai_suggestion"], true);

    // The output can be shown in the paper as a computed output, and exported as a picture.
    let run_id = third["id"].as_str().expect("id").to_string();
    let out = seg();
    let d = fx
        .save(
            &d,
            doc(vec![
                code(&c, "python", src),
                json!({ "type": "computedOutput", "attrs": { "segmentId": out, "runId": run_id, "output": 0 } }),
            ]),
            json!([]),
        )
        .expect("output placed");
    let (body, files) = compute::expand_outputs(fx.conn(), &d.body).expect("expand");
    assert_eq!(body["content"][1]["type"], "image");
    assert_eq!(files[0].0, format!("{run_id}#0"));
    assert_eq!(files[0].2, png);

    // The reports list the runs, and the AI statement the run of AI-suggested code.
    let blocks = compute::report_blocks(fx.conn(), false).expect("report");
    let md = provreport::markdown(&blocks);
    assert!(md.contains("Code runs recorded: 3"), "{md}");
    assert!(md.contains("Runs whose outputs appear in a paper: 1"), "{md}");
    assert!(
        md.contains(&format!("AI suggestion {}", sug.replace('_', "\\_"))),
        "{md}"
    );
    let ai = provreport::markdown(&compute::report_blocks(fx.conn(), true).expect("ai"));
    assert!(ai.contains("Code runs recorded: 3"), "{ai}");

    // A run's output put into the text is recorded as that run's output (ADR-0075); an output
    // or a run that is not in the project is refused.
    let p = seg();
    let with_text = doc(vec![
        code(&c, "python", src),
        para(&p, json!([{ "type": "text", "text": "Result: 3.14" }])),
    ]);
    let d = fx
        .save(
            &d,
            with_text.clone(),
            json!([{ "segment_id": p, "origin": { "type": "run_output", "run_id": run_id, "output": 0 } }]),
        )
        .expect("run output in the text");
    let h = documents::segment_history(fx.conn(), d.summary.id, &p).expect("history");
    assert!(
        h.versions.iter().any(|v| v
            .origins
            .iter()
            .any(|o| matches!(o, csm::ChangeOrigin::RunOutput { output: 0, .. }))),
        "{h:?}"
    );
    let e = fx
        .save(
            &d,
            with_text.clone(),
            json!([{ "segment_id": p, "origin": { "type": "run_output", "run_id": run_id, "output": 7 } }]),
        )
        .expect_err("no such output");
    assert!(e.summary.contains("not in this project"), "{}", e.summary);
    let e = fx
        .save(&d, with_text, json!([{ "segment_id": p, "origin": { "type": "run_output", "run_id": "crn_nope", "output": 0 } }]))
        .expect_err("malformed");
    assert!(e.summary.contains("malformed"), "{}", e.summary);
}

#[test]
fn lean_checks_are_decided_from_leans_messages() {
    let mut fx = Fx::new();
    let d = fx.create();
    let c = seg();
    let src = "theorem t (n : Nat) : n + 0 = n := by\n  sorry\n";
    let d = fx
        .save(&d, doc(vec![code(&c, "lean", src)]), json!([]))
        .expect("saved");
    let r = fx
        .run(
            &system(),
            compute::RECORD,
            json!({
                "kind": "proof", "document_id": d.summary.id.to_string(), "segment_id": c, "language": "lean",
                "code": src, "interpreter": "/home/s/.elan/bin/lean", "interpreter_version": "Lean (version 4.9.0)",
                "started_at": 1, "finished_at": 2, "ended": "exited:0", "exit_code": 0, "isolation": "network_namespace",
                "limits": {}, "stderr": "",
                "stdout": "{\"severity\":\"warning\",\"pos\":{\"line\":1,\"column\":8},\"endPos\":null,\"fileName\":\"Block.lean\",\"data\":\"declaration uses 'sorry'\"}\n"
            }),
            None,
        )
        .expect("recorded");
    assert_eq!(r["result"], "sorry");
    assert_eq!(r["messages"][0]["line"], 1);
    let md = provreport::markdown(&compute::report_blocks(fx.conn(), false).expect("report"));
    assert!(
        md.contains("sorry used") && md.contains("Lean proof checks recorded: 1"),
        "{md}"
    );
}

#[test]
fn limits_and_the_lake_project_are_settings_with_revisions() {
    let mut fx = Fx::new();
    let s = compute::settings(fx.conn()).expect("defaults");
    assert_eq!((s.time_limit_s, s.memory_mb, s.revision), (30, 1024, 0));
    let v = fx
        .run(
            &user(),
            compute::LIMITS_SET,
            json!({ "time_limit_s": 5, "memory_mb": 256, "expected_revision": 0 }),
            None,
        )
        .expect("set");
    assert_eq!(v["revision"], 1);
    let e = fx
        .run(
            &user(),
            compute::LIMITS_SET,
            json!({ "time_limit_s": 5000, "memory_mb": 256, "expected_revision": 1 }),
            None,
        )
        .expect_err("too long");
    assert!(e.summary.contains("1 to 600 seconds"));
    let e = fx
        .run(
            &user(),
            compute::LAKE_SET,
            json!({ "path": "/x", "expected_revision": 0 }),
            None,
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    fx.run(
        &user(),
        compute::LAKE_SET,
        json!({ "path": "/home/s/mathlib-proj", "expected_revision": 1 }),
        None,
    )
    .expect("lake");
    let s = compute::settings(fx.conn()).expect("read");
    assert_eq!(s.lake_project.as_deref(), Some("/home/s/mathlib-proj"));
    assert_eq!(s.time_limit_s, 5);
}

#[test]
fn charts_name_their_table_and_follow_the_contract() {
    let mut fx = Fx::new();
    let d = fx.create();
    let (t, ch) = (seg(), seg());
    let cell = |ty: &str, text: &str| {
        json!({ "type": ty, "attrs": { "segmentId": seg() }, "content": [
        { "type": "paragraph", "attrs": { "segmentId": seg() }, "content": [{ "type": "text", "text": text }] }] })
    };
    let table = json!({ "type": "table", "attrs": { "segmentId": t }, "content": [
        { "type": "tableRow", "attrs": { "segmentId": seg() }, "content": [cell("tableHeader", "Year"), cell("tableHeader", "Wins")] },
        { "type": "tableRow", "attrs": { "segmentId": seg() }, "content": [cell("tableCell", "2021"), cell("tableCell", "12")] }] });
    let chart = |attrs: Value| json!({ "type": "chart", "attrs": attrs });
    let d = fx
        .save(
            &d,
            doc(vec![table.clone(), chart(json!({ "segmentId": ch, "table": t, "kind": "bar", "figureTitle": "Wins by year", "series": [1], "xColumn": 0 }))]),
            json!([]),
        )
        .expect("saved");
    // The chart's history names its kind and its table (its data origin); it is not words.
    let h = documents::segment_history(fx.conn(), d.summary.id, &ch).expect("history");
    assert_eq!(h.versions[0].text, format!("[chart of table {t}: Wins by year]"));
    // ADR-0077: a new kind, columns, axis titles, alt text and a data table are formatting —
    // no new version of the passage, one `document.formatted` naming what changed.
    let before = fx.events("document.formatted").len();
    let d = fx
        .save(
            &d,
            doc(vec![table.clone(), chart(json!({ "segmentId": ch, "table": t, "kind": "pie", "figureTitle": "Wins by year",
                "series": [1], "xColumn": 0, "alt": "Pie chart of wins", "dataTable": true, "patterns": false }))]),
            json!([]),
        )
        .expect("formatting");
    let h = documents::segment_history(fx.conn(), d.summary.id, &ch).expect("history");
    assert_eq!(h.versions.len(), 1, "formatting is not authorship");
    let ev = fx.events("document.formatted");
    assert_eq!(ev.len(), before + 1);
    let p = ev.last().expect("formatted")["passages"]
        .as_array()
        .expect("passages")
        .iter()
        .find(|p| p["segment_id"] == ch.as_str())
        .cloned()
        .expect("the chart");
    assert_eq!(p["attrs"], json!(["alt", "dataTable", "kind", "patterns"]));
    let mut d = d;
    for kind in ["stackedColumn", "stackedBar", "line", "scatter", "bar"] {
        d = fx
            .save(
                &d,
                doc(vec![
                    table.clone(),
                    chart(
                        json!({ "segmentId": ch, "table": t, "kind": kind, "figureTitle": "Wins by year" }),
                    ),
                ]),
                json!([]),
            )
            .unwrap_or_else(|e| panic!("{kind}: {}", e.summary));
    }
    for (bad, why) in [
        (
            json!({ "segmentId": seg(), "table": t, "kind": "donut" }),
            "stacked column, stacked bar",
        ),
        (
            json!({ "segmentId": seg(), "table": t, "kind": "bar", "dataTable": "yes" }),
            "true or false",
        ),
        (json!({ "segmentId": seg(), "kind": "bar" }), "names the table"),
        (
            json!({ "segmentId": seg(), "table": t, "kind": "bar", "series": [1, 2, 3, 4, 5, 6, 7, 8, 9] }),
            "up to eight",
        ),
    ] {
        let e = fx
            .save(&d, doc(vec![table.clone(), chart(bad)]), json!([]))
            .expect_err(why);
        assert!(e.summary.contains(why), "{}", e.summary);
    }
}
