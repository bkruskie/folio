//! Storage foundation (ADR-0005, ADR-0006, ADR-0015).
//!
//! * [`Database`]: a SQLite database in WAL mode with embedded, numbered migrations.
//!   All pending migrations apply in **one** transaction, after an automatic backup,
//!   so a failed upgrade leaves the previous schema and data untouched.
//! * [`BlobStore`]: content-addressed (SHA-256), write-once, read-only-after-write file store
//!   with hash verification on every read.
//!
//! This crate owns no domain records; owner modules define their own migrations.

mod blob;
mod db;

pub use blob::{BlobRef, BlobStore};
pub use db::{connect, harden, Database, Migration};

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("the copy was cancelled; nothing was stored")]
    Cancelled,
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error(
        "migration {version} failed; database left at its previous version (backup: {backup:?}): {message}"
    )]
    MigrationFailed {
        version: u32,
        message: String,
        backup: Option<PathBuf>,
    },
    #[error("applied migration {version} does not match the embedded definition (checksum drift)")]
    MigrationDrift { version: u32 },
    #[error("database schema version {found} is newer than this build knows ({known}); refusing to open")]
    NewerSchema { found: u32, known: u32 },
    #[error("migration list is invalid: {0}")]
    InvalidMigrations(String),
    #[error("blob {0} failed verification: contents do not match its hash")]
    BlobTampered(String),
    #[error("blob {0} not found")]
    BlobMissing(String),
    #[error("invalid blob hash")]
    InvalidHash,
}

pub type Result<T> = std::result::Result<T, StorageError>;
