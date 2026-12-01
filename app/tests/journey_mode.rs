//! Journey mode (T7.3) can import only plain file names from its own fixtures folder.

use std::path::Path;

use folio_app::fixture_paths;

#[test]
fn journey_imports_are_plain_names_inside_the_fixtures_folder() {
    let root = Path::new("journey-data");
    let ok = fixture_paths(root, &["survey.md".into(), "permit.txt".into()]).expect("plain names");
    assert_eq!(
        ok,
        vec![
            root.join("fixtures").join("survey.md"),
            root.join("fixtures").join("permit.txt")
        ]
    );
    for bad in [
        "../app.sqlite",
        "a/b.md",
        "a\\b.md",
        "C:x.md",
        "",
        "..",
        "/etc/passwd",
    ] {
        assert!(
            fixture_paths(root, &[bad.to_string()]).is_err(),
            "{bad:?} must be refused"
        );
    }
}
