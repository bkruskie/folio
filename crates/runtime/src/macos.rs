//! macOS: what of the Windows Job Object (`job.rs`) and Linux parent-death signal (`pdeath.rs`)
//! macOS can do, and what it cannot.
//!
//! * CPU time: `RLIMIT_CPU` is set in the child before it runs, so the kernel stops a runaway
//!   parse (SIGXCPU, then SIGKILL) as the Job Object's CPU limit does on Windows.
//! * A child never starts orphaned: if Folio is already gone between fork and exec, it exits.
//!
//! Not available on macOS, stated plainly (ADR-0030):
//!
//! * a hard memory limit: macOS accepts `RLIMIT_AS`/`RLIMIT_DATA` but does not enforce them for
//!   ordinary allocations, so a parse that allocates without bound is stopped only by the wall
//!   clock and output limits, which apply on every platform;
//! * dying with the parent: there is no parent-death signal. When Folio exits normally the
//!   supervisor stops its children; if Folio is force-quit or crashes, a running model server can
//!   outlive it until it is stopped by hand or the computer restarts. It still listens only on
//!   127.0.0.1 and refuses requests without Folio's per-launch key.
#![allow(unsafe_code)]

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Duration;

/// Arrange for the child started by `cmd` to exit at once if Folio is already gone, and (when
/// `cpu` is given) to be stopped by the kernel after that much CPU time.
pub fn limit(cmd: &mut Command, cpu: Option<Duration>) {
    let parent = std::process::id() as libc::pid_t;
    let cpu_secs = cpu.map(|d| d.as_secs().max(1) as libc::rlim_t);
    // SAFETY: the closure runs in the child between fork and exec, where only async-signal-safe
    // calls are allowed: getppid, setrlimit and _exit are. It touches no Rust allocations or locks.
    unsafe {
        cmd.pre_exec(move || {
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            if let Some(secs) = cpu_secs {
                let lim = libc::rlimit {
                    rlim_cur: secs,
                    rlim_max: secs.saturating_add(1),
                };
                if libc::setrlimit(libc::RLIMIT_CPU, &lim) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}
