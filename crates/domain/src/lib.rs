//! # Trusted core
//!
//! Every state change in Folio goes through one pipeline ([`Core::execute`]):
//!
//! 1. **Decode**: reject unknown contract versions and unknown commands.
//! 2. **Actor**: taken from the trusted [`Session`], never from the payload.
//! 3. **Authorize**: deny by default. The assistant may propose and suggest; only the
//!    student accepts, decides or changes the paper.
//! 4. **Scope**: the core resolves the project itself; a mismatching project ID is rejected.
//! 5. **Idempotency**: same key + same payload replays the stored result; same key + different
//!    payload is a conflict.
//! 6. **Handler**: runs inside one immediate SQLite transaction, emitting events.
//! 7. **Commit**: events go into the transactional outbox in the same transaction, then the
//!    dispatcher delivers them (at-least-once, ordered per stream).
//!
//! No handler can skip a step, because handlers never see the raw envelope.

pub mod annotations;
pub mod archive;
pub mod assets;
pub mod assignment;
pub mod assistant;
pub mod audit;
pub mod authz;
pub mod backups;
pub mod capture;
pub mod citecheck;
pub mod claims;
pub mod comments;
pub mod compare;
pub mod compute;
pub mod documents;
pub mod drafts;
pub mod feedback;
pub mod fileintel;
pub mod find;
pub mod group;
pub mod insight;
pub mod integrity;
pub mod knowledge;
pub mod layout;
pub mod learning;
pub mod maps;
pub mod merge;
pub mod migrations;
pub mod models;
pub mod ocrwords;
pub mod originality;
pub mod outbox;
pub mod paperfigures;
pub mod people;
mod pipeline;
pub mod problems;
pub mod project;
pub mod provenance;
pub mod provreport;
pub mod reference;
pub mod replay;
pub mod research;
pub mod retrieval;
pub mod roles;
pub mod scheduler;
pub mod search;
pub mod settings;
pub mod sourcedetails;
pub mod sourcemgr;
pub mod stylechange;
pub mod tasks;
pub mod vision;
pub mod writing;

pub use authz::{ActorClass, Policy};
pub use outbox::{dispatch_pending, Subscriber};
pub use pipeline::{CommandOutcome, CommandSpec, Core, Handler, HandlerCtx, Scope, Session};
