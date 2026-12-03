use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;
use sha2::{Digest, Sha256};

use csm::{
    kinds, Actor, CommandEnvelope, ErrorCode, ErrorEnvelope, EventEnvelope, Id, Revision, CONTRACT_VERSION,
};
use storage::{Database, Migration};

use crate::authz::Policy;
use crate::outbox::{dispatch_pending, Subscriber};

/// The trusted session. Constructed only by the desktop shell from its own state;
/// nothing in a command can change who the actor is.
#[derive(Debug, Clone)]
pub struct Session {
    actor: Actor,
}

impl Session {
    /// Only the shell (trusted code) calls this.
    pub fn new(actor: Actor) -> Self {
        Self { actor }
    }
    pub fn actor(&self) -> &Actor {
        &self.actor
    }
}

/// Where a command's state lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The app database (e.g. creating a project).
    App,
    /// The currently open project's database: the paper, its sources, evidence, citations,
    /// AI sessions and its record all live in the project's own `.folio` file.
    Project,
}

/// Context given to a handler: a transaction and an event sink, nothing else.
pub struct HandlerCtx<'a> {
    tx: &'a Transaction<'a>,
    actor: &'a Actor,
    project_id: Option<Id<kinds::Project>>,
    correlation_id: &'a str,
    command_id: String,
    target: Option<csm::Target>,
    events: Vec<EventEnvelope>,
    root: Option<&'a Path>,
    open_project: Option<Id<kinds::Project>>,
    on_abort: Vec<Box<dyn FnOnce() + Send>>,
    after_commit: Vec<Box<dyn FnOnce() + Send>>,
}

impl<'a> HandlerCtx<'a> {
    pub fn tx(&self) -> &Transaction<'a> {
        self.tx
    }
    pub fn actor(&self) -> &Actor {
        self.actor
    }
    pub fn project_id(&self) -> Option<Id<kinds::Project>> {
        self.project_id
    }
    /// The command's correlation ID, for records a handler writes through its owner module.
    pub fn correlation_id(&self) -> &str {
        self.correlation_id
    }
    /// The record the caller is acting on and the revision they last saw (command envelope).
    /// Handlers that update a mutable record compare it with the stored revision and reject
    /// stale writes.
    pub fn target(&self) -> Option<&csm::Target> {
        self.target.as_ref()
    }
    /// Folio's data folder, for owner modules that keep files next to their records
    /// (the `project` module). `None` in cores built without one (tests of pure handlers).
    pub fn data_root(&self) -> Option<&Path> {
        self.root
    }
    /// The project open in this session, whatever this command's scope.
    pub fn open_project(&self) -> Option<Id<kinds::Project>> {
        self.open_project
    }
    /// Undo a file-system step if the command does not commit (handler error, failed write,
    /// failed commit). Runs in reverse order of registration.
    pub fn on_abort(&mut self, f: impl FnOnce() + Send + 'static) {
        self.on_abort.push(Box::new(f));
    }
    /// Work that may only happen once the command has committed (e.g. removing files that the
    /// committed state no longer refers to). Failures there must be harmless and retryable.
    pub fn after_commit(&mut self, f: impl FnOnce() + Send + 'static) {
        self.after_commit.push(Box::new(f));
    }
    /// Record a fact; it is written to the outbox in this same transaction.
    pub fn emit(
        &mut self,
        event_type: &str,
        record_id: Option<String>,
        revision: Option<Revision>,
        payload: Value,
    ) {
        self.events.push(EventEnvelope {
            event_id: Id::new(),
            event_type: event_type.to_string(),
            schema_version: 1,
            occurred_at: csm::now_ms(),
            project_id: self.project_id,
            record_id,
            revision,
            actor: self.actor.clone(),
            correlation_id: self.correlation_id.to_string(),
            causation_id: Some(self.command_id.clone()),
            payload,
        });
    }
    /// Build an error with this command's correlation ID.
    pub fn error(&self, code: ErrorCode, summary: &str) -> ErrorEnvelope {
        ErrorEnvelope::new(code, summary, self.correlation_id)
    }
}

pub type Handler = fn(&mut HandlerCtx<'_>, &Value) -> Result<Value, ErrorEnvelope>;

/// A registered command: its type, where it runs, whether it is consequential, and its handler.
#[derive(Clone, Copy)]
pub struct CommandSpec {
    pub command_type: &'static str,
    pub scope: Scope,
    pub handler: Handler,
}

/// Result of a successful command.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandOutcome {
    pub result: Value,
    /// True when an idempotent retry returned the stored result without re-running.
    pub replayed: bool,
}

struct OpenProject {
    id: Id<kinds::Project>,
    db: Database,
}

/// The trusted core: command registry, policy, app database and the open project.
pub struct Core {
    commands: HashMap<&'static str, CommandSpec>,
    policy: Policy,
    app: Database,
    project: Option<OpenProject>,
    root: Option<std::path::PathBuf>,
}

impl Core {
    pub fn new(app: Database, policy: Policy) -> Self {
        Self {
            commands: HashMap::new(),
            policy,
            app,
            project: None,
            root: None,
        }
    }

    /// Give owner modules Folio's data folder (see [`HandlerCtx::data_root`]).
    pub fn with_data_root(mut self, root: &Path) -> Self {
        self.root = Some(root.to_path_buf());
        self
    }

    pub fn data_root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Close the open project's database, if any. Trusted code only.
    pub fn detach_project(&mut self) {
        self.project = None;
    }

    pub fn register(&mut self, spec: CommandSpec) -> &mut Self {
        self.commands.insert(spec.command_type, spec);
        self
    }

    /// Every registered command with the actor classes it is granted to, sorted by name. For
    /// audits and tests: the window acts as the user, so this is what it can reach.
    pub fn command_grants(&self) -> Vec<(&'static str, Vec<crate::authz::ActorClass>)> {
        let mut v: Vec<_> = self
            .commands
            .keys()
            .map(|k| (*k, self.policy.granted(k)))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Open a project database. Called by trusted code (the `project` module in M2).
    pub fn attach_project(
        &mut self,
        id: Id<kinds::Project>,
        path: &Path,
        migrations: &[Migration],
        backups: &Path,
    ) -> storage::Result<()> {
        let db = Database::open(path, migrations, backups)?;
        self.project = Some(OpenProject { id, db });
        Ok(())
    }

    pub fn open_project_id(&self) -> Option<Id<kinds::Project>> {
        self.project.as_ref().map(|p| p.id)
    }

    pub fn app_db(&self) -> &Database {
        &self.app
    }
    pub fn project_db(&self) -> Option<&Database> {
        self.project.as_ref().map(|p| &p.db)
    }

    /// Execute one command through every pipeline step. On any error nothing is written.
    pub fn execute(
        &mut self,
        session: &Session,
        cmd: &CommandEnvelope,
    ) -> Result<CommandOutcome, ErrorEnvelope> {
        // Client-supplied identifiers are bounded before they reach logs or storage.
        if !bounded_token(&cmd.correlation_id)
            || cmd.idempotency_key.as_deref().is_some_and(|k| !bounded_token(k))
        {
            return Err(ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "Request identifiers must be 1–128 printable characters. Nothing was changed.",
                "invalid",
            ));
        }
        let cid = cmd.correlation_id.as_str();
        let err = |code, s: &str| ErrorEnvelope::new(code, s, cid);

        // 1. Decode
        if cmd.contract_version != CONTRACT_VERSION {
            return Err(err(
                ErrorCode::ValidationContractVersion,
                "Unsupported contract version. Nothing was changed.",
            ));
        }
        let spec = *self.commands.get(cmd.command_type.as_str()).ok_or_else(|| {
            err(
                ErrorCode::ValidationUnknownCommand,
                "Unknown command. Nothing was changed.",
            )
        })?;

        // 2. Actor (from the session only)
        let actor = session.actor();

        // 3. Authorize (deny by default; the assistant may only propose, never decide)
        self.policy.check(actor, spec.command_type, cid)?;

        // 4. Scope: the core decides which database, never the caller
        let open_project = self.project.as_ref().map(|p| p.id);
        let root = self.root.as_deref();
        let (db, project_id) = match spec.scope {
            Scope::App => {
                if cmd.project_id.is_some() {
                    return Err(err(
                        ErrorCode::AuthScopeMismatch,
                        "This action does not apply to a project.",
                    ));
                }
                (&mut self.app, None)
            }
            Scope::Project => {
                let open = self.project.as_mut().ok_or_else(|| {
                    err(
                        ErrorCode::NotFoundProject,
                        "No project is open. Nothing was changed.",
                    )
                })?;
                if cmd.project_id != Some(open.id) {
                    return Err(err(
                        ErrorCode::AuthScopeMismatch,
                        "This request does not match the open project. Nothing was changed.",
                    ));
                }
                (&mut open.db, Some(open.id))
            }
        };

        let actor_key =
            serde_json::to_string(actor).map_err(|_| err(ErrorCode::InternalInvariant, "actor"))?;
        let payload_hash = hex::encode(Sha256::digest(
            format!("{}\n{}", cmd.command_type, canonical_json(&cmd.payload)).as_bytes(),
        ));
        let storage_err = |e: rusqlite::Error| {
            tracing::error!(correlation_id = cid, error = %e, "storage failure in command pipeline");
            err(
                ErrorCode::StorageIo,
                "Folio could not save this change. Nothing was changed.",
            )
        };

        let tx = db
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        // 5. Idempotency
        if let Some(key) = &cmd.idempotency_key {
            let prior: Option<(String, String)> = tx
                .query_row(
                    "SELECT payload_hash, result FROM idempotency WHERE actor = ?1 AND command_type = ?2 AND key = ?3",
                    params![actor_key, cmd.command_type, key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(storage_err)?;
            if let Some((hash, result)) = prior {
                if hash != payload_hash {
                    return Err(err(
                        ErrorCode::ConflictIdempotency,
                        "This request reuses an idempotency key with different content. Nothing was changed.",
                    ));
                }
                let result = serde_json::from_str(&result)
                    .map_err(|_| err(ErrorCode::InternalInvariant, "stored result"))?;
                return Ok(CommandOutcome {
                    result,
                    replayed: true,
                });
            }
        }

        // 6. Handler, inside the transaction
        let mut ctx = HandlerCtx {
            tx: &tx,
            actor,
            project_id,
            correlation_id: cid,
            command_id: cmd.command_id.to_string(),
            target: cmd.target.clone(),
            events: Vec::new(),
            root,
            open_project,
            on_abort: Vec::new(),
            after_commit: Vec::new(),
        };
        let handled = (spec.handler)(&mut ctx, &cmd.payload);
        let events = std::mem::take(&mut ctx.events);
        let on_abort = std::mem::take(&mut ctx.on_abort);
        let after_commit = std::mem::take(&mut ctx.after_commit);
        drop(ctx);
        let abort = |hooks: Vec<Box<dyn FnOnce() + Send>>| hooks.into_iter().rev().for_each(|f| f());

        // 7. Outbox, audit and idempotency records in the same transaction, then commit.
        //    Any failure rolls the transaction back and undoes registered file-system steps.
        let committed = handled.and_then(|result| {
            let at = csm::now_ms();
            for ev in &events {
                // The outbox and audit modules own their tables; the pipeline only calls them.
                crate::outbox::write(&tx, ev).map_err(storage_err)?;
                crate::audit::append(&tx, &cmd.command_type, ev).map_err(storage_err)?;
            }
            if let Some(key) = &cmd.idempotency_key {
                tx.execute(
                    "INSERT INTO idempotency (actor, command_type, key, payload_hash, result, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        actor_key,
                        cmd.command_type,
                        key,
                        payload_hash,
                        result.to_string(),
                        at
                    ],
                )
                .map_err(storage_err)?;
            }
            tx.commit().map_err(storage_err)?;
            Ok(result)
        });
        match committed {
            Ok(result) => {
                after_commit.into_iter().for_each(|f| f());
                Ok(CommandOutcome {
                    result,
                    replayed: false,
                })
            }
            Err(e) => {
                abort(on_abort);
                Err(e)
            }
        }
    }

    /// Deliver committed events from the app database and the open project.
    pub fn dispatch(&mut self, subscribers: &mut [&mut dyn Subscriber]) -> rusqlite::Result<usize> {
        let mut n = dispatch_pending(self.app.conn(), "app", subscribers)?;
        if let Some(p) = &self.project {
            n += dispatch_pending(p.db.conn(), &p.id.to_string(), subscribers)?;
        }
        Ok(n)
    }
}

/// 1–128 printable ASCII characters, no whitespace.
fn bounded_token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic())
}

/// JSON with object keys sorted, so semantically equal payloads hash equally.
fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", Value::String(k.clone()), canonical_json(&m[k])))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical_json).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::canonical_json;
    use serde_json::json;

    #[test]
    fn canonical_json_ignores_key_order() {
        assert_eq!(
            canonical_json(&json!({"b": 1, "a": [ {"y": 2, "x": 1} ]})),
            canonical_json(&json!({"a": [ {"x": 1, "y": 2} ], "b": 1}))
        );
        assert_ne!(
            canonical_json(&json!({"a": 1})),
            canonical_json(&json!({"a": "1"}))
        );
    }
}
