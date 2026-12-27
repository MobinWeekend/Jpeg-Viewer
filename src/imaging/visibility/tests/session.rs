use super::*;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn system_list_switches_lift_only_the_system_rules() {
    let config = Config {
        enabled: true,
        dot_hidden: true,
        system_in_recent: true,
        ..Config::default()
    };
    let path = Path::new("/photos/.secret.jpg");
    assert!(!config.has_active_filters_for_list(ListKind::Recent));
    assert!(config.has_active_filters_for_list(ListKind::Queue));
    assert!(check_path(
        &list_config(config.clone(), ListKind::Recent),
        path
    ));
    assert!(!check_path(&list_config(config, ListKind::Queue), path));
}

#[test]
fn opening_directly_never_overrides_a_header() {
    let header = Reason::List {
        header_id: "a".into(),
        header: "A".into(),
        rule: Rule::Folder(PathBuf::from("/photos")),
    };
    assert!(only_system_reasons(&[Reason::NoMedia, Reason::HiddenFile]));
    assert!(!only_system_reasons(&[Reason::NoMedia, header]));
    assert!(!only_system_reasons(&[]));
}

#[test]
fn system_home_circle_is_hollow_only_while_hiding() {
    let unused = Config {
        enabled: true,
        ..Config::default()
    };
    let used = Config {
        dot_hidden: true,
        ..unused.clone()
    };
    assert!(!home_indicators_for(&unused)[0].hollow);
    assert!(home_indicators_for(&used)[0].hollow);
    // With the engine off, nothing is being hidden.
    let off = Config {
        enabled: false,
        ..used
    };
    assert!(!home_indicators_for(&off)[0].hollow);
}

#[test]
fn session_header_overrides_are_keyed_by_stable_id() {
    let id = "header-id-that-survives-renames";
    let config = Config {
        headers: vec![Header {
            id: id.into(),
            name: "Renamed header".into(),
            enabled: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let session = Session {
        headers: HashMap::from([(id.into(), false)]),
        ..Default::default()
    };
    let applied = apply(config, &session);
    assert!(!applied.headers[0].enabled);
}

#[test]
fn show_all_reveals_without_editing_rules() {
    let base = Config {
        dot_hidden: true,
        exclusions_enabled: true,
        ..Default::default()
    };
    let session = Session {
        show_all: true,
        ..Default::default()
    };
    let shown = apply(base.clone(), &session);
    assert!(!shown.dot_hidden && !shown.exclusions_enabled);
    assert!(base.dot_hidden && base.exclusions_enabled);
}

#[test]
fn each_list_has_its_own_header_setting() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            name: "Private".into(),
            enabled: false,
            files: vec!["/p/a.jpg".into()],
            in_queue: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let path = Path::new("/p/a.jpg");
    assert!(check_path(
        &list_config(config.clone(), ListKind::Queue),
        path
    ));
    assert!(!check_path(&list_config(config, ListKind::Recent), path));
}
