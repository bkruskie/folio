//! Audit 2026-12, O1 and O2: on macOS and Windows a code run is cut off from the network and
//! writes only in its own folder. macOS: the `sandbox-exec` profile. Windows: Folio's
//! AppContainer. These run on the macOS and Windows CI jobs (Linux has `tests/sandbox.rs`).
#![cfg(any(target_os = "macos", windows))]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use runtime::sandbox::{
    run_sandboxed, Ended, Isolation, Network, SandboxLimits, SandboxOutcome, SandboxSpec,
};

/// A local web server answering "ok" to every request, and its address.
fn local_server() -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = l.local_addr().expect("addr");
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut b = [0u8; 1024];
            let _ = s.read(&mut b);
            let _ = s.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok");
        }
    });
    format!("http://{addr}/")
}

fn spec(program: PathBuf, args: &[&str], cwd: &Path, env: Vec<(String, String)>) -> SandboxSpec {
    SandboxSpec {
        program,
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env,
        stdin: Vec::new(),
        limits: SandboxLimits {
            wall_time: Duration::from_secs(30),
            ..SandboxLimits::default()
        },
        network: Network::Required,
        own_folder: true,
    }
}

fn run(s: &SandboxSpec) -> SandboxOutcome {
    run_sandboxed(s, &AtomicBool::new(false)).expect("runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).expect("write");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        p
    }

    fn env() -> Vec<(String, String)> {
        vec![("PATH".into(), "/usr/bin:/bin".into())]
    }

    #[test]
    fn a_run_writes_only_inside_its_own_folder() {
        let scratch = tempfile::tempdir().expect("scratch");
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        let outside = elsewhere.path().join("zshrc");
        std::fs::write(&outside, "kept\n").expect("outside file");
        let p = script(
            scratch.path(),
            "fake-python",
            &format!(
                "mkdir -p outputs && echo inside > outputs/ok.txt && echo INSIDE; \
                 echo planted >> '{o}' 2>/dev/null && echo APPENDED; \
                 echo new > '{d}/new.txt' 2>/dev/null && echo CREATED; \
                 mv outputs/ok.txt '{d}/moved.txt' 2>/dev/null && echo MOVED; \
                 rm -f '{o}' 2>/dev/null; \
                 mkdir tmp && echo t > tmp/t && echo TMP; \
                 cat '{o}'; echo quiet > /dev/null && echo DEVNULL",
                o = outside.display(),
                d = elsewhere.path().display()
            ),
        );
        let o = run(&spec(p, &[], scratch.path(), env()));
        let out = text(&o.stdout);
        assert_eq!(o.isolation, Isolation::SandboxProfile);
        assert!(o.files_confined, "the outcome says writes were confined");
        assert!(runtime::sandbox::files_confinement_supported());
        for ok in ["INSIDE", "TMP", "kept", "DEVNULL"] {
            assert!(out.contains(ok), "{ok} missing: {out} {}", text(&o.stderr));
        }
        for refused in ["APPENDED", "CREATED", "MOVED"] {
            assert!(
                !out.contains(refused),
                "{refused} outside the run's folder: {out}"
            );
        }
        assert_eq!(std::fs::read_to_string(&outside).expect("still there"), "kept\n");
        assert!(!elsewhere.path().join("new.txt").exists());
        assert!(scratch.path().join("outputs/ok.txt").exists());
    }

    #[test]
    fn the_network_is_not_there_not_even_this_computer() {
        let url = local_server();
        // Outside the sandbox the server answers (so the test means something).
        let plain = std::process::Command::new("/usr/bin/curl")
            .args(["-s", "-m", "5", &url])
            .output()
            .expect("curl");
        assert_eq!(text(&plain.stdout), "ok");
        let d = tempfile::tempdir().expect("tmp");
        let o = run(&spec(
            PathBuf::from("/usr/bin/curl"),
            &["-s", "-m", "5", &url],
            d.path(),
            env(),
        ));
        assert_eq!(o.isolation, Isolation::SandboxProfile);
        assert_ne!(o.ended, Ended::Exited(0), "{}", text(&o.stderr));
        assert!(!text(&o.stdout).contains("ok"));
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    fn system32(exe: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
            .join("System32")
            .join(exe)
    }

    fn env() -> Vec<(String, String)> {
        let root = std::env::var("SystemRoot").expect("SystemRoot");
        vec![
            ("SystemRoot".into(), root.clone()),
            ("PATH".into(), format!("{root}\\System32")),
        ]
    }

    #[test]
    fn the_run_has_no_network_inside_the_app_container() {
        assert_eq!(
            runtime::sandbox::isolation_method(),
            Some(Isolation::AppContainer)
        );
        let url = local_server();
        let curl = system32("curl.exe");
        // Outside the container the server answers (so the test means something).
        let plain = std::process::Command::new(&curl)
            .args(["-s", "-m", "5", &url])
            .output()
            .expect("curl");
        assert_eq!(text(&plain.stdout), "ok");
        let d = tempfile::tempdir().expect("tmp");
        let o = run(&spec(curl.clone(), &["-s", "-m", "5", &url], d.path(), env()));
        assert_eq!(o.isolation, Isolation::AppContainer);
        assert!(o.files_confined);
        assert_ne!(o.ended, Ended::Exited(0), "{}", text(&o.stderr));
        assert!(!text(&o.stdout).contains("ok"));
        // Nor the internet.
        let o = run(&spec(
            curl,
            &["-s", "-m", "5", "http://1.1.1.1/"],
            d.path(),
            env(),
        ));
        assert_ne!(o.ended, Ended::Exited(0));
    }

    #[test]
    fn a_run_writes_only_inside_its_own_folder() {
        let scratch = tempfile::tempdir().expect("scratch");
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        let outside = elsewhere.path().join("startup.cmd");
        std::fs::write(&outside, "kept\r\n").expect("outside file");
        // No quotes inside: cmd.exe reads its command line itself (temporary folders on the
        // runners have no spaces).
        let script = format!(
            "echo inside>inside.txt&echo planted>>{o}&echo new>{d}\\new.txt&mkdir sub&echo deep>sub\\deep.txt",
            o = outside.display(),
            d = elsewhere.path().display()
        );
        let o = run(&spec(
            system32("cmd.exe"),
            &["/d", "/c", &script],
            scratch.path(),
            env(),
        ));
        assert_eq!(o.isolation, Isolation::AppContainer);
        assert!(o.files_confined, "the outcome says writes were confined");
        assert_eq!(
            std::fs::read_to_string(scratch.path().join("inside.txt"))
                .expect("inside")
                .trim(),
            "inside",
            "{} {}",
            text(&o.stdout),
            text(&o.stderr)
        );
        assert!(scratch.path().join("sub").join("deep.txt").exists());
        assert_eq!(std::fs::read_to_string(&outside).expect("outside"), "kept\r\n");
        assert!(!elsewhere.path().join("new.txt").exists());
    }

    #[test]
    fn strict_isolation_refuses_a_run_that_cannot_be_contained() {
        let d = tempfile::tempdir().expect("tmp");
        let mut s = spec(system32("cmd.exe"), &["/d", "/c", "exit 0"], d.path(), env());
        s.own_folder = false;
        let e = run_sandboxed(&s, &AtomicBool::new(false)).expect_err("refused");
        assert!(matches!(e, runtime::sandbox::SandboxError::NoIsolation(_)), "{e}");
        s.network = Network::BestEffort;
        let o = run(&s);
        assert_eq!(o.isolation, Isolation::None);
        assert!(!o.files_confined, "never claimed where it is not in place");
        assert_eq!(o.ended, Ended::Exited(0));
    }

    #[test]
    fn stop_and_timeouts_end_a_contained_run() {
        let d = tempfile::tempdir().expect("tmp");
        let mut s = spec(
            system32("cmd.exe"),
            &["/d", "/c", "echo started&for /l %i in (1,0,2) do @rem"],
            d.path(),
            env(),
        );
        s.limits.wall_time = Duration::from_millis(1500);
        let t = std::time::Instant::now();
        let o = run(&s);
        assert_eq!(o.ended, Ended::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(15));
        assert!(text(&o.stdout).contains("started"));
    }

    /// Real Python, where the runner has it: it starts inside the container (its folder is made
    /// readable to the container), cannot connect, and writes only in its folder.
    #[test]
    fn python_runs_contained_where_installed() {
        let Some(py) = std::process::Command::new("python")
            .args(["-c", "import sys; print(sys.executable)"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| PathBuf::from(text(&o.stdout).trim()))
        else {
            eprintln!("python not installed: skipped");
            return;
        };
        let url = local_server();
        let port = url
            .trim_end_matches('/')
            .rsplit(':')
            .next()
            .expect("port")
            .to_string();
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        let code = format!(
            "import socket, os\n\
             s = socket.socket(); s.settimeout(3)\n\
             try:\n s.connect(('127.0.0.1', {port})); print('CONNECTED')\n\
             except OSError as e:\n print('REFUSED', e.errno)\n\
             open('inside.txt', 'w').write('x'); print('INSIDE')\n\
             try:\n open(os.path.join(r'{d}', 'new.txt'), 'w').write('x'); print('CREATED')\n\
             except OSError:\n print('DENIED')\n",
            d = elsewhere.path().display()
        );
        let scratch = tempfile::tempdir().expect("scratch");
        let mut e = env();
        e.push(("PYTHONIOENCODING".into(), "utf-8".into()));
        let o = run(&spec(py, &["-E", "-c", &code], scratch.path(), e));
        let out = text(&o.stdout);
        assert_eq!(o.isolation, Isolation::AppContainer);
        assert!(out.contains("REFUSED"), "{out} {}", text(&o.stderr));
        assert!(
            out.contains("INSIDE") && out.contains("DENIED"),
            "{out} {}",
            text(&o.stderr)
        );
        assert!(!elsewhere.path().join("new.txt").exists());
    }
}
