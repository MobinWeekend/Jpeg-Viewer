use super::*;
use serde_json::Value;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

#[test]
fn tag_rules_can_be_added_matched_and_removed() {
    let start =
        br#"{ "headers": [{ "id": "h", "name": "Private", "enabled": true, "extra": 1 }] }"#;
    let edit = |bytes: &[u8], edit: HeaderEdit| apply_header_edit(bytes, "h", edit).unwrap();
    let add = |field: &str, value: &str| HeaderEdit::AddTagRule {
        field: field.into(),
        value: value.into(),
        exact: false,
    };
    let one = edit(start, add("keyword", " Family "));
    let two = edit(
        &edit(&one, add("rating", "1")),
        HeaderEdit::SetTagMode { all: true },
    );
    let config = parse_config(&two).unwrap();
    let tags = &config.headers[0].metadata_tags;
    assert_eq!(tags.mode, TagMatchMode::All);
    let found = [("keyword".to_owned(), "my family".to_owned())];
    assert!(tags.matching_rules(&found).is_empty());
    let left = edit(&two, HeaderEdit::RemoveTagRule { index: 1 });
    let config = parse_config(&left).unwrap();
    assert_eq!(
        config.headers[0].metadata_tags.matching_rules(&found).len(),
        1
    );
    let value: Value = serde_json::from_slice(&left).unwrap();
    assert_eq!(value["headers"][0]["extra"], 1);
    assert!(apply_header_edit(start, "h", add("keyword", " ")).is_err());
    assert!(apply_header_edit(start, "h", HeaderEdit::RemoveTagRule { index: 0 }).is_err());
}

#[test]
fn updating_keyword_rules_preserves_rule_and_config_fields() {
    let start = br#"{
        "unknown_top_level": true,
        "headers": [{
            "id": "h",
            "name": "Private",
            "unknown_header": 17,
            "keywords": [{
                "text": "draft",
                "exact": true,
                "applies_to": "folders",
                "unknown_rule": "keep"
            }]
        }]
    }"#;
    let updated = apply_header_edit(
        start,
        "h",
        HeaderEdit::UpdateKeywordRule {
            index: 0,
            text: "private".into(),
            exact: false,
            applies_to: "files".into(),
        },
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&updated).unwrap();
    assert_eq!(value["unknown_top_level"], true);
    assert_eq!(value["headers"][0]["unknown_header"], 17);
    assert_eq!(value["headers"][0]["keywords"][0]["text"], "private");
    assert_eq!(value["headers"][0]["keywords"][0]["exact"], false);
    assert_eq!(value["headers"][0]["keywords"][0]["applies_to"], "files");
    assert_eq!(value["headers"][0]["keywords"][0]["unknown_rule"], "keep");
    assert!(
        apply_header_edit(
            &updated,
            "h",
            HeaderEdit::UpdateKeywordRule {
                index: 3,
                text: "x".into(),
                exact: false,
                applies_to: String::new(),
            }
        )
        .is_err()
    );
}

#[test]
fn updating_keyword_rules_edits_all_match_options() {
    let start = br#"{
        "headers": [{
            "id": "h",
            "name": "Private",
            "keywords": [
                {"text":"tag", "exact":true, "applies_to":"files", "keep":1},
                {"text":"tag", "exact":false, "applies_to":"folders", "keep":2}
            ]
        }]
    }"#;
    let updated = apply_header_edit(
        start,
        "h",
        HeaderEdit::UpdateKeywordRule {
            index: 1,
            text: "private".into(),
            exact: true,
            applies_to: "files".into(),
        },
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&updated).unwrap();
    assert_eq!(value["headers"][0]["keywords"][0]["text"], "tag");
    assert_eq!(value["headers"][0]["keywords"][1]["text"], "private");
    assert_eq!(value["headers"][0]["keywords"][1]["exact"], true);
    assert_eq!(value["headers"][0]["keywords"][1]["applies_to"], "files");
    assert_eq!(value["headers"][0]["keywords"][1]["keep"], 2);
}

#[test]
fn keyword_rule_lookup_distinguishes_same_text_with_different_options() {
    let rules = vec![
        Keyword {
            text: "private".into(),
            exact: true,
            applies_to: "files".into(),
            pattern: OnceLock::new(),
        },
        Keyword {
            text: "private".into(),
            exact: false,
            applies_to: "folders".into(),
            pattern: OnceLock::new(),
        },
    ];
    assert_eq!(
        keyword_rule_index(&rules, "private", false, "folders"),
        Some(1)
    );
    assert_eq!(
        keyword_rule_index(&rules, "private", true, "files"),
        Some(0)
    );
    assert_eq!(keyword_rule_index(&rules, "private", false, "files"), None);
}

#[test]
fn updating_path_rules_replaces_only_the_selected_path() {
    let start = br#"{
        "headers": [{
            "id": "h",
            "name": "Private",
            "files": ["/old/a.jpg", "/keep/b.jpg"],
            "folders": ["/old/folder"]
        }]
    }"#;
    let updated = apply_header_edit(
        start,
        "h",
        HeaderEdit::UpdateRule {
            list: "files",
            index: 0,
            value: "/new/a.jpg".into(),
        },
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&updated).unwrap();
    assert_eq!(value["headers"][0]["files"][0], "/new/a.jpg");
    assert_eq!(value["headers"][0]["files"][1], "/keep/b.jpg");
    assert_eq!(value["headers"][0]["folders"][0], "/old/folder");
}

#[test]
fn updating_metadata_rules_preserves_unknown_fields() {
    let start = br#"{
        "headers": [{
            "id": "h",
            "name": "Private",
            "metadata_tags": {
                "rules": [{
                    "field": "artist",
                    "value": "alice",
                    "exact": true,
                    "unknown_rule": "keep"
                }]
            }
        }]
    }"#;
    let updated = apply_header_edit(
        start,
        "h",
        HeaderEdit::UpdateTagRule {
            index: 0,
            field: "keyword".into(),
            value: "private".into(),
            exact: false,
        },
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&updated).unwrap();
    assert_eq!(
        value["headers"][0]["metadata_tags"]["rules"][0]["field"],
        "keyword"
    );
    assert_eq!(
        value["headers"][0]["metadata_tags"]["rules"][0]["value"],
        "private"
    );
    assert_eq!(
        value["headers"][0]["metadata_tags"]["rules"][0]["exact"],
        false
    );
    assert_eq!(
        value["headers"][0]["metadata_tags"]["rules"][0]["unknown_rule"],
        "keep"
    );
    assert!(
        apply_header_edit(
            &updated,
            "h",
            HeaderEdit::UpdateTagRule {
                index: 9,
                field: "keyword".into(),
                value: "private".into(),
                exact: false,
            }
        )
        .is_err()
    );
}

#[test]
fn headers_can_be_added_edited_and_removed() {
    let edit = |bytes: &[u8], id: &str, change| apply_header_edit(bytes, id, change).unwrap();
    let added = edit(
        DEFAULT_CONFIG.as_bytes(),
        "",
        HeaderEdit::Add("Work".into()),
    );
    let config: Config = serde_json::from_slice(&added).unwrap();
    assert_eq!(config.headers.len(), 4);
    let id = config.headers[3].id.clone();
    let ruled = edit(
        &added,
        &id,
        HeaderEdit::AddRule {
            list: "keywords",
            value: "draft".into(),
        },
    );
    let config: Config = serde_json::from_slice(&ruled).unwrap();
    assert_eq!(config.headers[3].keywords.len(), 1);
    let cleared = edit(
        &ruled,
        &id,
        HeaderEdit::RemoveRule {
            list: "keywords",
            index: 0,
        },
    );
    let removed = edit(&cleared, "header-sensitive", HeaderEdit::Remove);
    let config: Config = serde_json::from_slice(&removed).unwrap();
    assert_eq!(config.headers.len(), 3);
    assert!(config.headers[2].keywords.is_empty());
    let bad = HeaderEdit::Update {
        name: "x".into(),
        color: "red".into(),
    };
    assert!(apply_header_edit(&removed, &id, bad).is_err());
}

#[test]
fn hiding_adds_a_rule_and_keeps_unknown_fields() {
    let bytes = add_file_rules(
        DEFAULT_CONFIG.replacen('{', "{\"extra\": 1,", 1).as_bytes(),
        HEADER_PRIVATE_ID,
        &[PathBuf::from("/photos/a.jpg")],
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["extra"], 1);
    let mut config: Config = serde_json::from_slice(&bytes).unwrap();
    // Hiding records a rule; the show settings decide whether it applies.
    config.enabled = true;
    config.exclusions_enabled = true;
    assert!(!check_path(&config, Path::new("/photos/a.jpg")));
    assert!(check_path(&config, Path::new("/photos/b.jpg")));
}

#[test]
fn undo_steps_back_until_an_outside_edit() {
    let edit = |before: &str, after: &str| (before.as_bytes().to_vec(), after.as_bytes().to_vec());
    let mut stack = Vec::new();
    push_undo(&mut stack, edit("a", "b"));
    push_undo(&mut stack, edit("b", "b"));
    push_undo(&mut stack, edit("b", "c"));
    assert_eq!(pop_undo(&mut stack, b"c").unwrap().0, b"b");
    assert_eq!(pop_undo(&mut stack, b"b").unwrap().0, b"a");
    assert!(pop_undo(&mut stack, b"a").is_err());

    push_undo(&mut stack, edit("a", "b"));
    push_undo(&mut stack, edit("b", "c"));
    assert!(pop_undo(&mut stack, b"edited").is_err());
    assert!(stack.is_empty());
}

#[test]
fn saving_a_switch_keeps_rules_and_unknown_fields() {
    let legacy = br#"{ "extra": 1, "headers": [{ "name": "Private", "enabled": true, "files": ["/a.jpg"] }] }"#;
    let (start, migrated) = migrate_config(legacy).unwrap();
    assert!(migrated);
    let id = serde_json::from_slice::<Value>(&start).unwrap()["headers"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let on = set_flag(&start, None, Switch::Exclusions.key(), true).unwrap();
    let off = set_flag(&on, Some(&id), "enabled", false).unwrap();
    let value: Value = serde_json::from_slice(&off).unwrap();
    assert_eq!(value["extra"], 1);
    assert_eq!(value["exclusions_enabled"], true);
    assert_eq!(value["headers"][0]["enabled"], false);
    assert_eq!(value["headers"][0]["files"][0], "/a.jpg");
    assert!(set_flag(&start, Some("missing-header"), "enabled", true).is_err());
}

#[test]
fn every_switch_reads_the_field_it_writes() {
    // Some switches default to on, so start with every one of them off.
    let mut all_off = b"{}".to_vec();
    for switch in Switch::ALL {
        all_off = set_flag(&all_off, None, switch.key(), false).unwrap();
    }
    for switch in Switch::ALL {
        let bytes = set_flag(&all_off, None, switch.key(), true).unwrap();
        let config = parse_config(&bytes).unwrap();
        for other in Switch::ALL {
            assert_eq!(other.get(&config), other == switch, "{switch:?} {other:?}");
        }
    }
}

#[test]
fn saving_a_draft_keeps_rules_added_elsewhere() {
    let base = serde_json::json!({"headers": [{"id": "a", "name": "A", "files": ["1"]}]});
    let draft = serde_json::json!({"headers": [{"id": "a", "name": "B", "files": []}]});
    let current = serde_json::json!({"headers": [{"id": "a", "name": "A", "files": ["1", "2"]}]});
    let merged = merge_changes(&base, &draft, &current);
    assert_eq!(merged["headers"][0]["name"], "B");
    assert_eq!(merged["headers"][0]["files"], serde_json::json!(["2"]));
}
