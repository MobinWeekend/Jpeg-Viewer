use super::*;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn hidden_item_search_stops_when_superseded() {
    let (found, truncated) = find_hidden_with(
        &Config::default(),
        Path::new("/this-path-must-not-be-read"),
        || true,
    );
    assert!(found.is_empty());
    assert!(!truncated);
}

#[test]
fn hidden_items_are_found_and_can_be_always_shown() {
    let root = std::env::temp_dir().join(format!("jv-hidden-{}", rand::random::<u64>()));
    fs::create_dir_all(root.join(".secret")).unwrap();
    fs::write(root.join(".secret/a.jpg"), b"").unwrap();
    fs::write(root.join("b.jpg"), b"").unwrap();
    let config = Config {
        dot_hidden: true,
        ..Default::default()
    };
    let (found, truncated) = find_hidden_with(&config, &root, || false);
    fs::remove_dir_all(&root).unwrap();
    assert!(!truncated);
    assert_eq!(found, vec![(root.join(".secret"), vec![Reason::OsHidden])]);

    let added = set_always_show_rule(b"{}", Path::new("/a.jpg"), true).unwrap();
    let config: Config = serde_json::from_slice(&added).unwrap();
    assert_eq!(config.always_show, vec![PathBuf::from("/a.jpg")]);
    let removed = set_always_show_rule(&added, Path::new("/a.jpg"), false).unwrap();
    let config: Config = serde_json::from_slice(&removed).unwrap();
    assert!(config.always_show.is_empty());
}

#[test]
fn always_shown_folder_overrules_list_rules() {
    let file = |p: &str| Reason::List {
        header_id: "h".into(),
        header: "h".into(),
        rule: Rule::File(p.into()),
    };
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            name: "Private".into(),
            enabled: true,
            folders: vec!["/p/secret".into(), "/p/secret/trip".into()],
            files: vec!["/p/secret/trip/no.jpg".into()],
            ..Default::default()
        }],
        always_show: vec!["/p/secret/trip".into()],
        ..Default::default()
    };
    assert!(check_path(&config, Path::new("/p/secret/trip/a.jpg")));
    assert!(check_path(&config, Path::new("/p/secret/trip/sub/a.jpg")));
    assert!(!check_path(&config, Path::new("/p/secret/other.jpg")));
    assert!(!check_path(&config, Path::new("/p/secret/trip/no.jpg")));
    let mut passage = vec![file("/p/secret")];
    config.apply_always_show(Path::new("/p/secret"), true, &mut passage);
    assert!(passage.is_empty());
}

#[test]
fn always_show_overrides_an_excluded_parent_folder() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            enabled: true,
            folders: vec![PathBuf::from("/photos/secret")],
            ..Default::default()
        }],
        always_show: vec![PathBuf::from("/photos/secret/a.jpg")],
        ..Default::default()
    };
    assert!(check_path(&config, Path::new("/photos/secret/a.jpg")));
    assert!(!check_path(&config, Path::new("/photos/secret/b.jpg")));
}
