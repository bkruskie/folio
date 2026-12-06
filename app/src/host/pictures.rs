//! Insert › Picture › From a file (ADR-0074): the picture chosen in the system's open dialog is
//! imported through the same trusted import as any file (checked, streamed into the project's
//! blob store, recorded as `asset.imported`), and the window is told which file it became once
//! the import has finished, so the paper can place it as a figure. The window never sees a path.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use csm::{kinds, AssetSummary, ErrorCode, ErrorEnvelope, EventDelivery, Id, TaskState};
use domain::{assets, tasks};

use super::{internal, no_project, stopped, CoreHost};

/// How long the paper waits for a picture's import (a 64 MB picture copies in far less).
const WAIT: Duration = Duration::from_secs(120);

fn refused(summary: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, summary, "picture")
}

impl CoreHost {
    /// Queue the import of one picture file; the task to wait for and the events to deliver.
    pub fn import_picture(
        &self,
        path: PathBuf,
    ) -> Result<(Id<kinds::Task>, Vec<EventDelivery>), ErrorEnvelope> {
        let media = assets::media_type_for(&path).unwrap_or("");
        if !domain::vision::is_image(media) {
            return Err(refused(
                "Choose a picture (PNG, JPEG or WebP). Nothing was imported.",
            ));
        }
        let (result, events) = self.import_paths(vec![path])?;
        let task = result
            .pointer("/tasks/0/id")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| internal("The import was not queued."))?;
        Ok((task, events))
    }

    /// Wait for a picture's import to finish; the file it made (or the identical one the project
    /// already had).
    pub fn picture_imported(&self, task: Id<kinds::Task>) -> Result<AssetSummary, ErrorEnvelope> {
        let start = Instant::now();
        loop {
            {
                let core = self.core.lock().map_err(|_| stopped())?;
                let conn = core.app_db().conn();
                let t = tasks::get(conn, task)
                    .map_err(|_| internal("Could not read the import."))?
                    .ok_or_else(|| internal("The import is gone."))?;
                match t.state {
                    TaskState::Succeeded => {
                        let id: Id<kinds::SourceAsset> = tasks::result(conn, task)
                            .map_err(|_| internal("Could not read the import."))?
                            .and_then(|r| r["asset_id"].as_str().and_then(|s| s.parse().ok()))
                            .ok_or_else(|| internal("The import did not say which file it made."))?;
                        let db = core.project_db().ok_or_else(no_project)?;
                        return assets::get(db.conn(), id)
                            .map_err(|_| internal("Could not read the picture."))?
                            .ok_or_else(|| internal("The picture is not in this project."));
                    }
                    TaskState::Failed | TaskState::Cancelled | TaskState::Interrupted => {
                        return Err(refused(
                            t.error
                                .as_deref()
                                .unwrap_or("The picture could not be imported. Nothing was placed."),
                        ));
                    }
                    TaskState::Queued | TaskState::Running => {}
                }
            }
            if start.elapsed() > WAIT {
                return Err(refused(
                    "The picture is still being imported. Place it from Insert › Picture › Your figures and pictures when it is ready.",
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
