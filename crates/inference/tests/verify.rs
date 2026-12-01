//! The integrity check on synthetic folders (no server needed).

use std::collections::BTreeMap;
use std::path::Path;

use inference::{verify, Manifest, VerifyError, EXE};
use sha2::{Digest, Sha256};

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    std::fs::write(dir.join(name), bytes).expect("write");
    hex::encode(Sha256::digest(bytes))
}

fn setup() -> (tempfile::TempDir, Manifest) {
    let d = tempfile::tempdir().expect("tmp");
    let exe = write(d.path(), EXE, b"server program");
    let lib = write(d.path(), "libggml-cpu-x64.so", b"cpu library");
    write(d.path(), "LICENSE-llama.cpp", b"MIT");
    let m = Manifest {
        name: "llama-server".into(),
        source: "test".into(),
        source_sha256: String::new(),
        llama_commit: "test".into(),
        native: false,
        sha256: exe.clone(),
        files: BTreeMap::from([(EXE.to_string(), exe), ("libggml-cpu-x64.so".to_string(), lib)]),
    };
    std::fs::write(
        d.path().join("manifest.json"),
        serde_json::to_string(&m).expect("json"),
    )
    .expect("write");
    (d, m)
}

#[test]
fn an_intact_folder_passes() {
    let (d, m) = setup();
    verify(d.path(), &m).expect("intact");
}

#[test]
fn a_changed_library_is_refused() {
    let (d, m) = setup();
    write(d.path(), "libggml-cpu-x64.so", b"cpu librarY");
    assert_eq!(
        verify(d.path(), &m),
        Err(VerifyError::Changed("libggml-cpu-x64.so".into()))
    );
}

#[test]
fn an_extra_library_is_refused_because_the_server_would_load_it() {
    let (d, m) = setup();
    write(d.path(), "libggml-cpu-evil.so", b"planted");
    assert_eq!(
        verify(d.path(), &m),
        Err(VerifyError::Unexpected("libggml-cpu-evil.so".into()))
    );
}

#[test]
fn a_missing_file_is_reported() {
    let (d, m) = setup();
    std::fs::remove_file(d.path().join("libggml-cpu-x64.so")).expect("rm");
    assert_eq!(
        verify(d.path(), &m),
        Err(VerifyError::Missing("libggml-cpu-x64.so".into()))
    );
    assert!(matches!(
        verify(&d.path().join("nope"), &m),
        Err(VerifyError::Missing(_))
    ));
}

#[test]
fn the_on_disk_manifest_is_not_trusted() {
    // Rewriting manifest.json next to a changed file changes nothing: the expected manifest is the
    // one compiled into Folio.
    let (d, m) = setup();
    let new = write(d.path(), "libggml-cpu-x64.so", b"swapped");
    let mut forged = m.clone();
    forged.files.insert("libggml-cpu-x64.so".into(), new);
    std::fs::write(
        d.path().join("manifest.json"),
        serde_json::to_string(&forged).expect("json"),
    )
    .expect("write");
    assert!(matches!(verify(d.path(), &m), Err(VerifyError::Changed(_))));
}

#[test]
fn a_manifest_must_list_the_program() {
    let (_d, mut m) = setup();
    m.files.remove(EXE);
    assert!(Manifest::parse(&serde_json::to_string(&m).expect("json")).is_err());
}
