use super::*;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::time::SystemTime;

#[test]
fn atomic_write_replaces_existing_config_and_cleans_up_temporary_files() {
    use std::time::UNIX_EPOCH;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "jpeg-viewer-visibility-atomic-write-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let config = directory.join("visibility.json");

    fs::write(&config, b"first").unwrap();
    atomic_write(&config, b"second").unwrap();
    assert_eq!(fs::read(&config).unwrap(), b"second");

    // A second replacement catches Windows' rename-over-existing behavior.
    atomic_write(&config, b"third").unwrap();
    assert_eq!(fs::read(&config).unwrap(), b"third");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn default_config_has_three_headers_and_filters_nothing() {
    let config: Config = serde_json::from_str(DEFAULT_CONFIG).unwrap();
    assert_eq!(config.headers.len(), 3);
    assert!(!config.enabled);
    assert!(!config.watch_folders);
    assert_eq!(config.watch_interval_secs, 3);
    assert_eq!(config.startup_mode, StartupMode::Remember);
    assert!(!config.exclusions_enabled && !config.dot_hidden);
    assert!(!config.needs_tag_index());
    assert!(!config.has_active_filters());

    let disabled_engine = Config {
        enabled: false,
        dot_hidden: true,
        hidden_files: true,
        exclusions_enabled: true,
        ..Default::default()
    };
    assert!(!disabled_engine.has_active_filters());
}

#[test]
fn legacy_config_without_watcher_interval_defaults_to_three_seconds() {
    let legacy = DEFAULT_CONFIG.replace("  \"watch_interval_secs\": 3,\n", "");
    let config: Config = serde_json::from_str(&legacy).unwrap();
    assert_eq!(config.watch_interval_secs, 3);
}

#[test]
fn invalid_config_reports_why() {
    let error = parse_config(b"{ \"headers\": [").err().unwrap();
    assert!(error.contains("line 1"), "{error}");
}

#[test]
fn legacy_config_migration_adds_version_and_unique_stable_header_ids() {
    let legacy = br#"{
        "extra": "preserve me",
        "headers": [
            { "name": "Private", "enabled": true },
            { "id": "custom-id", "name": "Sensitive", "enabled": false },
            { "id": "custom-id", "name": "Duplicate", "enabled": true }
        ]
    }"#;
    let (updated, changed) = migrate_config(legacy).unwrap();
    assert!(changed);
    let value: Value = serde_json::from_slice(&updated).unwrap();
    assert_eq!(value["version"], CONFIG_VERSION);
    assert_eq!(value["extra"], "preserve me");
    let headers = value["headers"].as_array().unwrap();
    let ids = headers
        .iter()
        .map(|header| header["id"].as_str().unwrap())
        .collect::<HashSet<_>>();
    assert_eq!(ids.len(), headers.len());
    assert!(
        headers
            .iter()
            .all(|header| !header["id"].as_str().unwrap().is_empty())
    );
    assert_eq!(headers[0]["id"], "header-private");
    assert_eq!(headers[1]["id"], "custom-id");

    let (again, changed_again) = migrate_config(&updated).unwrap();
    assert!(!changed_again);
    assert_eq!(again, updated);
}

#[test]
fn migration_rejects_a_newer_config_version_without_rewriting_it() {
    let future = br#"{ "version": 2, "headers": [] }"#;
    assert!(migrate_config(future).is_err());
}

#[test]
fn user_headers_cannot_take_the_reserved_system_tab_name() {
    assert!(
        apply_header_edit(
            DEFAULT_CONFIG.as_bytes(),
            "",
            HeaderEdit::Add("System".into()),
        )
        .is_err()
    );

    let config: Config = serde_json::from_str(DEFAULT_CONFIG).unwrap();
    let header_id = config.headers[0].id.clone();
    let update = apply_header_edit(
        DEFAULT_CONFIG.as_bytes(),
        &header_id,
        HeaderEdit::Update {
            name: "system".into(),
            color: "#d93025".into(),
        },
    );
    assert!(update.is_err());
}

#[test]
fn default_header_colors_follow_ids_after_renaming() {
    let header = Header {
        id: HEADER_PRIVATE_ID.into(),
        name: "My private items".into(),
        ..Default::default()
    };
    assert_eq!(header.display_color(), "#8e44ad");
}

#[test]
fn default_config_has_version_and_stable_default_header_ids() {
    let config = parse_config(DEFAULT_CONFIG.as_bytes()).unwrap();
    assert_eq!(config.version, CONFIG_VERSION);
    assert_eq!(config.headers[0].id, HEADER_SENSITIVE_ID);
    assert_eq!(config.headers[1].id, HEADER_MODERATE_ID);
    assert_eq!(config.headers[2].id, HEADER_PRIVATE_ID);
}
