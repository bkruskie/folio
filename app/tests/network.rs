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
                "'self'" | "'unsafe-inline'" | "data:" | "ipc:" | "http://ipc.localhost"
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
