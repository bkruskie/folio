//! Security audit (2026-12): every command the core registers, who may run it, and whether the
//! window can reach it, against a table a person reviewed. A new command, a changed grant or a
//! command dropped from `HOST_ONLY` fails here until the table is reviewed again.
//!
//! How to read a row: `(command, grants, window)`. `grants` is the actor classes the policy
//! grants (`u` the student, `s` Folio itself, `a` the assistant inside a recorded session).
//! `window` is whether a command sent by the window can run (granted to the student and not
//! host-only). The window's session is always the student: nothing it sends changes the actor.

use super::*;

/// The reviewed table. Keep it sorted by command name.
const REVIEWED: &[(&str, &str, bool)] = &[
    ("activity.heartbeat", "u", true),
    ("ai.exchange.record", "s", false),
    ("ai.session.delete", "u", true),
    ("ai.session.end", "u", true),
    ("ai.session.start", "u", false),
    ("ai.suggestion.accepted", "u", true),
    ("ai.suggestion.incorporated", "u", true),
    ("ai.suggestion.modified", "u", true),
    ("ai.suggestion.partially_accepted", "u", true),
    ("ai.suggestion.rejected", "u", true),
    ("ai.suggestion.viewed", "u", true),
    ("ai.vision.record", "s", false),
    ("asset.extract", "u", true),
    ("asset.import", "u", false),
    ("assignment.set", "u", true),
    ("capture.enable", "u", false),
    ("capture.paired", "s", false),
    ("capture.record", "s", false),
    ("capture.revoke_all", "u", true),
    ("citation.relevance.decide", "u", true),
    ("citation.relevance.suggest", "a", false),
    ("claim.create", "u", true),
    ("claim.decide_link", "u", true),
    ("claim.link", "u", true),
    ("claim.propose_link", "a", false),
    ("claim.set_kind", "u", true),
    ("claim.suggest_kind", "a", false),
    ("claim.withdraw", "u", true),
    ("claim.withdraw_link", "u", true),
    ("code.run.record", "s", false),
    ("comment.add", "u", true),
    ("comment.dismiss", "u", true),
    // ADR-0066: only the comment's writer (checked in the handler against the actor's person).
    ("comment.edit", "u", true),
    ("comment.keep", "u", true),
    ("comment.propose", "a", false),
    ("comment.reopen", "u", true),
    ("comment.reply", "u", true),
    // ADR-0073: only the reply's writer (checked in the handler against the actor's person).
    ("comment.reply_edit", "u", true),
    ("comment.resolve", "u", true),
    // ADR-0072: Undo after Delete; only the comment's writer (checked in the handler).
    ("comment.restore", "u", true),
    ("comment.withdraw", "u", true),
    ("compute.lake.set", "u", false),
    ("compute.limits.set", "u", true),
    ("document.archive", "u", true),
    ("document.change_style", "u", true),
    ("document.convert_figures", "u", true),
    ("document.create", "u", true),
    ("document.discard_draft", "u", true),
    ("document.export_written", "u", false),
    ("document.link_typed_citation", "u", true),
    ("document.recover_draft", "u", true),
    ("document.rename", "u", true),
    ("document.restore", "u", true),
    ("document.restore_passage", "u", true),
    ("document.save", "u", true),
    ("document.settings.set", "u", true),
    ("document.unarchive", "u", true),
    ("evidence.capture", "u", true),
    ("evidence.confirm_ocr", "u", true),
    ("evidence.decide", "u", true),
    ("evidence.observe", "u", true),
    ("evidence.propose", "sa", false),
    // ADR-0070: the instructor's feedback, app scope (the instructor's own database; allowed in
    // review mode). Opening a submission, recording a written file and importing a file into the
    // student's project are host-only: the host reads the reviewed record and the picked file.
    ("feedback.comment.add", "u", true),
    ("feedback.file_written", "u", false),
    ("feedback.highlight.add", "u", true),
    ("feedback.import", "u", false),
    ("feedback.item.edit", "u", true),
    ("feedback.item.remove", "u", true),
    ("feedback.meanings.set", "u", true),
    ("feedback.question.discard", "u", true),
    ("feedback.question.keep", "u", true),
    ("feedback.rubric.set", "u", true),
    ("feedback.submission.open", "u", false),
    ("feedback.template.remove", "u", true),
    ("feedback.template.save", "u", true),
    ("figure.capture", "u", true),
    ("figure.confirm_number", "u", true),
    ("figure.describe", "u", true),
    ("figure.read", "a", false),
    ("figure.visible", "s", false),
    // ADR-0069: Folio keeps refused attempts in the app database (never the project record);
    // the student may only mark one as dealt with.
    // ADR-0073: Folio resolves problems a successful fix answers (host-only, after the fix).
    ("group.problem.fixed", "s", false),
    ("group.problem.record", "s", false),
    ("group.problem.resolve", "u", true),
    ("handoff.pass", "u", false),
    ("handoff.receive", "u", false),
    ("highlight.add", "u", true),
    ("highlight.make_evidence", "u", true),
    ("highlight.meanings.set", "u", true),
    ("highlight.recolour", "u", true),
    ("highlight.remove", "u", true),
    ("learning.concept.add", "u", true),
    ("learning.concept.update", "u", true),
    ("learning.connection.decide", "u", true),
    ("learning.connection.propose", "a", false),
    ("learning.link.add", "u", true),
    ("learning.link.decide", "u", true),
    ("learning.link.propose", "a", false),
    ("learning.link.relabel", "u", true),
    ("learning.link.remove", "u", true),
    ("learning.position_change.decide", "u", true),
    ("learning.position_change.suggest", "a", false),
    ("learning.question.add", "u", true),
    ("learning.question.set_status", "u", true),
    ("learning.record", "u", true),
    ("learning.review.share", "u", true),
    // ADR-0069: adding an instructor is a role change (host-only, owner checked in the handler).
    ("member.add_instructor", "u", false),
    ("member.depart", "u", true),
    ("member.join", "u", false),
    // ADR-0069: a key break is signed by the host with this computer's key (host-only).
    ("member.key_break", "u", false),
    ("member.key_confirm", "u", true),
    // ADR-0069: the window carries a confirmation signed by the confirmer's key; the handler
    // checks the signature against the key the record gives for them (nothing is signed here).
    ("member.key_confirm_signed", "u", true),
    ("member.rekey", "u", false),
    ("member.replace_key", "u", false),
    ("merge.apply", "u", false),
    ("milestone.mark", "u", true),
    ("model.appearance.image", "u", false),
    ("model.appearance.reset", "u", true),
    ("model.appearance.set", "u", true),
    ("model.benchmark", "u", true),
    ("model.projector.clear", "u", true),
    ("model.projector.set", "u", false),
    ("model.register", "u", false),
    ("model.remove", "u", true),
    ("person.ensure", "s", false),
    ("person.rekey", "u", false),
    ("person.rename", "u", true),
    ("project.archive", "u", true),
    ("project.create", "u", true),
    ("project.delete", "u", true),
    ("project.duplicate", "u", true),
    ("project.import_unpacked", "u", false),
    ("project.open", "u", true),
    ("project.package_written", "us", false),
    ("project.rename", "u", true),
    ("project.restore", "u", true),
    ("project.search.share", "u", true),
    ("project.unarchive", "u", true),
    ("record.checkpoint", "u", true),
    ("recording.pause", "u", true),
    ("recording.resume", "u", true),
    ("reference.online.open", "u", true),
    ("reference.pack.fulltext", "u", true),
    ("reference.pack.install", "u", false),
    ("reference.pack.remove", "u", true),
    ("reference.pack.spelling", "u", true),
    ("research.activity", "u", true),
    ("settings.appearance.set", "u", true),
    ("settings.backups.set", "u", true),
    ("settings.model_roles.set", "u", true),
    ("settings.network.set", "u", true),
    ("source.create", "u", true),
    ("source.detected", "s", false),
    ("source.look_again", "u", true),
    ("source.mark", "u", true),
    ("source.merge", "u", true),
    ("source.update", "u", true),
    ("source.verify", "u", true),
    ("source_note.add", "u", true),
    ("source_note.edit", "u", true),
    ("source_note.remove", "u", true),
    ("task.cancel", "u", true),
    ("task.retry", "u", true),
    ("work.settings.set", "u", true),
    ("writing.check.record", "u", true),
    ("writing.dialect.set", "u", true),
    ("writing.issue.ignore", "u", true),
    ("writing.rule.set", "u", true),
    ("writing.word.add", "u", true),
    ("writing.word.remove", "u", true),
];

fn classes(v: &[domain::ActorClass]) -> String {
    let mut s = String::new();
    for c in v {
        s.push(match c {
            domain::ActorClass::User => 'u',
            domain::ActorClass::System => 's',
            domain::ActorClass::Assistant => 'a',
        });
    }
    s
}

#[test]
fn every_command_and_its_actors_match_the_reviewed_table() {
    let d = tempfile::tempdir().expect("tempdir");
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
    let core = h.core.lock().expect("core");
    let grants = core.command_grants();
    let actual: Vec<(String, String, bool)> = grants
        .iter()
        .map(|(c, g)| {
            let window = g.contains(&domain::ActorClass::User) && !HOST_ONLY.contains(c);
            (c.to_string(), classes(g), window)
        })
        .collect();
    let mut dump = String::new();
    for (c, g, w) in &actual {
        dump.push_str(&format!("    (\"{c}\", \"{g}\", {w}),\n"));
    }
    let reviewed: Vec<(String, String, bool)> = REVIEWED
        .iter()
        .map(|(c, g, w)| (c.to_string(), g.to_string(), *w))
        .collect();
    assert_eq!(
        actual, reviewed,
        "the commands or their grants changed; review them and update REVIEWED:\n{dump}"
    );
}

#[test]
fn host_only_and_assistant_lists_name_real_commands_with_the_right_grants() {
    let d = tempfile::tempdir().expect("tempdir");
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
    let core = h.core.lock().expect("core");
    let grants = core.command_grants();
    let names: Vec<&str> = grants.iter().map(|(c, _)| *c).collect();
    // A stale HOST_ONLY entry would protect nothing; a renamed command would slip out of it.
    for c in HOST_ONLY {
        assert!(
            names.contains(c),
            "HOST_ONLY names {c}, which is not a registered command"
        );
    }
    // Every grant is for a registered command (a grant for a typo is a hole waiting for a name).
    for c in core.policy().granted_commands() {
        assert!(names.contains(&c.as_str()), "{c} is granted but not registered");
    }
    // The assistant proposes only: every command it is granted is a proposal or a reading kept
    // as a suggestion, never a decision, and nothing it may do is open to the window.
    let assistant: Vec<&str> = grants
        .iter()
        .filter(|(_, g)| g.contains(&domain::ActorClass::Assistant))
        .map(|(c, _)| *c)
        .collect();
    for c in ASSISTANT_MAY {
        assert!(
            assistant.contains(c),
            "{c} is in ASSISTANT_MAY but not granted to the assistant"
        );
    }
    for c in &assistant {
        assert!(
            c.contains("propose") || c.contains("suggest") || *c == "figure.read",
            "{c} is granted to the assistant but is not a proposal"
        );
        let g = &grants.iter().find(|(n, _)| n == c).expect("listed").1;
        assert!(
            !g.contains(&domain::ActorClass::User),
            "{c} is shared by the assistant and the window"
        );
    }
}

#[test]
fn the_window_cannot_run_any_command_it_is_not_granted() {
    // Through the real entry point: every command the table says the window cannot reach is
    // refused before its handler runs, whatever the payload.
    let d = tempfile::tempdir().expect("tempdir");
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
    for (c, _, window) in REVIEWED {
        if *window {
            continue;
        }
        let cmd = json!({
            "contract_version": "1.0",
            "command_id": "cmd_01a1cdcbf7cb7a478afc86e0dc7f7ca1",
            "command_type": c,
            "project_id": null,
            "target": null,
            "idempotency_key": null,
            "correlation_id": "audit",
            "payload": {}
        });
        let e = h.execute(cmd).expect_err(c);
        assert_eq!(e.code, ErrorCode::AuthDenied, "{c}: {}", e.summary);
    }
}
