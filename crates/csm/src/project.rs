//! Project and activity contracts (M2). The `project` module is the only writer of projects;
//! the `audit` module is append-only and written by the command pipeline itself.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Actor, Revision, TimestampMs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProjectStatus {
    Active,
    Archived,
}

/// A project as listed in the Workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProjectSummary {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Project>,
    pub name: String,
    pub status: ProjectStatus,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    #[ts(type = "number")]
    pub updated_at: TimestampMs,
    #[ts(type = "number | null")]
    pub last_opened_at: Option<TimestampMs>,
    /// False when the project's folder is missing on disk (moved or deleted outside Folio).
    pub folder_present: bool,
}

/// `project.create`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateProject {
    pub name: String,
}

/// `project.rename` (target: the project and the revision you saw)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RenameProject {
    pub name: String,
}

/// `project.delete` (target: the project and the revision you saw). The name must be typed
/// exactly; a backup is taken before anything is removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DeleteProject {
    pub confirm_name: String,
}

/// `project.restore`: bring back a deleted project from its automatic backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RestoreProject {
    pub backup_id: String,
}

/// A backup taken when a project was deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeletedProjectBackup {
    pub backup_id: String,
    #[ts(type = "string")]
    pub project_id: crate::Id<crate::kinds::Project>,
    pub name: String,
    #[ts(type = "number")]
    pub deleted_at: TimestampMs,
}

/// One entry of the activity history (audit log), as shown in "since you last opened".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ActivityEntry {
    #[ts(type = "number")]
    pub seq: i64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub actor: Actor,
    pub command_type: String,
    pub event_type: String,
    pub record_id: Option<String>,
    pub revision: Option<Revision>,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

/// Answer to `project.activity`: what changed in the open project since it was last opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProjectActivity {
    #[ts(type = "number | null")]
    pub since: Option<TimestampMs>,
    pub entries: Vec<ActivityEntry>,
    /// True when there were more entries than were returned.
    pub truncated: bool,
}
