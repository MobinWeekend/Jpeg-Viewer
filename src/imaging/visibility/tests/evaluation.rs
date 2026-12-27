use super::*;
use serde_json::Value;
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;
use std::time::SystemTime;

#[test]
fn invalidating_path_cache_also_clears_per_list_results() {
    let path = std::env::temp_dir().join(format!(
        "jpeg-viewer-list-cache-invalidation-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let key = (path.clone(), ListKind::Queue);
    list_visibility_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key.clone(), (Instant::now(), 1, 1, false));

    invalidate_path_cache();

    assert!(
        !list_visibility_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(&key)
    );
}

#[test]
fn active_filter_detection_ignores_empty_or_disabled_headers() {
    let empty_list = Config {
        exclusions_enabled: true,
        ..Default::default()
    };
    assert!(!empty_list.has_active_filters());

    let disabled_header = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: false,
            files: vec![PathBuf::from("/private/a.jpg")],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(!disabled_header.has_active_filters());

    let enabled_header = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            files: vec![PathBuf::from("/private/a.jpg")],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(enabled_header.has_active_filters());

    let list_only_header = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: false,
            in_recent: false,
            in_favorites: true,
            in_queue: true,
            files: vec![PathBuf::from("/private/recent-only.jpg")],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(!list_only_header.has_active_filters());
    assert!(list_only_header.has_active_filters_for_list(ListKind::Recent));
    assert!(!list_only_header.has_active_filters_for_list(ListKind::Favorites));
}

#[test]
fn reasons_from_a_parent_folder_are_listed_once() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            id: HEADER_PRIVATE_ID.into(),
            name: "Private".into(),
            enabled: true,
            folders: vec![PathBuf::from("/photos/secret")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let reasons = collect_reasons(&config, Path::new("/photos/secret/trip/a.jpg"));
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    let expected = Reason::List {
        header_id: HEADER_PRIVATE_ID.into(),
        header: "Private".into(),
        rule: Rule::Folder(PathBuf::from("/photos/secret")),
    };
    assert_eq!(reasons, [expected]);
}

#[test]
fn reasons_are_in_layer_order() {
    let config = Config {
        dot_hidden: true,
        exclusions_enabled: true,
        headers: vec![Header {
            id: HEADER_PRIVATE_ID.into(),
            name: "Private".into(),
            enabled: true,
            folders: vec![PathBuf::from("/photos/secret")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let reasons = collect_reasons(&config, Path::new("/photos/secret/.a.jpg"));
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert_eq!(reasons[0], Reason::OsHidden);
    assert_eq!(reasons[1].to_string(), "Private / folder / /photos/secret");
}

#[test]
fn hiding_an_archive_saves_one_folder_rule_for_the_archive_path() {
    let bytes = add_file_rules(
        DEFAULT_CONFIG.as_bytes(),
        HEADER_PRIVATE_ID,
        &[PathBuf::from("/photos/private.zip")],
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let private = value["headers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|header| header["id"] == HEADER_PRIVATE_ID)
        .unwrap();
    assert_eq!(private["folders"][0], "/photos/private.zip");
    assert!(private["files"].as_array().is_none_or(Vec::is_empty));
}

#[test]
fn archive_paths_use_folder_rules_as_single_containers() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            folders: vec![PathBuf::from("/photos/private.zip")],
            ..Default::default()
        }],
        ..Default::default()
    };

    assert!(!check_path(&config, Path::new("/photos/private.zip")));
    assert!(check_path(&config, Path::new("/photos/public.zip")));
}

#[test]
fn archive_keyword_rules_match_the_archive_name_not_member_names() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            keywords: vec![Keyword {
                text: "private".into(),
                exact: false,
                applies_to: "folders".into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    assert!(!check_path(&config, Path::new("/photos/private-trip.zip")));
    assert!(check_path(&config, Path::new("/photos/public-trip.zip")));
}

#[test]
fn archive_paths_keep_legacy_exact_file_rules_working() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            files: vec![PathBuf::from("/photos/private.zip")],
            ..Default::default()
        }],
        ..Default::default()
    };

    assert!(!check_path(&config, Path::new("/photos/private.zip")));
    assert!(check_path(&config, Path::new("/photos/public.zip")));
}

#[test]
fn excluded_folder_hides_descendants_unless_disabled() {
    let mut config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            name: "Private".into(),
            enabled: true,
            folders: vec![PathBuf::from("/photos/secret")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let path = Path::new("/photos/secret/trip/a.jpg");
    assert!(!check_path(&config, path));
    config.headers[0].enabled = false;
    assert!(check_path(&config, path));
}

#[test]
fn folder_without_subfolders_hides_only_its_own_files() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            folders: vec![PathBuf::from("/photos/secret")],
            folders_without_subfolders: vec![PathBuf::from("/photos/secret")],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(!check_path(&config, Path::new("/photos/secret/a.jpg")));
    assert!(check_path(&config, Path::new("/photos/secret/trip/a.jpg")));
}
