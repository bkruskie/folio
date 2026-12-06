//! `.folio` packages, automatic backups and the network status, for the shell (ADR-0030).
//!
//! Every file path here comes from the system's own dialogs or from Folio's data folder, never
//! from the window. Passwords are only ever function arguments: they never enter a command
//! payload, the audit record or a log line, and the derived key is zeroized inside `archive`.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, BackupEntry, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id, NetworkStatus,
    PackageInfo, RuntimeState,
};
use domain::archive::{self, ArchiveError};
use domain::{backups, project, settings, Session};
use serde_json::{json, Value};

use super::{encode, internal, stopped, CoreHost};

/// How often the backup schedule is checked (a backup is made only when one is due).
pub const BACKUP_CHECK: Duration = Duration::from_secs(10 * 60);
/// The first check after start-up waits a little so opening Folio stays quick.
pub const BACKUP_FIRST_CHECK: Duration = Duration::from_secs(90);

pub(super) fn package_error(e: ArchiveError) -> ErrorEnvelope {
    let code = match e {
        ArchiveError::NeedsPassword => ErrorCode::AuthDenied,
        ArchiveError::WrongPassword => ErrorCode::AuthDenied,
        ArchiveError::Refused(_) => ErrorCode::ValidationPayload,
        ArchiveError::Io(_) | ArchiveError::Db(_) => ErrorCode::InternalInvariant,
    };
    let mut env = ErrorEnvelope::new(code, e.summary(), "package");
    // The window asks for a password only when this says one is needed.
    if matches!(e, ArchiveError::NeedsPassword) {
        env.field_errors.push(csm::FieldError {
            field: "password".into(),
            message: "needed".into(),
        });
    } else if matches!(e, ArchiveError::WrongPassword) {
        env.field_errors.push(csm::FieldError {
            field: "password".into(),
            message: "wrong".into(),
        });
    }
    env
}

fn which_project(v: &Value) -> Result<Id<kinds::Project>, ErrorEnvelope> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which project?", "package"))
}

impl CoreHost {
    pub(super) fn project_name(&self, id: Id<kinds::Project>) -> Result<String, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        project::list(core.app_db().conn(), None)?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.name)
            .ok_or_else(|| {
                ErrorEnvelope::new(
                    ErrorCode::NotFoundProject,
                    "That project does not exist.",
                    "package",
                )
            })
    }

    /// Record that a package was written (its file name only) as `who`.
    pub(super) fn record_package(
        &self,
        who: &Session,
        info: &PackageInfo,
        kind: &str,
        file_name: &str,
    ) -> Result<Vec<EventDelivery>, ErrorEnvelope> {
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let cmd = CommandEnvelope::new(
            project::PACKAGE_WRITTEN,
            None,
            json!({ "package": info, "kind": kind, "file_name": file_name }),
        );
        core.execute(who, &cmd)?;
        Ok(self.drain_locked(&mut core))
    }

    /// Write the whole project to `dest` (chosen in the system's save dialog), sealed with
    /// `password` when one is given. The project may stay open: the database is snapshotted.
    pub fn export_package(
        &self,
        id: Id<kinds::Project>,
        dest: &Path,
        password: Option<&str>,
    ) -> Result<(PackageInfo, Vec<EventDelivery>), ErrorEnvelope> {
        let name = self.project_name(id)?;
        let info = archive::export(&self.dirs.data, id, &name, dest, password).map_err(package_error)?;
        let file_name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let events = self.record_package(&self.session, &info, "export", &file_name)?;
        Ok((info, events))
    }

    /// Bring in a package (chosen in the system's open dialog) as a new project. It never replaces
    /// a project already here. Nothing is left behind when it is refused.
    pub fn import_package(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        self.adopt(path, password, "package")
            .inspect_err(|e| {
                // Refused imports are kept on this computer with a next step (ADR-0069); a password
                // asked for is not a refusal.
                if e.code != ErrorCode::AuthDenied {
                    let file = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.note_problem(
                        super::groupwork::Attempt {
                            kind: csm::ProblemKind::Import,
                            project_id: None,
                            project_name: String::new(),
                            file_name: file,
                            other_name: String::new(),
                        },
                        &e.summary,
                        Vec::new(),
                    );
                }
            })
            .map(|(out, mut events)| {
                let file = path.file_name().map(|n| n.to_string_lossy().into_owned());
                events.extend(self.problems_fixed(csm::ProblemFix::Imported, None, file));
                (out, events)
            })
    }

    /// Open a `.folio` file (chosen in the system's open dialog) **for review only**, without
    /// bringing it into the library (ADR-0055, use case R4): verified like any package (record
    /// chain, file hashes, seal), unpacked into a marked folder, opened read-only, never
    /// registered, nothing recorded; the copy is removed when the review ends (closing, opening
    /// another project, quitting, or the next start after a crash).
    pub fn review_package(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let staging = project::new_staging(&self.dirs.data);
        let info = match archive::unpack(path, password, &staging) {
            Ok(i) => i,
            Err(e) => {
                let _ = project::remove_tree(&staging);
                return Err(package_error(e));
            }
        };
        let mut core = self.core.lock().map_err(|_| stopped())?;
        self.end_package_review(&mut core);
        let summary = match project::open_package_for_review(&mut core, &staging, &info) {
            Ok(s) => s,
            Err(e) => {
                let _ = project::remove_tree(&staging);
                return Err(e);
            }
        };
        self.review.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut g) = self.review_package.lock() {
            *g = Some(summary.clone());
        }
        let made = self.projections(summary.id);
        if let (Some(made), Ok(mut p)) = (made, self.projection.lock()) {
            *p = Some(made);
        }
        let events = self.drain_locked(&mut core);
        Ok((
            json!({ "project": summary, "review": true, "package": info }),
            events,
        ))
    }

    fn adopt(
        &self,
        path: &Path,
        password: Option<&str>,
        from: &str,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let staging = project::new_staging(&self.dirs.data);
        let info = match archive::unpack(path, password, &staging) {
            Ok(i) => i,
            Err(e) => {
                let _ = project::remove_tree(&staging);
                return Err(package_error(e));
            }
        };
        let staging_name = staging
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cmd = CommandEnvelope::new(
            project::IMPORT_UNPACKED,
            None,
            json!({ "staging": staging_name, "project_id": info.project_id, "name": info.name, "from": from, "fingerprint": info.fingerprint }),
        );
        let out = self.run(&cmd);
        if out.is_err() {
            let _ = project::remove_tree(&staging);
        }
        out
    }

    /// Restore a backup as a new project beside the live one (never over it).
    pub fn restore_backup(
        &self,
        id: Id<kinds::Project>,
        file: &str,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let path = backups::path_of(&self.dirs.data, id, file)
            .filter(|p| p.is_file())
            .ok_or_else(|| {
                ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That backup does not exist.", "backup")
            })?;
        self.adopt(&path, None, "backup")
    }

    /// Make a backup of `id` now and keep only the newest ones, as the settings say.
    pub fn back_up_now(
        &self,
        who: &Session,
        id: Id<kinds::Project>,
    ) -> Result<(BackupEntry, Vec<EventDelivery>), ErrorEnvelope> {
        let name = self.project_name(id)?;
        let keep = {
            let core = self.core.lock().map_err(|_| stopped())?;
            settings::backups(core.app_db().conn())?.keep
        };
        let (file, info) = backups::back_up(&self.dirs.data, id, &name).map_err(package_error)?;
        if let Err(e) = backups::prune(&self.dirs.data, id, keep) {
            tracing::warn!(error = %e, "could not remove older backups");
        }
        let events = self.record_package(who, &info, "backup", &file)?;
        let entry = backups::list(&self.dirs.data, id)
            .ok()
            .and_then(|l| l.into_iter().find(|b| b.file == file))
            .ok_or_else(|| internal("The backup was written but could not be listed."))?;
        Ok((entry, events))
    }

    /// One pass of the schedule: back up every project that is due. Returns the recorded events
    /// for the window (empty when nothing was due).
    pub fn run_due_backups(&self) -> Vec<EventDelivery> {
        let due = {
            let Ok(core) = self.core.lock() else {
                return Vec::new();
            };
            match backups::due(core.app_db().conn(), &self.dirs.data, csm::now_ms()) {
                Ok(d) => d,
                Err(e) => {
                    tracing::warn!(error = %e.summary, "could not check which projects need a backup");
                    return Vec::new();
                }
            }
        };
        let system = Session::new(Actor::System);
        let mut made = Vec::new();
        for d in due {
            match self.back_up_now(&system, d.id) {
                Ok((_, events)) => made.extend(events),
                Err(e) => tracing::warn!(project = %d.id, error = %e.summary, "automatic backup failed"),
            }
        }
        made
    }

    /// Start the backup schedule on its own thread. Each check calls `tick`, which the shell
    /// makes run [`CoreHost::run_due_backups`] and deliver the resulting events.
    pub fn start_backups(&self, tick: Arc<dyn Fn() + Send + Sync>) {
        let (tx, rx) = mpsc::channel::<()>();
        if let Ok(mut s) = self.backup_stop.lock() {
            *s = Some(tx);
        }
        let spawned = std::thread::Builder::new()
            .name("folio-backups".into())
            .spawn(move || {
                let mut wait = BACKUP_FIRST_CHECK;
                // Dropping the sender (stop_backups, or the host going away) ends the loop.
                while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(wait) {
                    tick();
                    wait = BACKUP_CHECK;
                }
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "automatic backups could not start");
        }
    }

    pub fn stop_backups(&self) {
        if let Ok(mut s) = self.backup_stop.lock() {
            s.take();
        }
    }

    fn data_root(&self) -> PathBuf {
        self.dirs.data.clone()
    }

    /// Queries for packages, backups and the network indicator. `None` when the name is not one
    /// of these (the caller goes on to its other queries).
    pub(super) fn package_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        Some(match name {
            "backups.settings" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                encode(settings::backups(core.app_db().conn())?)
            })(),
            "backups.list" => which_project(&args["project_id"]).and_then(|id| {
                encode(
                    backups::list(&self.data_root(), id)
                        .map_err(|_| internal("Could not read the backups."))?,
                )
            }),
            "backups.verify" => which_project(&args["project_id"]).and_then(|id| {
                let file = args["file"].as_str().unwrap_or("");
                let path = backups::path_of(&self.data_root(), id, file)
                    .filter(|p| p.is_file())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That backup does not exist.", "backup")
                    })?;
                let scratch = project::projects_dir(&self.data_root()).join(".staging");
                std::fs::create_dir_all(&scratch)
                    .map_err(|_| internal("Could not make a place to check it."))?;
                match archive::verify(&path, None, &scratch) {
                    Ok(info) => encode(json!({ "ok": true, "package": info, "reason": null })),
                    Err(e) => encode(json!({ "ok": false, "package": null, "reason": e.summary() })),
                }
            }),
            "network.status" => self.network_status().and_then(encode),
            _ => return None,
        })
    }

    pub fn network_status(&self) -> Result<NetworkStatus, ErrorEnvelope> {
        let (strict, revision) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            settings::network(core.app_db().conn())?
        };
        let mut services = Vec::new();
        if matches!(
            self.models.status().state,
            RuntimeState::Loading | RuntimeState::Ready | RuntimeState::Restarting
        ) {
            services.push("Model server on 127.0.0.1".to_string());
        }
        let capture_port = self.capture_port();
        if let Some(port) = capture_port {
            services.push(format!("Folio Capture receiver on 127.0.0.1:{port}"));
        }
        let summary = match (strict, services.is_empty()) {
            (true, true) => "Offline. Strict isolation is on; nothing is running on the network.",
            (true, false) => {
                "Offline. Strict isolation is on; what is listening accepts connections from this computer only."
            }
            (false, _) => "Offline. Folio has no way to reach the internet; strict isolation is off.",
        }
        .to_string();
        Ok(NetworkStatus {
            strict_isolation: strict,
            outbound_requests: 0,
            loopback_services: services,
            capture_listening: capture_port.is_some(),
            capture_port,
            summary,
            revision,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_only_shape_the_error_never_its_text() {
        for e in [ArchiveError::NeedsPassword, ArchiveError::WrongPassword] {
            let env = package_error(e);
            assert_eq!(env.code, ErrorCode::AuthDenied);
            assert_eq!(env.field_errors[0].field, "password");
        }
    }
}
