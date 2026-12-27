use super::*;
use std::path::Path;

#[test]
fn keywords_match_plain_text_and_wildcards() {
    let matches = |text: &str, exact: bool, name: &str| {
        let keyword = Keyword {
            text: text.into(),
            exact,
            ..Default::default()
        };
        keyword.matches(Path::new(name), false)
    };
    assert!(matches("NSFW", false, "my-nsfw-pic.jpg"));
    assert!(!matches("nsfw", true, "nsfw.jpg"));
    assert!(matches("img_??.jpg", true, "IMG_07.jpg"));
    assert!(!matches("img_??.jpg", true, "img_007.jpg"));
    assert!(matches("trip*raw", false, "trip-2026-raw.jpg"));
    assert!(!matches("trip*raw", true, "trip-2026-raw.jpg"));
    assert!(matches("*a*ab", true, "aaab"));
    assert!(!matches("a?c", false, "ac"));
}

#[test]
fn metadata_tag_rules_support_any_and_all_matching() {
    let tags = vec![
        ("keyword".to_owned(), "private beach".to_owned()),
        ("artist".to_owned(), "alice".to_owned()),
    ];
    let rule = |field: &str, value: &str, exact| MetadataTagRule {
        field: field.into(),
        value: value.into(),
        exact,
    };
    let any = MetadataTagRules {
        mode: TagMatchMode::Any,
        rules: vec![
            rule("keyword", "beach", false),
            rule("title", "confidential", true),
        ],
    };
    let all = MetadataTagRules {
        mode: TagMatchMode::All,
        rules: vec![
            rule("keyword", "private beach", true),
            rule("artist", "alice", true),
        ],
    };
    let all_missing_one = MetadataTagRules {
        mode: TagMatchMode::All,
        rules: vec![
            rule("keyword", "private beach", true),
            rule("artist", "bob", true),
        ],
    };

    assert_eq!(any.matching_rules(&tags).len(), 1);
    assert_eq!(all.matching_rules(&tags).len(), 2);
    assert!(all_missing_one.matching_rules(&tags).is_empty());
    assert!(!rule("keyword", "beach", true).matches(&tags));
}

#[test]
fn metadata_tag_rule_index_matches_all_rule_fields() {
    let rules = vec![
        MetadataTagRule {
            field: "keyword".into(),
            value: "family".into(),
            exact: false,
        },
        MetadataTagRule {
            field: "keyword".into(),
            value: "family".into(),
            exact: true,
        },
        MetadataTagRule {
            field: "artist".into(),
            value: "alice".into(),
            exact: true,
        },
    ];

    assert_eq!(tag_rule_index(&rules, "keyword", "family", false), Some(0));
    assert_eq!(tag_rule_index(&rules, "keyword", "family", true), Some(1));
    assert_eq!(tag_rule_index(&rules, "artist", "alice", true), Some(2));
    assert_eq!(tag_rule_index(&rules, "artist", "bob", true), None);
}

#[test]
fn metadata_tag_rules_deserialize_from_a_header() {
    let config: Config = serde_json::from_str(
        r#"{
            "exclusions_enabled": true,
            "headers": [{
                "id": "header-private",
                "name": "Private",
                "enabled": true,
                "metadata_tags": {
                    "mode": "all",
                    "rules": [{ "field": "keyword", "value": "private" }]
                }
            }]
        }"#,
    )
    .unwrap();
    assert!(config.needs_tag_index());
    assert_eq!(config.headers[0].metadata_tags.mode, TagMatchMode::All);
    assert_eq!(config.headers[0].metadata_tags.rules.len(), 1);
}

#[test]
fn metadata_tag_reasons_are_attached_to_the_matching_header() {
    let config = Config {
        exclusions_enabled: true,
        headers: vec![Header {
            id: "header-private".into(),
            name: "Private".into(),
            enabled: true,
            metadata_tags: MetadataTagRules {
                mode: TagMatchMode::All,
                rules: vec![
                    MetadataTagRule {
                        field: "keyword".into(),
                        value: "private".into(),
                        exact: false,
                    },
                    MetadataTagRule {
                        field: "artist".into(),
                        value: "alice".into(),
                        exact: true,
                    },
                ],
            },
            ..Default::default()
        }],
        ..Default::default()
    };
    let tags = vec![
        ("keyword".to_owned(), "private collection".to_owned()),
        ("artist".to_owned(), "alice".to_owned()),
    ];
    let mut reasons = Vec::new();
    config.list_reasons_with_tags(Path::new("/photos/a.jpg"), false, Some(&tags), &mut reasons);
    assert_eq!(reasons.len(), 2);
    assert!(reasons.iter().all(|reason| matches!(
        reason,
        Reason::List { header_id, rule: Rule::MetadataTag { .. }, .. }
            if header_id == "header-private"
    )));
}
