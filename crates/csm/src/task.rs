//! Task contracts (T3.1). The `tasks` module is the only writer of tasks.
//!
//! A task is durable work the scheduler runs in the background (importing a file, extracting its
//! text, later inference). Its state is the truth the UI shows: nothing appears "running" unless a
//! worker is running it, and progress is only reported when the work can count it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TaskState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// Was queued or running when Folio stopped. Never resumed silently; the user retries.
    Interrupted,
}

impl TaskState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "succeeded" => Self::Succeeded,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            _ => return None,
        })
    }
    /// The only state changes the scheduler and commands may make.
    pub fn can_become(self, to: Self) -> bool {
        use TaskState::*;
        matches!(
            (self, to),
            (Queued, Running)
                | (Queued, Cancelled)
                | (Queued, Interrupted)
                | (Running, Succeeded)
                | (Running, Failed)
                | (Running, Cancelled)
                | (Running, Interrupted)
                | (Interrupted, Queued)
                | (Failed, Queued)
        )
    }
}

/// What a task competes for. Each class has its own concurrency limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ResourceClass {
    /// File copying and hashing.
    Io,
    /// Text extraction in the sandboxed extractor.
    Extract,
    /// The single local inference slot (M4).
    Inference,
}

impl ResourceClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Extract => "extract",
            Self::Inference => "inference",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "io" => Self::Io,
            "extract" => Self::Extract,
            "inference" => Self::Inference,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TaskSummary {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Task>,
    #[ts(type = "string | null")]
    pub project_id: Option<crate::Id<crate::kinds::Project>>,
    pub kind: String,
    /// Human-readable, e.g. "Import notes.md".
    pub label: String,
    pub state: TaskState,
    pub resource_class: ResourceClass,
    /// Counted progress (e.g. bytes). Both null when the work cannot be counted.
    #[ts(type = "number | null")]
    pub progress_done: Option<u64>,
    #[ts(type = "number | null")]
    pub progress_total: Option<u64>,
    /// User-facing reason when failed or interrupted.
    pub error: Option<String>,
    pub cancel_requested: bool,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    #[ts(type = "number | null")]
    pub finished_at: Option<TimestampMs>,
}
