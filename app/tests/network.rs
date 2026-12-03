//! Threat table, "unexpected network traffic" (T7.1). Folio makes no outbound requests of its
//! own in W4, and the window cannot load or call anything remote:
//!
//! * none of Folio's crates depends directly on an HTTP client (the only HTTP Folio
//!   speaks is to its own model server, on 127.0.0.1, hard-coded in `inference::http`);
//! * the window's Content Security Policy allows nothing but Folio itself;
//! * the window's capabilities grant no network, shell or file-system plugin.
//!
//! (`reqwest` is in the lockfile only as a dependency of Tauri itself, which Folio does not
//! call and the window cannot reach without a plugin permission.)

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

const HTTP_CLIENTS: &[&str] = &[
    "reqwest",
    "hyper",
    "hyper-util",
    "ureq",
    "isahc",
    "curl",
    "surf",
    "attohttpc",
    "awc",
    "tauri-plugin-http",
];

#[test]
fn no_folio_crate_depends_on_an_http_client() {
    let mut manifests = vec![root().join("app/Cargo.toml")];
    for e in std::fs::read_dir(root().join("crates"))
        .expect("crates")
        .flatten()
    {
        manifests.push(e.path().join("Cargo.toml"));
    }
    assert!(manifests.len() >= 8, "found the crates");
    for m in manifests {
        let text = std::fs::read_to_string(&m).expect("manifest");
        let doc: toml::Table = text.parse().expect("toml");
        for section in ["dependencies", "build-dependencies"] {
            if let Some(deps) = doc.get(section).and_then(|d| d.as_table()) {
                for name in deps.keys() {
                    assert!(
                        !HTTP_CLIENTS.contains(&name.as_str()),
                        "{} depends on {name}",
                        m.display()
                    );
                }
            }
        }
    }
}

#[test]
fn the_window_can_load_and_call_nothing_but_folio() {
    let conf: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("app/tauri.conf.json")).expect("conf"))
            .expect("json");
    let csp = conf["app"]["security"]["csp"].as_str().expect("a CSP is set");
    let directives: Vec<(&str, Vec<&str>)> = csp
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut parts = d.split_whitespace();
            (parts.next().expect("name"), parts.collect())
        })
        .collect();
    let get = |n: &str| directives.iter().find(|(d, _)| *d == n).map(|(_, v)| v.clone());
    assert_eq!(get("default-src"), Some(vec!["'self'"]), "{csp}");
    for (name, sources) in &directives {
        for s in sources {
            let ok = matches!(
                *s,
                "'self'" | "'unsafe-inline'" | "'none'" | "data:" | "ipc:" | "http://ipc.localhost"
            );
            assert!(ok, "{name} allows {s}");
            if *s == "'unsafe-inline'" {
                assert_eq!(*name, "style-src", "inline is allowed for styles only");
            }
        }
    }
    assert!(
        get("script-src").is_none(),
        "scripts fall back to default-src 'self'"
    );
    // Audit 2026-12: what default-src does not cover is closed explicitly. No plugins, no
    // <base> to re-point relative URLs (an injected one would redirect Folio's own scripts), no
    // form posting anywhere (injected markup cannot send typed text off), never framed.
    for d in ["object-src", "base-uri", "form-action", "frame-ancestors"] {
        assert_eq!(get(d), Some(vec!["'none'"]), "{d} must be 'none': {csp}");
    }
}

#[test]
fn the_window_has_no_network_shell_or_file_system_permission() {
    for e in std::fs::read_dir(root().join("app/capabilities"))
        .expect("caps")
        .flatten()
    {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(e.path()).expect("read")).expect("json");
        for p in v["permissions"].as_array().expect("permissions") {
            let p = p
                .as_str()
                .unwrap_or_else(|| p["identifier"].as_str().expect("id"));
            for banned in ["http:", "shell:", "fs:", "process:", "opener:", "updater:"] {
                assert!(!p.starts_with(banned), "{} grants {p}", e.path().display());
            }
        }
    }
}

/// Every `.rs` file Folio itself ships (tests and build scripts aside).
fn shipped_sources() -> Vec<PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).expect("dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n == "tests" || n == "target") {
                    continue;
                }
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&root().join("app/src"), &mut out);
    for e in std::fs::read_dir(root().join("crates"))
        .expect("crates")
        .flatten()
    {
        walk(&e.path().join("src"), &mut out);
    }
    out
}

/// Strict network isolation (ADR-0030) rests on this: the only sockets in Folio's own code are
/// the model server's and Folio Capture's opt-in receiver (ADR-0029), both on 127.0.0.1 only, and
/// nothing resolves host names. A new socket, a
/// UDP socket or a name lookup anywhere fails this test until it is reviewed here.
#[test]
fn every_socket_in_folio_is_on_loopback_and_nothing_resolves_names() {
    const ALLOWED: &[&str] = &[
        "crates/inference/src/http.rs",
        "crates/inference/src/lib.rs",
        "app/src/capture_server.rs",
    ];
    let sources = shipped_sources();
    assert!(sources.len() > 40, "found the sources");
    let mut socket_files = Vec::new();
    for f in &sources {
        let text = std::fs::read_to_string(f).expect("read");
        let rel = f
            .strip_prefix(root())
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        let rel = rel.trim_start_matches("./").to_string();
        for banned in [
            "UdpSocket",
            "to_socket_addrs",
            "ToSocketAddrs",
            "lookup_host",
            "getaddrinfo",
        ] {
            assert!(!text.contains(banned), "{rel} uses {banned}");
        }
        let uses_sockets = ["TcpStream", "TcpListener", "SocketAddr"]
            .iter()
            .any(|s| text.contains(s));
        if !uses_sockets {
            continue;
        }
        assert!(
            ALLOWED.iter().any(|a| rel.ends_with(a)),
            "{rel} opens a socket; only the model server and the capture receiver may"
        );
        socket_files.push(rel.clone());
        // Each place that makes an address or binds names loopback, on the same line.
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            let makes = line.contains("SocketAddr::from")
                || line.contains("::bind(")
                || line.contains("SocketAddr::new");
            if makes {
                assert!(
                    line.contains("[127, 0, 0, 1]")
                        || line.contains("\"127.0.0.1\"")
                        || line.contains("Ipv4Addr::LOCALHOST"),
                    "{rel}: not loopback: {line}"
                );
            }
        }
    }
    assert!(
        !socket_files.is_empty(),
        "the model server's sockets were found and checked"
    );
}
