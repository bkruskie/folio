//! Every command the app registers must also be listed in the build script's app manifest and
//! granted in the window's capabilities; otherwise the window's call is refused at run time, and
//! the feature looks built but does nothing in the real app. (Found 14 Nov: the report export and
//! the file identification dialogs were registered but not allowed.)

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(p: &str) -> String {
    std::fs::read_to_string(root().join(p)).expect("read")
}

/// The names inside `tauri::generate_handler![ … ]` in app/src/lib.rs.
fn registered() -> Vec<String> {
    let lib = read("app/src/lib.rs");
    let start = lib.find("generate_handler![").expect("handler list") + "generate_handler![".len();
    let end = start + lib[start..].find(']').expect("end of handler list");
    lib[start..end]
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[test]
fn every_registered_command_is_in_the_manifest_and_granted_to_the_window() {
    let names = registered();
    assert!(names.len() >= 10, "{names:?}");
    let build = read("app/build.rs");
    let caps: serde_json::Value = serde_json::from_str(&read("app/capabilities/main.json")).expect("json");
    let granted: Vec<&str> = caps["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .filter_map(|p| p.as_str())
        .collect();
    for n in &names {
        assert!(
            build.contains(&format!("\"{n}\"")),
            "{n} is registered but not in app/build.rs's command list"
        );
        let allow = format!("allow-{}", n.replace('_', "-"));
        assert!(
            granted.contains(&allow.as_str()),
            "{n} is registered but {allow} is not granted in app/capabilities/main.json"
        );
    }
}
