//! Project packages (`.folio` files), backups and network status.
//!
//! A `.folio` file is one project, whole: its database (with the hash-chained record), every stored
//! source file and its snapshots. Packages may be encrypted with a password the student chooses;
//! the password is never stored or logged.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

/// What a package holds, as read and checked from the package itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackageInfo {
    /// Always `folio.package/1` for this version.
    pub format: String,
    #[ts(type = "string")]
    pub project_id: crate::Id<crate::kinds::Project>,
    pub name: String,
    #[ts(type = "number")]
    pub exported_at: TimestampMs,
    pub encrypted: bool,
    /// Files inside (the database and every stored source file).
    pub entries: u32,
    #[ts(type = "number")]
    pub bytes: u64,
    /// Events in the project's record, and its fingerprint (the last hash of the chain).
    #[ts(type = "number")]
    pub events: u64,
    pub fingerprint: String,
    /// True when the record's hash chain verified from the first event to the last.
    pub record_intact: bool,
}

/// How often Folio backs projects up, and how many backups it keeps per project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BackupSettings {
    pub enabled: bool,
    /// Hours between automatic backups of a project that changed (1–720).
    pub interval_hours: u32,
    /// Backups kept per project; older ones are removed (1–100).
    pub keep: u32,
    pub revision: Revision,
}

/// `settings.backups.set` (target `{ record_id: "backups", expected_revision }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetBackupSettings {
    pub enabled: bool,
    pub interval_hours: u32,
    pub keep: u32,
}

/// One automatic or manual backup of a project, kept as a `.folio` package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BackupEntry {
    /// The backup's file name (`<time>.folio`); the folder is Folio's own, never chosen by the window.
    pub file: String,
    #[ts(type = "string")]
    pub project_id: crate::Id<crate::kinds::Project>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    #[ts(type = "number")]
    pub bytes: u64,
}

/// Network isolation (`settings.network.set`, target `{ record_id: "network", expected_revision }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetNetwork {
    /// On by default: Folio makes no network request at all, even ones the student starts.
    pub strict_isolation: bool,
}

/// What the offline indicator shows. Every field is a fact about this build and this session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NetworkStatus {
    pub strict_isolation: bool,
    /// Outbound requests Folio has made in this session (always 0 in this build: it has no
    /// outbound client).
    #[ts(type = "number")]
    pub outbound_requests: u64,
    /// Local-only services running now, all bound to 127.0.0.1 (e.g. "model server").
    pub loopback_services: Vec<String>,
    /// Whether Folio Capture's receiver is listening now (127.0.0.1 only), and on which port.
    pub capture_listening: bool,
    pub capture_port: Option<u16>,
    /// One plain sentence for the indicator.
    pub summary: String,
    pub revision: Revision,
}
