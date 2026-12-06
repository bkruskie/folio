//! `comments`: comments and annotations on the paper. The only writer of `paper_comments` and
//! `paper_comment_replies`.
//!
//! * **Anchored by Folio.** A comment names a passage (`segmentId`) and a character range in its
//!   text as the core reads it ([`crate::documents::plain_text`]: citations read `[citation]`,
//!   notes `[note]`). The window sends the range and the revision it saw; the core reads the
//!   commented words itself from the saved paper, so the quote is never the window's say-so.
//! * **Following edits, never silently.** Where a comment sits now is worked out each time it is
//!   read: the same words at the same place (`exact`); the same words elsewhere in the same
//!   passage (`shifted`); the words in the passage this one was split into or joined into, as the
//!   segment history recorded (`followed`, with the reason); otherwise `detached` — the comment
//!   says its words were changed or its passage deleted, and shows what they were. It is never
//!   moved to other words that merely look alike in another passage.
//! * **Never deleted.** Comments are resolved (and can be reopened); replies are append-only.
//!   Triggers refuse deletion and any change to a comment's words or anchor.
//! * **The assistant only proposes.** `comment.propose` (assistant, inside a recorded session)
//!   makes a *suggested* comment that counts for nothing until the student keeps it
//!   (`comment.keep`) or dismisses it (`comment.dismiss`, kept on record as dismissed).
//!
//! * **People and kinds (ADR-0066).** Each comment and reply names the person who wrote it (the
//!   actor's person; none: the project's owner, as before people were recorded) and where it
//!   comes from (`source`: the `student` who owns the paper, a group `member`, or — reserved for
//!   a later, signed layer — `instructor_feedback`, which no command here can write). A comment
//!   may say what kind it is (`praise`, `suggestion`, `question`, `must_fix`) and name group
//!   members it is meant for (@mentions, checked against the record's members).
//! * **Edited and withdrawn, never silently.** Only the person who wrote a comment can change its
//!   words (`comment.edit`: the original stays, every edit is kept in `paper_comment_edits` and
//!   recorded with the words before and after) or withdraw it (`comment.withdraw`: it leaves the
//!   margin, and stays in the record and the list as withdrawn).
//! * **Replies edited, never silently (ADR-0073).** Only a reply's writer changes its words
//!   (`comment.reply_edit`): the first words stay in the reply, every edit is kept in
//!   `paper_comment_reply_edits`, and the event carries the words before. Both a comment and a
//!   reply show "edited", with the earlier words in the record.
//! * **Instructor feedback is the instructor's.** A comment from a signed feedback file
//!   (`source = 'instructor_feedback'`) is never edited here: its later words come only from a
//!   later file signed by the same instructor (`feedback::import`), kept as an edit by them.
//! * **Never the paper.** No comment command touches the paper's text or its segment history.
//!
//! Events: `comment.added`, `comment.proposed`, `comment.kept`, `comment.dismissed`,
//! `comment.replied`, `comment.resolved`, `comment.reopened`, `comment.edited`,
//! `comment.withdrawn`, `comment.restored`.
//!
//! * **Delete is undoable, on record (ADR-0072).** Review › Delete withdraws the comment; Undo
//!   puts it back (`comment.restore`, the writer only): both stay in the record, so the margin
//!   is never changed silently.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::{kinds, DocumentStatus, ErrorCode, ErrorEnvelope, Id, Revision};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const ADD: &str = "comment.add";
pub const PROPOSE: &str = "comment.propose";
pub const KEEP: &str = "comment.keep";
pub const DISMISS: &str = "comment.dismiss";
pub const REPLY: &str = "comment.reply";
pub const RESOLVE: &str = "comment.resolve";
pub const REOPEN: &str = "comment.reopen";
pub const EDIT: &str = "comment.edit";
pub const WITHDRAW: &str = "comment.withdraw";
pub const REPLY_EDIT: &str = "comment.reply_edit";
/// Undo of a withdrawal (Word's Ctrl+Z after Delete Comment), by the writer, recorded.
pub const RESTORE: &str = "comment.restore";

/// The kinds a comment can be (chosen when writing it).
pub const KINDS: [&str; 4] = ["praise", "suggestion", "question", "must_fix"];
/// Most people one comment or reply can mention.
const MAX_MENTIONS: usize = 20;

const MAX_TEXT: usize = 4_000;

/// Project-database migration: comments on papers and their replies.
pub const COMMENTS_V1: Migration = Migration {
    version: 17,
    name: "paper_comments",
    sql: "
        CREATE TABLE paper_comments (
            id                TEXT PRIMARY KEY,
            document_id       TEXT NOT NULL REFERENCES documents (id),
            segment_id        TEXT NOT NULL,
            char_start        INTEGER NOT NULL CHECK (char_start >= 0),
            char_end          INTEGER NOT NULL CHECK (char_end > char_start),
            quote             TEXT NOT NULL,
            anchored_revision INTEGER NOT NULL,
            text              TEXT NOT NULL,
            author            TEXT NOT NULL CHECK (author IN ('student','assistant')),
            ai_session_id     TEXT,
            status            TEXT NOT NULL CHECK (status IN ('open','resolved','suggested','dismissed')),
            revision          INTEGER NOT NULL CHECK (revision > 0),
            created_at        INTEGER NOT NULL,
            updated_at        INTEGER NOT NULL,
            CHECK ((author = 'assistant') = (ai_session_id IS NOT NULL))
        );
        CREATE INDEX paper_comments_document ON paper_comments (document_id);
        CREATE TABLE paper_comment_replies (
            comment_id TEXT NOT NULL REFERENCES paper_comments (id),
            seq        INTEGER NOT NULL,
            text       TEXT NOT NULL,
            at         INTEGER NOT NULL,
            PRIMARY KEY (comment_id, seq)
        );
        CREATE TRIGGER paper_comments_kept BEFORE DELETE ON paper_comments
            BEGIN SELECT RAISE(ABORT, 'comments are resolved, never deleted'); END;
        CREATE TRIGGER paper_comments_fixed BEFORE UPDATE OF id, document_id, segment_id, char_start, char_end,
                quote, anchored_revision, text, author, ai_session_id, created_at ON paper_comments
            BEGIN SELECT RAISE(ABORT, 'a comment''s words and place are never changed'); END;
        CREATE TRIGGER paper_comment_replies_fixed BEFORE UPDATE ON paper_comment_replies
            BEGIN SELECT RAISE(ABORT, 'replies are never changed'); END;
        CREATE TRIGGER paper_comment_replies_kept BEFORE DELETE ON paper_comment_replies
            BEGIN SELECT RAISE(ABORT, 'replies are never deleted'); END;
    ",
};

/// Project-database migration: a comment the assistant proposed from a Review finding names
/// that finding (the exchange and its index), so it is proposed once and can be traced back.
pub const REVIEW_COMMENTS_V2: Migration = Migration {
    version: 20,
    name: "paper_comments_from_review",
    sql: "
        ALTER TABLE paper_comments ADD COLUMN review_message_id TEXT;
        ALTER TABLE paper_comments ADD COLUMN review_finding INTEGER;
        CREATE UNIQUE INDEX paper_comments_review ON paper_comments (review_message_id, review_finding)
            WHERE review_message_id IS NOT NULL;
    ",
};

/// Project-database migration (ADR-0073): kept edits of replies (the first words stay in the
/// reply; replies themselves are still never changed or deleted).
pub const COMMENTS_V5: Migration = Migration {
    version: 42,
    name: "paper_comment_reply_edits",
    sql: "
        CREATE TABLE paper_comment_reply_edits (
            comment_id TEXT NOT NULL REFERENCES paper_comments (id),
            reply_seq  INTEGER NOT NULL,
            seq        INTEGER NOT NULL,
            text       TEXT NOT NULL,
            at         INTEGER NOT NULL,
            person_id  TEXT,
            PRIMARY KEY (comment_id, reply_seq, seq)
        );
        CREATE TRIGGER paper_comment_reply_edits_fixed BEFORE UPDATE ON paper_comment_reply_edits
            BEGIN SELECT RAISE(ABORT, 'reply edits are never changed'); END;
        CREATE TRIGGER paper_comment_reply_edits_kept BEFORE DELETE ON paper_comment_reply_edits
            BEGIN SELECT RAISE(ABORT, 'reply edits are never deleted'); END;
    ",
};

/// Project-database migration (ADR-0066): who wrote each comment and reply, the comment's kind,
/// where it comes from, whom it mentions, its kept edits and its withdrawal. Older comments
/// belong to the owner (`person_id` NULL) and come from the student.
pub const COMMENTS_V3: Migration = Migration {
    version: 38,
    name: "paper_comments_people_kinds_edits",
    sql: "
        ALTER TABLE paper_comments ADD COLUMN person_id TEXT;
        ALTER TABLE paper_comments ADD COLUMN kind TEXT
            CHECK (kind IS NULL OR kind IN ('praise','suggestion','question','must_fix'));
        ALTER TABLE paper_comments ADD COLUMN source TEXT NOT NULL DEFAULT 'student'
            CHECK (source IN ('student','member','instructor_feedback'));
        ALTER TABLE paper_comments ADD COLUMN mentions TEXT NOT NULL DEFAULT '[]';
        ALTER TABLE paper_comments ADD COLUMN withdrawn_at INTEGER;
        ALTER TABLE paper_comment_replies ADD COLUMN person_id TEXT;
        ALTER TABLE paper_comment_replies ADD COLUMN mentions TEXT NOT NULL DEFAULT '[]';
        CREATE TABLE paper_comment_edits (
            comment_id TEXT NOT NULL REFERENCES paper_comments (id),
            seq        INTEGER NOT NULL,
            text       TEXT NOT NULL,
            at         INTEGER NOT NULL,
            person_id  TEXT,
            PRIMARY KEY (comment_id, seq)
        );
        CREATE TRIGGER paper_comments_people_fixed BEFORE UPDATE OF person_id, kind, source, mentions ON paper_comments
            BEGIN SELECT RAISE(ABORT, 'who wrote a comment, and its kind, are never changed'); END;
        CREATE TRIGGER paper_comments_withdrawn_kept BEFORE UPDATE OF withdrawn_at ON paper_comments
            WHEN OLD.withdrawn_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a withdrawn comment stays withdrawn'); END;
        CREATE TRIGGER paper_comment_edits_fixed BEFORE UPDATE ON paper_comment_edits
            BEGIN SELECT RAISE(ABORT, 'comment edits are never changed'); END;
        CREATE TRIGGER paper_comment_edits_kept BEFORE DELETE ON paper_comment_edits
            BEGIN SELECT RAISE(ABORT, 'comment edits are never deleted'); END;
    ",
};

/// Project-database migration (ADR-0072): a withdrawn comment can be put back by its writer
/// (Undo after Delete). The row still refuses a silent change: a withdrawal can only be undone
/// together with a new revision (what `comment.restore` writes), and never re-dated.
pub const COMMENTS_V4: Migration = Migration {
    version: 41,
    name: "paper_comments_restore",
    sql: "
        DROP TRIGGER paper_comments_withdrawn_kept;
        CREATE TRIGGER paper_comments_withdrawn_kept BEFORE UPDATE OF withdrawn_at ON paper_comments
            WHEN OLD.withdrawn_at IS NOT NULL
                AND (NEW.withdrawn_at IS NOT NULL OR NEW.revision <= OLD.revision)
            BEGIN SELECT RAISE(ABORT, 'a withdrawn comment stays withdrawn unless its writer puts it back'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [
        ADD, KEEP, DISMISS, REPLY, RESOLVE, REOPEN, EDIT, WITHDRAW, RESTORE, REPLY_EDIT,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
    policy.grant(PROPOSE, &[ActorClass::Assistant]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 11] = [
        (ADD, add),
        (REPLY_EDIT, reply_edit),
        (EDIT, edit),
        (WITHDRAW, withdraw),
        (RESTORE, restore),
        (PROPOSE, propose),
        (KEEP, keep),
        (DISMISS, dismiss),
        (REPLY, reply),
        (RESOLVE, resolve),
        (REOPEN, reopen),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Views

/// Where a comment sits in the paper now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorState {
    /// The same words at the same place.
    Exact,
    /// The same words, elsewhere in the same passage (the passage was edited around them).
    Shifted,
    /// The words are in the passage this one was split into or joined into (recorded history).
    Followed,
    /// The words are gone; the comment shows what they were.
    Detached,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub state: AnchorState,
    /// The passage and range the comment covers now (none when detached).
    pub segment_id: Option<String>,
    pub start: Option<u32>,
    pub end: Option<u32>,
    /// Why it moved or why it is detached, in words.
    pub note: Option<String>,
}

/// A group member a comment or reply is meant for (an @mention), named as the record names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub person_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub seq: u32,
    pub text: String,
    pub at: i64,
    /// Who wrote it (none: the project's owner).
    #[serde(default)]
    pub person_id: Option<String>,
    /// Their name in the record's members (none when the record names no one).
    #[serde(default)]
    pub author_name: Option<String>,
    #[serde(default)]
    pub mentions: Vec<Mention>,
    /// Written by the person asking (they may edit it).
    #[serde(default)]
    pub mine: bool,
    /// The words as first written (equal to `text` when never edited).
    #[serde(default)]
    pub original_text: String,
    /// Every edit, oldest first (ADR-0073).
    #[serde(default)]
    pub edits: Vec<CommentEdit>,
}

/// One kept edit of a comment's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentEdit {
    pub seq: u32,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentView {
    pub id: String,
    pub document_id: String,
    /// The passage and range as first anchored, and the words they held.
    pub segment_id: String,
    pub start: u32,
    pub end: u32,
    pub quote: String,
    pub anchored_revision: u64,
    /// The comment's words now (the latest edit, or as first written).
    pub text: String,
    /// `student`, or `assistant` (a proposal, which the student keeps or dismisses).
    pub author: String,
    pub ai_session_id: Option<String>,
    /// `open`, `resolved`, `suggested` (assistant, not yet decided) or `dismissed`.
    pub status: String,
    pub revision: u64,
    pub created_at: i64,
    pub updated_at: i64,
    pub replies: Vec<Reply>,
    pub anchor: Anchor,
    /// Who wrote it (none: the project's owner, or the assistant).
    #[serde(default)]
    pub person_id: Option<String>,
    /// Their name in the record's members.
    #[serde(default)]
    pub author_name: Option<String>,
    /// Written by the person asking (they may edit or withdraw it).
    #[serde(default)]
    pub mine: bool,
    /// `praise`, `suggestion`, `question` or `must_fix`; none when the writer did not say.
    #[serde(default)]
    pub kind: Option<String>,
    /// `student`, `member` or `instructor_feedback` (reserved: a later, signed feedback layer).
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub mentions: Vec<Mention>,
    /// When its writer withdrew it (it leaves the margin; it stays on record).
    #[serde(default)]
    pub withdrawn_at: Option<i64>,
    /// The words as first written (equal to `text` when never edited).
    #[serde(default)]
    pub original_text: String,
    /// Every edit, oldest first.
    #[serde(default)]
    pub edits: Vec<CommentEdit>,
}

struct Row {
    id: String,
    document_id: String,
    segment_id: String,
    start: u32,
    end: u32,
    quote: String,
    anchored_revision: u64,
    text: String,
    author: String,
    ai_session_id: Option<String>,
    status: String,
    revision: u64,
    created_at: i64,
    updated_at: i64,
    person_id: Option<String>,
    kind: Option<String>,
    source: String,
    mentions: String,
    withdrawn_at: Option<i64>,
}

const COLS: &str =
    "id, document_id, segment_id, char_start, char_end, quote, anchored_revision, text, author,
                    ai_session_id, status, revision, created_at, updated_at,
                    person_id, kind, source, mentions, withdrawn_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        document_id: r.get(1)?,
        segment_id: r.get(2)?,
        start: r.get(3)?,
        end: r.get(4)?,
        quote: r.get(5)?,
        anchored_revision: r.get(6)?,
        text: r.get(7)?,
        author: r.get(8)?,
        ai_session_id: r.get(9)?,
        status: r.get(10)?,
        revision: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        person_id: r.get(14)?,
        kind: r.get(15)?,
        source: r.get(16)?,
        mentions: r.get(17)?,
        withdrawn_at: r.get(18)?,
    })
}

/// The record's members (person id → name) and the owner, for naming who wrote what.
struct People {
    names: HashMap<String, String>,
    owner: Option<String>,
    /// The person asking (none: the owner).
    me: Option<String>,
}

impl People {
    fn read(conn: &Connection, me: Option<&str>) -> rusqlite::Result<People> {
        let mut st = conn.prepare("SELECT person_id, display_name, role FROM members")?;
        let mut names = HashMap::new();
        let mut owner = None;
        for r in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (id, name, role) = r?;
            if role == "owner" {
                owner = Some(id.clone());
            }
            names.insert(id, name);
        }
        // Instructors whose signed feedback was opened here (ADR-0070) are named as their file
        // names them; members keep their own names.
        for (id, name) in crate::feedback::import::instructor_names(conn)? {
            names.entry(id).or_insert(name);
        }
        Ok(People {
            names,
            owner,
            me: me.map(str::to_string),
        })
    }
    /// A person as the record counts them: none is the owner.
    fn norm(&self, p: Option<&str>) -> Option<String> {
        p.map(str::to_string).or_else(|| self.owner.clone())
    }
    fn name(&self, p: Option<&str>) -> Option<String> {
        self.norm(p)
            .and_then(|id| self.names.get(&id).cloned())
            .filter(|n| !n.trim().is_empty())
    }
    fn same(&self, a: Option<&str>, b: Option<&str>) -> bool {
        self.norm(a) == self.norm(b)
    }
    fn mentions(&self, json_list: &str) -> Vec<Mention> {
        serde_json::from_str::<Vec<String>>(json_list)
            .unwrap_or_default()
            .into_iter()
            .map(|id| Mention {
                name: self.names.get(&id).cloned().unwrap_or_default(),
                person_id: id,
            })
            .collect()
    }
}

fn chars(s: &str, start: usize, end: usize) -> String {
    s.chars().skip(start).take(end.saturating_sub(start)).collect()
}

/// The char offset of the occurrence of `needle` in `hay` nearest to `near`.
fn find_near(hay: &str, needle: &str, near: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    hay.match_indices(needle)
        .map(|(b, _)| hay[..b].chars().count())
        .min_by_key(|c| c.abs_diff(near))
}

/// Segments split off from `seg` (newest first), as the segment history recorded.
fn split_from(conn: &Connection, doc: &str, seg: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT segment_id FROM segment_history
         WHERE document_id = ?1 AND change = 'split' AND related = ?2 ORDER BY revision DESC",
    )?;
    let rows = st.query_map(params![doc, seg], |r| r.get(0))?;
    rows.collect()
}

/// The passage `seg` was joined into, as the segment history recorded (latest).
fn merged_into(conn: &Connection, doc: &str, seg: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT related FROM segment_history
         WHERE document_id = ?1 AND segment_id = ?2 AND change = 'merged' ORDER BY revision DESC LIMIT 1",
        params![doc, seg],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
}

fn at(state: AnchorState, seg: &str, start: usize, len: usize, note: Option<&str>) -> Anchor {
    Anchor {
        state,
        segment_id: Some(seg.to_string()),
        start: Some(start as u32),
        end: Some((start + len) as u32),
        note: note.map(str::to_string),
    }
}

/// Where a comment is now, in a body whose text segments are `segs`.
fn anchor(conn: &Connection, c: &Row, segs: &HashMap<String, String>) -> rusqlite::Result<Anchor> {
    let len = c.quote.chars().count();
    let (s, e) = (c.start as usize, c.end as usize);
    let followed = |into: &str, why: &str| -> Option<Anchor> {
        let t = segs.get(into)?;
        find_near(t, &c.quote, 0).map(|p| at(AnchorState::Followed, into, p, len, Some(why)))
    };
    let split_children = || -> rusqlite::Result<Option<Anchor>> {
        for child in split_from(conn, &c.document_id, &c.segment_id)? {
            if let Some(a) = followed(
                &child,
                "The passage was split; the commented words are now in the passage after it.",
            ) {
                return Ok(Some(a));
            }
        }
        Ok(None)
    };
    if let Some(t) = segs.get(&c.segment_id) {
        if chars(t, s, e) == c.quote {
            return Ok(at(AnchorState::Exact, &c.segment_id, s, len, None));
        }
        if let Some(p) = find_near(t, &c.quote, s) {
            return Ok(at(
                AnchorState::Shifted,
                &c.segment_id,
                p,
                len,
                Some("The passage was edited around the commented words."),
            ));
        }
        if let Some(a) = split_children()? {
            return Ok(a);
        }
        return Ok(Anchor {
            state: AnchorState::Detached,
            segment_id: Some(c.segment_id.clone()),
            start: None,
            end: None,
            note: Some("The words this comment was on were changed or removed.".into()),
        });
    }
    if let Some(into) = merged_into(conn, &c.document_id, &c.segment_id)? {
        if let Some(a) = followed(&into, "The passage was joined into the one before it.") {
            return Ok(a);
        }
    }
    if let Some(a) = split_children()? {
        return Ok(a);
    }
    Ok(Anchor {
        state: AnchorState::Detached,
        segment_id: None,
        start: None,
        end: None,
        note: Some("The passage this comment was on was deleted.".into()),
    })
}

fn reply_edits(conn: &Connection, id: &str) -> rusqlite::Result<HashMap<u32, Vec<CommentEdit>>> {
    let mut out: HashMap<u32, Vec<CommentEdit>> = HashMap::new();
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'paper_comment_reply_edits')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        return Ok(out);
    }
    let mut st = conn.prepare(
        "SELECT reply_seq, seq, text, at FROM paper_comment_reply_edits WHERE comment_id = ?1 ORDER BY reply_seq, seq",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            CommentEdit {
                seq: r.get(1)?,
                text: r.get(2)?,
                at: r.get(3)?,
            },
        ))
    })?;
    for r in rows {
        let (reply, e) = r?;
        out.entry(reply).or_default().push(e);
    }
    Ok(out)
}

fn replies(conn: &Connection, id: &str, people: &People) -> rusqlite::Result<Vec<Reply>> {
    let mut edits = reply_edits(conn, id)?;
    let mut st = conn.prepare(
        "SELECT seq, text, at, person_id, mentions FROM paper_comment_replies WHERE comment_id = ?1 ORDER BY seq",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    rows.map(|r| {
        r.map(|(seq, text, at, person_id, mentions)| {
            let edits = edits.remove(&seq).unwrap_or_default();
            Reply {
                seq,
                text: edits
                    .last()
                    .map(|e| e.text.clone())
                    .unwrap_or_else(|| text.clone()),
                original_text: text,
                at,
                author_name: people.name(person_id.as_deref()),
                mentions: people.mentions(&mentions),
                mine: people.same(person_id.as_deref(), people.me.as_deref()),
                person_id,
                edits,
            }
        })
    })
    .collect()
}

fn edits(conn: &Connection, id: &str) -> rusqlite::Result<Vec<CommentEdit>> {
    let mut st =
        conn.prepare("SELECT seq, text, at FROM paper_comment_edits WHERE comment_id = ?1 ORDER BY seq")?;
    let rows = st.query_map([id], |r| {
        Ok(CommentEdit {
            seq: r.get(0)?,
            text: r.get(1)?,
            at: r.get(2)?,
        })
    })?;
    rows.collect()
}

fn view(
    conn: &Connection,
    c: Row,
    segs: &HashMap<String, String>,
    people: &People,
) -> rusqlite::Result<CommentView> {
    let anchor = anchor(conn, &c, segs)?;
    let replies = replies(conn, &c.id, people)?;
    let edits = edits(conn, &c.id)?;
    let text = edits
        .last()
        .map(|e| e.text.clone())
        .unwrap_or_else(|| c.text.clone());
    let student = c.author == "student";
    Ok(CommentView {
        mine: student && people.same(c.person_id.as_deref(), people.me.as_deref()),
        author_name: if student {
            people.name(c.person_id.as_deref())
        } else {
            None
        },
        mentions: people.mentions(&c.mentions),
        id: c.id,
        document_id: c.document_id,
        segment_id: c.segment_id,
        start: c.start,
        end: c.end,
        quote: c.quote,
        anchored_revision: c.anchored_revision,
        original_text: c.text,
        text,
        author: c.author,
        ai_session_id: c.ai_session_id,
        status: c.status,
        revision: c.revision,
        created_at: c.created_at,
        updated_at: c.updated_at,
        replies,
        anchor,
        person_id: c.person_id,
        kind: c.kind,
        source: c.source,
        withdrawn_at: c.withdrawn_at,
        edits,
    })
}

fn body_segments(
    conn: &Connection,
    doc: Id<kinds::Document>,
) -> rusqlite::Result<(Vec<String>, HashMap<String, String>)> {
    let body = crate::documents::get(conn, doc)?
        .map(|d| d.body)
        .unwrap_or_else(crate::documents::empty_body);
    let list = crate::documents::text_segments(&body);
    let order = list.iter().map(|(s, _)| s.clone()).collect();
    Ok((order, list.into_iter().collect()))
}

/// Every comment on a document (resolved and dismissed ones too), in the order they appear in
/// the paper; comments whose words are gone come last, oldest first.
pub fn list(conn: &Connection, doc: Id<kinds::Document>) -> rusqlite::Result<Vec<CommentView>> {
    list_for(conn, doc, None)
}

/// As [`list`], with `mine` set for the comments `me` wrote (none: the owner).
pub fn list_for(
    conn: &Connection,
    doc: Id<kinds::Document>,
    me: Option<&str>,
) -> rusqlite::Result<Vec<CommentView>> {
    let people = People::read(conn, me)?;
    let (order, segs) = body_segments(conn, doc)?;
    let pos: HashMap<&str, usize> = order.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM paper_comments WHERE document_id = ?1 ORDER BY created_at, id"
    ))?;
    let rows: Vec<Row> = st.query_map([doc.to_string()], row)?.collect::<Result<_, _>>()?;
    let mut out = rows
        .into_iter()
        .map(|r| view(conn, r, &segs, &people))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    out.sort_by_key(|c| match (&c.anchor.segment_id, c.anchor.start) {
        (Some(s), Some(start)) => (
            0,
            pos.get(s.as_str()).copied().unwrap_or(usize::MAX),
            start,
            c.created_at,
        ),
        _ => (1, 0, 0, c.created_at),
    });
    Ok(out)
}

/// One comment, anchored against its document as it is now.
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<CommentView>> {
    get_for(conn, id, None)
}

/// As [`get`], with `mine` set for `me` (none: the owner).
pub fn get_for(conn: &Connection, id: &str, me: Option<&str>) -> rusqlite::Result<Option<CommentView>> {
    let Some(r) = conn
        .query_row(
            &format!("SELECT {COLS} FROM paper_comments WHERE id = ?1"),
            [id],
            row,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let doc: Id<kinds::Document> = r.document_id.parse().map_err(|e: csm::IdError| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, e.to_string().into())
    })?;
    let (_, segs) = body_segments(conn, doc)?;
    let people = People::read(conn, me)?;
    view(conn, r, &segs, &people).map(Some)
}

// ---------------------------------------------------------------------------------------------
// Writing

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewComment {
    document_id: String,
    /// The revision of the paper the range refers to (the one the window saw saved).
    revision: u64,
    segment_id: String,
    start: u32,
    end: u32,
    text: String,
    /// `praise`, `suggestion`, `question` or `must_fix` (optional).
    #[serde(default)]
    kind: Option<String>,
    /// Group members the comment is meant for (person ids from the record's members).
    #[serde(default)]
    mentions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyText {
    text: String,
    #[serde(default)]
    mentions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditText {
    text: String,
}

/// The person acting, as text (none: the owner, or the assistant).
fn me(ctx: &HandlerCtx<'_>) -> Option<String> {
    ctx.actor().person_id().map(|p| p.to_string())
}

/// Mentions checked against the record's members, without repeats, as stored (a JSON list).
fn checked_mentions(ctx: &HandlerCtx<'_>, list: &[String]) -> Result<String, ErrorEnvelope> {
    if list.len() > MAX_MENTIONS {
        return Err(invalid(ctx, "A comment can mention up to 20 group members."));
    }
    let people = People::read(ctx.tx(), None).map_err(|e| storage(ctx, e))?;
    let mut out: Vec<&str> = Vec::new();
    for p in list {
        if !people.names.contains_key(p) {
            return Err(invalid(
                ctx,
                "Only members of this project's group can be mentioned.",
            ));
        }
        if !out.contains(&p.as_str()) {
            out.push(p);
        }
    }
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "[]".into()))
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "comments write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save the comment. Nothing was changed.",
    )
}

fn clean_text(ctx: &HandlerCtx<'_>, t: &str) -> Result<String, ErrorEnvelope> {
    let t = t.trim();
    if t.is_empty() {
        return Err(invalid(ctx, "Write the comment first."));
    }
    if t.chars().count() > MAX_TEXT {
        return Err(invalid(ctx, "A comment can be up to 4,000 characters."));
    }
    Ok(t.to_string())
}

fn emit(ctx: &mut HandlerCtx<'_>, event: &str, id: &str) -> Result<Value, ErrorEnvelope> {
    emit_with(ctx, event, id, json!({}))
}

/// Emit `event` for comment `id`, with `extra` fields added to the payload.
fn emit_with(ctx: &mut HandlerCtx<'_>, event: &str, id: &str, extra: Value) -> Result<Value, ErrorEnvelope> {
    let who = me(ctx);
    let v = get_for(ctx.tx(), id, who.as_deref())
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "comment vanished"))?;
    let body = serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let mut payload = json!({
            "comment_id": v.id,
            "document_id": v.document_id,
            "segment_id": v.segment_id,
            "start": v.start,
            "end": v.end,
            "quote": v.quote.chars().take(2_000).collect::<String>(),
            "text": v.text,
            "author": v.author,
            "ai_session_id": v.ai_session_id,
            "status": v.status,
            "replies": v.replies.len(),
            "person_id": v.person_id,
            "kind": v.kind,
            "source": v.source,
            "mentions": v.mentions.iter().map(|m| m.person_id.clone()).collect::<Vec<_>>(),
            "edits": v.edits.len(),
            "withdrawn": v.withdrawn_at.is_some(),
    });
    if let (Some(p), Value::Object(x)) = (payload.as_object_mut(), extra) {
        p.extend(x);
    }
    ctx.emit(event, Some(id.to_string()), Some(Revision(v.revision)), payload);
    Ok(body)
}

/// A proposal made from a Review finding: the exchange it was in and the finding's place in it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FromReview {
    message_id: String,
    finding: u32,
}

struct Insert {
    doc: Id<kinds::Document>,
    segment_id: String,
    start: u32,
    end: u32,
    quote: String,
    revision: u64,
    text: String,
    assistant: Option<String>,
    review: Option<(String, u32)>,
    kind: Option<String>,
    /// Checked mentions, as stored (a JSON list).
    mentions: String,
}

fn session_live(ctx: &HandlerCtx<'_>, session: &str) -> Result<(), ErrorEnvelope> {
    let live: Option<Option<i64>> = ctx
        .tx()
        .query_row(
            "SELECT deleted_at FROM ai_sessions WHERE id = ?1",
            [session],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    if !matches!(live, Some(None)) {
        return Err(invalid(
            ctx,
            "The assistant proposes comments only inside a recorded session.",
        ));
    }
    Ok(())
}

fn insert(ctx: &mut HandlerCtx<'_>, c: Insert) -> Result<Value, ErrorEnvelope> {
    if let Some(session) = &c.assistant {
        session_live(ctx, session)?;
    }
    let id: Id<kinds::Comment> = Id::new();
    let now = csm::now_ms();
    let (review_message, review_finding) = match &c.review {
        Some((m, f)) => (Some(m.clone()), Some(*f)),
        None => (None, None),
    };
    let person = if c.assistant.is_some() { None } else { me(ctx) };
    // The student who owns the paper, or another member of the group. Instructor feedback is
    // never written by a command here (a later, signed layer).
    let source = {
        let people = People::read(ctx.tx(), None).map_err(|e| storage(ctx, e))?;
        if person.is_some() && people.owner.is_some() && !people.same(person.as_deref(), None) {
            "member"
        } else {
            "student"
        }
    };
    ctx.tx()
        .execute(
            "INSERT INTO paper_comments (id, document_id, segment_id, char_start, char_end, quote,
                    anchored_revision, text, author, ai_session_id, status, revision, created_at,
                    updated_at, review_message_id, review_finding, person_id, kind, source, mentions)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                id.to_string(),
                c.doc.to_string(),
                c.segment_id,
                c.start,
                c.end,
                c.quote,
                c.revision,
                c.text,
                if c.assistant.is_some() {
                    "assistant"
                } else {
                    "student"
                },
                c.assistant,
                if c.assistant.is_some() {
                    "suggested"
                } else {
                    "open"
                },
                now,
                review_message,
                review_finding,
                person,
                c.kind,
                source,
                c.mentions,
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    emit(
        ctx,
        if c.assistant.is_some() {
            "comment.proposed"
        } else {
            "comment.added"
        },
        &id.to_string(),
    )
}

fn create(
    ctx: &mut HandlerCtx<'_>,
    payload: &Value,
    assistant: Option<String>,
) -> Result<Value, ErrorEnvelope> {
    let p: NewComment = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "That comment was not understood."))?;
    let text = clean_text(ctx, &p.text)?;
    if let Some(k) = &p.kind {
        if !KINDS.contains(&k.as_str()) {
            return Err(invalid(
                ctx,
                "A comment is praise, a suggestion, a question or a must-fix.",
            ));
        }
    }
    let mentions = checked_mentions(ctx, &p.mentions)?;
    let doc: Id<kinds::Document> = p
        .document_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a paper."))?;
    let d = crate::documents::get(ctx.tx(), doc)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That paper does not exist. Nothing was changed.",
            )
        })?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(ctx, "This paper is archived."));
    }
    if d.summary.revision.0 != p.revision {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The paper changed since this passage was selected. Nothing was changed; select the words again.",
        ));
    }
    let seg_text = crate::documents::text_segments(&d.body)
        .into_iter()
        .find(|(s, _)| *s == p.segment_id)
        .map(|(_, t)| t)
        .ok_or_else(|| invalid(ctx, "That passage is not in the saved paper."))?;
    let len = seg_text.chars().count() as u32;
    if p.start >= p.end || p.end > len {
        return Err(invalid(ctx, "Select some words in the passage to comment on."));
    }
    // The commented words, read by Folio from the saved paper.
    let quote = chars(&seg_text, p.start as usize, p.end as usize);
    if quote.trim().is_empty() {
        return Err(invalid(ctx, "Select some words, not only spaces."));
    }
    insert(
        ctx,
        Insert {
            doc,
            segment_id: p.segment_id,
            start: p.start,
            end: p.end,
            quote,
            revision: p.revision,
            text,
            assistant,
            review: None,
            kind: p.kind,
            mentions,
        },
    )
}

/// The label a Review finding carries, in the words the Assistant panel shows.
pub fn finding_label(f: &csm::ReviewFinding) -> String {
    let severity = match f.severity {
        csm::ReviewSeverity::Problem => "Problem",
        csm::ReviewSeverity::Concern => "Concern",
        csm::ReviewSeverity::Strength => "Strength",
    };
    let kind = match f.kind {
        csm::ReviewKind::Requirement => "Assignment",
        csm::ReviewKind::Argument => "Argument",
        csm::ReviewKind::Evidence => "Evidence",
        csm::ReviewKind::Citation => "Citation",
        csm::ReviewKind::Organisation => "Organisation",
        csm::ReviewKind::Clarity => "Clarity",
    };
    format!("{severity} \u{b7} {kind}")
}

/// `comment.propose` from a Review finding: Folio reads the finding from the recorded exchange
/// (never from the window), anchors it to the paragraph it points at in the version that was
/// reviewed (to the quoted words when they are there word for word), and writes the finding's
/// label and text as the suggested comment.
fn propose_from_review(
    ctx: &mut HandlerCtx<'_>,
    payload: &Value,
    session: String,
) -> Result<Value, ErrorEnvelope> {
    let p: FromReview = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "That proposal was not understood."))?;
    let row: Option<(String, Option<String>, Option<String>)> = ctx
        .tx()
        .query_row(
            "SELECT session_id, answer, paper FROM ai_messages WHERE id = ?1 AND role = 'assistant'",
            [&p.message_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let Some((owner, answer, paper)) = row else {
        return Err(invalid(ctx, "That review is not on record."));
    };
    if owner != session {
        return Err(invalid(ctx, "That review belongs to another session."));
    }
    let answer: csm::CheckedAnswer = answer
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok())
        .ok_or_else(|| invalid(ctx, "That review has no checked findings."))?;
    let pc: csm::PaperContext = paper
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok())
        .ok_or_else(|| invalid(ctx, "That exchange was not a review of the paper."))?;
    let f = answer
        .findings
        .get(p.finding as usize)
        .ok_or_else(|| invalid(ctx, "That finding is not in the review."))?;
    let seg = f.segment_id.clone().ok_or_else(|| {
        invalid(
            ctx,
            "This finding is about the paper as a whole, not one paragraph, so it cannot be a comment.",
        )
    })?;
    let d = crate::documents::get(ctx.tx(), pc.document_id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That paper does not exist. Nothing was changed.",
            )
        })?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(ctx, "This paper is archived."));
    }
    // The paragraph as it was when reviewed.
    let body = if d.summary.revision.0 == pc.revision {
        d.body
    } else {
        crate::documents::version(ctx.tx(), pc.document_id, pc.revision)
            .map_err(|e| storage(ctx, e))?
            .ok_or_else(|| invalid(ctx, "The reviewed version is not on record."))?
            .body
    };
    let seg_text = crate::documents::text_segments(&body)
        .into_iter()
        .find(|(s, _)| *s == seg)
        .map(|(_, t)| t)
        .ok_or_else(|| invalid(ctx, "That paragraph is not in the reviewed paper."))?;
    let len = seg_text.chars().count() as u32;
    let (start, end) = match f.quote.as_deref().filter(|_| f.quote_found == Some(true)) {
        Some(q) => match seg_text.find(q) {
            Some(b) => {
                let s = seg_text[..b].chars().count() as u32;
                (s, s + q.chars().count() as u32)
            }
            None => (0, len),
        },
        None => (0, len),
    };
    let quote = chars(&seg_text, start as usize, end as usize);
    if quote.trim().is_empty() {
        return Err(invalid(ctx, "That paragraph is empty."));
    }
    let exists: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM paper_comments WHERE review_message_id = ?1 AND review_finding = ?2)",
            params![p.message_id, p.finding],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if exists {
        return Err(invalid(ctx, "This finding is already a comment on the paper."));
    }
    let text: String = format!("{}: {}", finding_label(f), f.text)
        .chars()
        .take(MAX_TEXT)
        .collect();
    insert(
        ctx,
        Insert {
            doc: pc.document_id,
            segment_id: seg,
            start,
            end,
            quote,
            revision: pc.revision,
            text,
            assistant: Some(session),
            review: Some((p.message_id, p.finding)),
            kind: None,
            mentions: "[]".into(),
        },
    )
}

fn add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    create(ctx, payload, None)
}

fn propose(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(ErrorCode::AuthDenied, "Only the assistant proposes comments."));
    };
    if payload.get("message_id").is_some() {
        return propose_from_review(ctx, payload, session_id.to_string());
    }
    create(ctx, payload, Some(session_id.to_string()))
}

/// The comment the command targets, at the revision the caller saw.
fn current(ctx: &HandlerCtx<'_>) -> Result<CommentView, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which comment this is for."))?;
    if t.record_id.parse::<Id<kinds::Comment>>().is_err() {
        return Err(invalid(ctx, "That is not a comment."));
    }
    let who = me(ctx);
    let c = get_for(ctx.tx(), &t.record_id, who.as_deref())
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That comment does not exist. Nothing was changed.",
            )
        })?;
    if t.expected_revision != Some(Revision(c.revision)) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This comment changed since you opened it. Nothing was changed; reload to see the latest.",
        ));
    }
    Ok(c)
}

fn set_status(
    ctx: &mut HandlerCtx<'_>,
    from: &[&str],
    to: &str,
    event: &str,
    refusal: &str,
) -> Result<Value, ErrorEnvelope> {
    let c = current(ctx)?;
    if c.withdrawn_at.is_some() {
        return Err(invalid(ctx, "This comment was withdrawn by its writer."));
    }
    if !from.contains(&c.status.as_str()) {
        return Err(invalid(ctx, refusal));
    }
    let n = ctx
        .tx()
        .execute(
            "UPDATE paper_comments SET status = ?1, revision = revision + 1, updated_at = ?2
             WHERE id = ?3 AND revision = ?4",
            params![to, csm::now_ms(), c.id, c.revision],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This comment changed. Nothing was changed.",
        ));
    }
    emit(ctx, event, &c.id)
}

fn resolve(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(
        ctx,
        &["open"],
        "resolved",
        "comment.resolved",
        "Only an open comment can be resolved.",
    )
}

fn reopen(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(
        ctx,
        &["resolved"],
        "open",
        "comment.reopened",
        "Only a resolved comment can be reopened.",
    )
}

fn keep(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(
        ctx,
        &["suggested"],
        "open",
        "comment.kept",
        "Only a suggested comment can be kept.",
    )
}

fn dismiss(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(
        ctx,
        &["suggested"],
        "dismissed",
        "comment.dismissed",
        "Only a suggested comment can be dismissed.",
    )
}

fn reply(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ReplyText = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "That reply was not understood."))?;
    let text = clean_text(ctx, &p.text)?;
    let mentions = checked_mentions(ctx, &p.mentions)?;
    let c = current(ctx)?;
    if c.withdrawn_at.is_some() {
        return Err(invalid(ctx, "This comment was withdrawn by its writer."));
    }
    if !matches!(c.status.as_str(), "open" | "resolved") {
        return Err(invalid(ctx, "Keep the suggested comment before replying to it."));
    }
    let now = csm::now_ms();
    let next = c.replies.iter().map(|r| r.seq).max().unwrap_or(0) + 1;
    ctx.tx()
        .execute(
            "INSERT INTO paper_comment_replies (comment_id, seq, text, at, person_id, mentions)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![c.id, next, text, now, me(ctx), mentions],
        )
        .map_err(|e| storage(ctx, e))?;
    let n = ctx
        .tx()
        .execute(
            "UPDATE paper_comments SET revision = revision + 1, updated_at = ?1 WHERE id = ?2 AND revision = ?3",
            params![now, c.id, c.revision],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This comment changed. Nothing was changed.",
        ));
    }
    emit_with(
        ctx,
        "comment.replied",
        &c.id,
        json!({ "reply_text": text, "reply_seq": next }),
    )
}

/// The comment the command targets, when the person acting wrote it.
fn own(ctx: &HandlerCtx<'_>, what: &str) -> Result<CommentView, ErrorEnvelope> {
    let c = current(ctx)?;
    if !c.mine {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            &format!("Only the person who wrote a comment can {what} it. Nothing was changed."),
        ));
    }
    if c.withdrawn_at.is_some() {
        return Err(invalid(ctx, "This comment was already withdrawn."));
    }
    Ok(c)
}

fn bump(ctx: &HandlerCtx<'_>, c: &CommentView, now: i64, withdraw: bool) -> Result<(), ErrorEnvelope> {
    let n = ctx
        .tx()
        .execute(
            if withdraw {
                "UPDATE paper_comments SET withdrawn_at = ?1, revision = revision + 1, updated_at = ?1
                 WHERE id = ?2 AND revision = ?3"
            } else {
                "UPDATE paper_comments SET revision = revision + 1, updated_at = ?1 WHERE id = ?2 AND revision = ?3"
            },
            params![now, c.id, c.revision],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This comment changed. Nothing was changed.",
        ));
    }
    Ok(())
}

/// `comment.edit`: the writer changes their comment's words. The words before stay on record
/// (the original in the comment, every edit in `paper_comment_edits`), and the event carries
/// both, so an edit is never silent.
fn edit(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: EditText =
        serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "That edit was not understood."))?;
    let text = clean_text(ctx, &p.text)?;
    let c = own(ctx, "edit")?;
    if c.source == "instructor_feedback" {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Your instructor's comment is theirs: only a new feedback file they sign can change it. Reply to it instead. Nothing was changed.",
        ));
    }
    if c.author != "student" || !matches!(c.status.as_str(), "open" | "resolved") {
        return Err(invalid(ctx, "Only an open or resolved comment can be edited."));
    }
    if text == c.text {
        return Err(invalid(ctx, "The words are the same as before."));
    }
    let now = csm::now_ms();
    let next = c.edits.iter().map(|e| e.seq).max().unwrap_or(0) + 1;
    ctx.tx()
        .execute(
            "INSERT INTO paper_comment_edits (comment_id, seq, text, at, person_id) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![c.id, next, text, now, me(ctx)],
        )
        .map_err(|e| storage(ctx, e))?;
    bump(ctx, &c, now, false)?;
    emit_with(
        ctx,
        "comment.edited",
        &c.id,
        json!({ "before": c.text, "edit_seq": next }),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyEdit {
    reply_seq: u32,
    text: String,
}

/// `comment.reply_edit` (ADR-0073): a reply's writer changes its words. The reply keeps its
/// first words; every edit is kept in `paper_comment_reply_edits`; the event carries the words
/// before, so the change is never silent.
fn reply_edit(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ReplyEdit =
        serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "That edit was not understood."))?;
    let text = clean_text(ctx, &p.text)?;
    let c = current(ctx)?;
    if c.withdrawn_at.is_some() {
        return Err(invalid(ctx, "This comment was withdrawn by its writer."));
    }
    let r = c
        .replies
        .iter()
        .find(|r| r.seq == p.reply_seq)
        .cloned()
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That reply is not here. Nothing was changed.",
            )
        })?;
    if !r.mine {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only the person who wrote a reply can edit it. Nothing was changed.",
        ));
    }
    if text == r.text {
        return Err(invalid(ctx, "The words are the same as before."));
    }
    let now = csm::now_ms();
    let next = r.edits.iter().map(|e| e.seq).max().unwrap_or(0) + 1;
    ctx.tx()
        .execute(
            "INSERT INTO paper_comment_reply_edits (comment_id, reply_seq, seq, text, at, person_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![c.id, r.seq, next, text, now, me(ctx)],
        )
        .map_err(|e| storage(ctx, e))?;
    bump(ctx, &c, now, false)?;
    emit_with(
        ctx,
        "comment.reply_edited",
        &c.id,
        json!({ "reply_seq": r.seq, "before": r.text, "edit_seq": next }),
    )
}

/// `comment.withdraw`: the writer takes their comment back. It leaves the margin and the
/// exports; it stays in the record and in the list, marked withdrawn.
fn withdraw(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let c = own(ctx, "withdraw")?;
    bump(ctx, &c, csm::now_ms(), true)?;
    emit(ctx, "comment.withdrawn", &c.id)
}

/// `comment.restore`: the writer undoes their withdrawal (Undo after Delete, ADR-0072). The
/// comment comes back as it was; the withdrawal and the restoration both stay in the record.
fn restore(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let c = current(ctx)?;
    if !c.mine {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only the person who wrote a comment can put it back. Nothing was changed.",
        ));
    }
    if c.withdrawn_at.is_none() {
        return Err(invalid(ctx, "This comment was not withdrawn."));
    }
    let now = csm::now_ms();
    let n = ctx
        .tx()
        .execute(
            "UPDATE paper_comments SET withdrawn_at = NULL, revision = revision + 1, updated_at = ?1
             WHERE id = ?2 AND revision = ?3",
            params![now, c.id, c.revision],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This comment changed. Nothing was changed.",
        ));
    }
    emit_with(
        ctx,
        "comment.restored",
        &c.id,
        json!({ "withdrawn_at": c.withdrawn_at }),
    )
}

// ---------------------------------------------------------------------------------------------
// Exports (ADR-0066)

/// A comment as the exports need it, numbered in the order it appears in the paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportComment {
    pub number: u32,
    pub segment_id: String,
    pub start: u32,
    pub end: u32,
    /// The writer's name ("Assistant (kept)" for a kept proposal; "Student" when the record
    /// names no one).
    pub author: String,
    /// A stable key for the writer (their person id, "owner" or "assistant"), for colours.
    pub person_key: String,
    pub at: i64,
    pub text: String,
    pub kind: Option<String>,
    pub resolved: bool,
    pub replies: Vec<ExportReply>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportReply {
    pub author: String,
    pub at: i64,
    pub text: String,
}

/// The paper's comments for an export: open and resolved ones still on words in the paper,
/// in reading order. Suggestions not kept, dismissed and withdrawn comments, and comments whose
/// words are gone, are left out.
pub fn for_export(conn: &Connection, doc: Id<kinds::Document>) -> rusqlite::Result<Vec<ExportComment>> {
    let people = People::read(conn, None)?;
    let mut out = Vec::new();
    for c in list(conn, doc)? {
        let (Some(seg), Some(start), Some(end)) = (c.anchor.segment_id.clone(), c.anchor.start, c.anchor.end)
        else {
            continue;
        };
        if c.withdrawn_at.is_some() || !matches!(c.status.as_str(), "open" | "resolved") {
            continue;
        }
        let student = c.author == "student";
        let author = if student {
            c.author_name.clone().unwrap_or_else(|| "Student".into())
        } else {
            "Assistant (kept)".into()
        };
        let person_key = if student {
            people
                .norm(c.person_id.as_deref())
                .unwrap_or_else(|| "owner".into())
        } else {
            "assistant".into()
        };
        out.push(ExportComment {
            number: out.len() as u32 + 1,
            segment_id: seg,
            start,
            end,
            author,
            person_key,
            at: c.created_at,
            text: c.text.clone(),
            kind: c.kind.clone(),
            resolved: c.status == "resolved",
            replies: c
                .replies
                .iter()
                .map(|r| ExportReply {
                    author: r.author_name.clone().unwrap_or_else(|| "Student".into()),
                    at: r.at,
                    text: r.text.clone(),
                })
                .collect(),
        });
    }
    Ok(out)
}

/// The body with each comment's words carrying a `folioComment` mark with its number (text
/// split where a comment starts or ends; inline atoms inside a range carry it too). Offsets are
/// the core's plain text of each passage, as comments are anchored. Nothing else changes.
pub fn mark_body(body: &Value, comments: &[(u32, String, u32, u32)]) -> Value {
    let mut by_seg: HashMap<&str, Vec<(u32, u32, u32)>> = HashMap::new();
    for (n, seg, s, e) in comments {
        by_seg.entry(seg.as_str()).or_default().push((*n, *s, *e));
    }
    fn go(n: &Value, by_seg: &HashMap<&str, Vec<(u32, u32, u32)>>) -> Value {
        let seg = n.pointer("/attrs/segmentId").and_then(Value::as_str);
        if let (Some(ranges), Some(content)) = (
            seg.and_then(|s| by_seg.get(s)),
            n.get("content").and_then(Value::as_array),
        ) {
            if content.iter().all(|k| k.get("content").is_none()) {
                let mut out = n.clone();
                out["content"] = Value::Array(mark_inlines(content, ranges));
                return out;
            }
        }
        match n.get("content").and_then(Value::as_array) {
            Some(c) => {
                let mut out = n.clone();
                out["content"] = Value::Array(c.iter().map(|k| go(k, by_seg)).collect());
                out
            }
            None => n.clone(),
        }
    }
    go(body, &by_seg)
}

fn with_mark(n: &Value, ids: &[u32]) -> Value {
    let mut out = n.clone();
    if ids.is_empty() {
        return out;
    }
    let mut marks = out
        .get("marks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    marks.push(json!({ "type": "folioComment", "attrs": { "ids": ids } }));
    out["marks"] = Value::Array(marks);
    out
}

fn mark_inlines(content: &[Value], ranges: &[(u32, u32, u32)]) -> Vec<Value> {
    let covering = |at: u32| -> Vec<u32> {
        ranges
            .iter()
            .filter(|(_, s, e)| *s <= at && at < *e)
            .map(|(n, _, _)| *n)
            .collect()
    };
    let mut out = Vec::new();
    let mut at = 0u32;
    for k in content {
        if k.get("type").and_then(Value::as_str) == Some("text") {
            let text = k.get("text").and_then(Value::as_str).unwrap_or("");
            let chars: Vec<char> = text.chars().collect();
            let mut piece = String::new();
            let mut ids = covering(at);
            for (i, ch) in chars.iter().enumerate() {
                let here = covering(at + i as u32);
                if here != ids && !piece.is_empty() {
                    let mut t = k.clone();
                    t["text"] = Value::String(std::mem::take(&mut piece));
                    out.push(with_mark(&t, &ids));
                }
                ids = here;
                piece.push(*ch);
            }
            if !piece.is_empty() {
                let mut t = k.clone();
                t["text"] = Value::String(piece);
                out.push(with_mark(&t, &ids));
            }
            at += chars.len() as u32;
        } else {
            let len = crate::documents::plain_text(k).chars().count() as u32;
            let ids = if len == 0 { Vec::new() } else { covering(at) };
            out.push(with_mark(k, &ids));
            at += len;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_occurrence_wins() {
        let t = "risk and risk and risk";
        assert_eq!(find_near(t, "risk", 0), Some(0));
        assert_eq!(find_near(t, "risk", 10), Some(9));
        assert_eq!(find_near(t, "risk", 30), Some(18));
        assert_eq!(
            find_near("Łódź risk", "risk", 0),
            Some(5),
            "offsets are characters"
        );
        assert_eq!(find_near(t, "gone", 0), None);
        assert_eq!(chars("Łódź risk", 5, 9), "risk");
    }

    #[test]
    fn marking_splits_words_at_the_core_offsets() {
        let body = json!({ "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": "s1" }, "content": [
            { "type": "text", "text": "Łódź is ", "marks": [{ "type": "bold" }] },
            { "type": "citation", "attrs": { "citationId": "c" } },
            { "type": "text", "text": " cold." },
        ]}]});
        // "Łódź is [citation] cold.": comment 1 on "is [citation] co", comment 2 on "cold".
        let m = mark_body(&body, &[(1, "s1".into(), 5, 21), (2, "s1".into(), 19, 23)]);
        let c = m["content"][0]["content"].as_array().expect("inlines").clone();
        let texts: Vec<(String, Vec<u64>)> = c
            .iter()
            .map(|k| {
                let ids = k["marks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| m["type"] == "folioComment")
                    .flat_map(|m| m["attrs"]["ids"].as_array().cloned().unwrap_or_default())
                    .filter_map(|v| v.as_u64())
                    .collect();
                (k["text"].as_str().unwrap_or("[citation]").to_string(), ids)
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                ("Łódź ".into(), vec![]),
                ("is ".into(), vec![1]),
                ("[citation]".into(), vec![1]),
                (" ".into(), vec![1]),
                ("co".into(), vec![1, 2]),
                ("ld".into(), vec![2]),
                (".".into(), vec![]),
            ]
        );
        assert_eq!(c[0]["marks"][0]["type"], "bold", "other marks are kept");
        assert_eq!(c[1]["marks"][0]["type"], "bold");
        assert_eq!(
            crate::documents::plain_text(&m),
            crate::documents::plain_text(&body),
            "the words are unchanged"
        );
    }
}
