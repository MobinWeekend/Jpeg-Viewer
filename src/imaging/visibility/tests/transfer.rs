use super::*;
use serde_json::Value;
use std::fs;

#[test]
fn import_merges_by_id_and_name_or_replaces() {
    let file = br##"{"version":1,"headers":[
        {"id":"header-sensitive","name":"Sensitive","keywords":[{"text":"a"}]},
        {"id":"header-private","name":"Other","color":"#000000"}]}"##;
    let current = DEFAULT_CONFIG.as_bytes();
    let merged = import_list(current, file, false).unwrap();
    let twice = import_list(&merged, file, false).unwrap();
    let config: Config = serde_json::from_slice(&merged).unwrap();
    assert_eq!(config.headers.len(), 4);
    assert_eq!(config.headers[0].keywords.len(), 1);
    assert_ne!(config.headers[3].id, "header-private");
    let again: Config = serde_json::from_slice(&twice).unwrap();
    assert_eq!(again.headers[0].keywords.len(), 1);
    let replaced = import_list(current, file, true).unwrap();
    let config: Config = serde_json::from_slice(&replaced).unwrap();
    assert_eq!(config.headers.len(), 2);
    assert!(import_list(current, b"{}", true).is_err());
    let exported: Value = serde_json::from_slice(&export_list(current).unwrap()).unwrap();
    assert!(exported.get("dot_hidden").is_none());
    assert_eq!(exported["source_platform"], current_platform_name());
}

#[test]
fn import_does_not_store_export_platform_marker_in_live_config() {
    let file = br#"{
        "version": 1,
        "source_platform": "windows",
        "headers": [],
        "always_show": []
    }"#;
    let imported = import_list(DEFAULT_CONFIG.as_bytes(), file, true).unwrap();
    let value: Value = serde_json::from_slice(&imported).unwrap();
    assert!(value.get("source_platform").is_none());
}

#[test]
fn import_review_detects_foreign_path_syntax() {
    assert!(foreign_path_style(r"C:\Photos\a.jpg", false));
    assert!(foreign_path_style(r"\\server\share\a.jpg", false));
    assert!(!foreign_path_style("/mnt/photos/a.jpg", false));
    assert!(foreign_path_style("/home/user/photos/a.jpg", true));
    assert!(!foreign_path_style(r"C:\Photos\a.jpg", true));
    assert!(!foreign_path_style(r"\\server\share\a.jpg", true));
}

#[test]
fn import_path_review_reports_source_platform_for_unavailable_paths() {
    let missing =
        std::env::temp_dir().join(format!("jv-import-platform-{}", rand::random::<u64>()));
    let path = missing.to_string_lossy();
    let problem = import_path_problem(
        &path,
        ImportPathList::Files,
        cfg!(windows),
        Some(if cfg!(target_os = "windows") {
            "linux"
        } else {
            "windows"
        }),
    )
    .unwrap();
    assert!(problem.contains("export was created on"), "{problem}");
}

#[test]
fn import_path_review_groups_same_path_by_rule_collection() {
    let missing = std::env::temp_dir().join(format!("jv-import-missing-{}", rand::random::<u64>()));
    let path = missing.to_string_lossy().into_owned();
    let root = serde_json::json!({
        "headers": [
            { "files": [path.clone()] },
            { "files": [path.clone()], "folders": [path.clone()] }
        ],
        "always_show": [path.clone()]
    });
    let (issues, reviewed) = import_path_issues(&root, cfg!(windows), None);
    assert_eq!(reviewed, 3);
    assert_eq!(issues.len(), 3);
    assert_eq!(
        issues
            .iter()
            .find(|issue| issue.list == ImportPathList::Files)
            .unwrap()
            .references,
        2
    );
    assert_eq!(
        issues
            .iter()
            .find(|issue| issue.list == ImportPathList::Folders)
            .unwrap()
            .references,
        1
    );
    assert_eq!(
        issues
            .iter()
            .find(|issue| issue.list == ImportPathList::AlwaysShow)
            .unwrap()
            .references,
        1
    );
}

#[test]
fn import_path_remapping_changes_only_the_selected_collection() {
    let root = std::env::temp_dir().join(format!("jv-import-map-{}", rand::random::<u64>()));
    fs::create_dir_all(&root).unwrap();
    let replacement = root.join("replacement.jpg");
    fs::write(&replacement, b"test").unwrap();
    let replacement_text = replacement.to_str().unwrap();
    let start = br#"{
        "unknown_top_level": true,
        "headers": [{
            "id": "h",
            "files": ["/old/shared", "/old/shared", "/old/other"],
            "folders": ["/old/shared"],
            "unknown_header": 7
        }],
        "always_show": ["/old/shared"]
    }"#;
    let remapped = remap_import_paths(
        start,
        &[ImportPathMapping {
            list: ImportPathList::Files,
            original: "/old/shared".into(),
            replacement: replacement.clone(),
        }],
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&remapped).unwrap();
    assert_eq!(value["unknown_top_level"], true);
    assert_eq!(value["headers"][0]["unknown_header"], 7);
    assert_eq!(value["headers"][0]["files"][0], replacement_text);
    assert_eq!(value["headers"][0]["files"][1], replacement_text);
    assert_eq!(value["headers"][0]["files"][2], "/old/other");
    assert_eq!(value["headers"][0]["folders"][0], "/old/shared");
    assert_eq!(value["always_show"][0], "/old/shared");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn import_folder_rule_accepts_archive_container_paths() {
    let root = std::env::temp_dir().join(format!("jv-import-archive-{}", rand::random::<u64>()));
    fs::create_dir_all(&root).unwrap();
    let archive = root.join("photos.ZIP");
    fs::write(&archive, b"not opened by path review").unwrap();
    assert!(
        import_path_problem(
            archive.to_str().unwrap(),
            ImportPathList::Folders,
            cfg!(windows),
            Some(current_platform_name()),
        )
        .is_none()
    );
    fs::remove_dir_all(&root).unwrap();
}
