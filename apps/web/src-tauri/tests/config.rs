//! `tauri.conf.json` holds what a release and an Android build rely on.

use std::fs;

use serde_json::Value;

/// `tauri.conf.json`, parsed.
fn config() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_version_is_read_from_package_json() {
    // `just release` bumps `package.json`; Tauri derives the Android
    // versionCode from it, so each release installs over the last one.
    assert_eq!(config()["version"], "../package.json");
}

#[test]
fn the_identifier_is_a_valid_android_application_id() {
    let config = config();
    let id = config["identifier"].as_str().unwrap();
    let segments: Vec<&str> = id.split('.').collect();
    assert!(segments.len() >= 2, "{id}: needs two segments or more");
    for segment in segments {
        let mut chars = segment.chars();
        assert!(
            chars.next().is_some_and(|c| c.is_ascii_alphabetic()),
            "{id}: `{segment}` must start with a letter"
        );
        assert!(
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "{id}: `{segment}` may only hold letters, digits and `_`"
        );
    }
}
