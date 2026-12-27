//! Individual rules, how they match, and why an item is hidden.
use serde::Deserialize;
use std::fmt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Metadata rules attached to one exclusion header.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct MetadataTagRules {
    /// Whether one matching rule is enough, or every rule must match.
    pub(super) mode: TagMatchMode,
    pub(super) rules: Vec<MetadataTagRule>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum TagMatchMode {
    #[default]
    Any,
    All,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct MetadataTagRule {
    /// Lowercase metadata field name as exposed by the tag index, e.g. `keyword`.
    pub(super) field: String,
    /// Value to find in that field.
    pub(super) value: String,
    /// When true, the complete metadata value must match.
    pub(super) exact: bool,
}

impl MetadataTagRule {
    pub(super) fn matches(&self, tags: &[(String, String)]) -> bool {
        let field = self.field.trim();
        let value = self.value.trim().to_lowercase();
        if field.is_empty() || value.is_empty() {
            return false;
        }
        tags.iter().any(|(name, actual)| {
            name.eq_ignore_ascii_case(field)
                && if self.exact {
                    actual == &value
                } else {
                    actual.contains(value.as_str())
                }
        })
    }
}

impl MetadataTagRules {
    pub(super) fn matching_rules(&self, tags: &[(String, String)]) -> Vec<&MetadataTagRule> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        let matched = self
            .rules
            .iter()
            .map(|rule| rule.matches(tags))
            .collect::<Vec<_>>();
        let applies = match self.mode {
            TagMatchMode::Any => matched.iter().any(|matched| *matched),
            TagMatchMode::All => matched.iter().all(|matched| *matched),
        };
        if !applies {
            return Vec::new();
        }
        self.rules
            .iter()
            .zip(matched)
            .filter_map(|(rule, matched)| matched.then_some(rule))
            .collect()
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Keyword {
    pub(super) text: String,
    pub(super) exact: bool,
    /// "files", "folders", or empty for both.
    pub(super) applies_to: String,
    /// `text` prepared for matching on first use.
    #[serde(skip)]
    pub(super) pattern: OnceLock<Pattern>,
}

#[derive(Clone)]
pub(super) enum Pattern {
    Plain(String),
    Wildcard(Vec<char>),
}

impl Pattern {
    /// `*` matches any run of characters and `?` exactly one. Without `exact`,
    /// the pattern may match anywhere in the name.
    pub(super) fn new(text: &str, exact: bool) -> Self {
        let text = text.to_lowercase();
        if !text.contains(['*', '?']) {
            Self::Plain(text)
        } else if exact {
            Self::Wildcard(text.chars().collect())
        } else {
            Self::Wildcard(format!("*{text}*").chars().collect())
        }
    }
}

pub(super) fn wildcard_matches(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    // The last `*` seen and how far into the name it currently reaches.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, n));
            p += 1;
        } else if pattern.get(p).is_some_and(|&c| c == '?' || c == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((star_p, star_n)) = star {
            p = star_p + 1;
            n = star_n + 1;
            star = Some((star_p, n));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

impl Keyword {
    pub(super) fn matches(&self, path: &Path, is_dir: bool) -> bool {
        let skipped = if is_dir { "files" } else { "folders" };
        if self.text.is_empty() || self.applies_to == skipped {
            return false;
        }
        let Some(name) = path.file_name() else {
            return false;
        };
        let name = name.to_string_lossy().to_lowercase();
        match self
            .pattern
            .get_or_init(|| Pattern::new(&self.text, self.exact))
        {
            Pattern::Plain(text) if self.exact => name == *text,
            Pattern::Plain(text) => name.contains(text.as_str()),
            Pattern::Wildcard(pattern) => {
                wildcard_matches(pattern, &name.chars().collect::<Vec<_>>())
            }
        }
    }
}

/// The exclusion-list rule that matched.
#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Rule {
    File(PathBuf),
    Folder(PathBuf),
    Keyword {
        text: String,
        exact: bool,
        applies_to: String,
    },
    MetadataTag {
        field: String,
        value: String,
        exact: bool,
    },
}

/// Why an item is hidden.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    OsHidden,
    HiddenFile,
    NoMedia,
    List {
        header_id: String,
        header: String,
        rule: Rule,
    },
}

impl Reason {
    /// Position of the layer that produced this reason.
    pub(super) fn layer(&self) -> u8 {
        match self {
            Self::OsHidden => 0,
            Self::HiddenFile => 1,
            Self::NoMedia => 2,
            Self::List { .. } => 3,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OsHidden => f.write_str("operating system hidden"),
            Self::HiddenFile => f.write_str(".hidden"),
            Self::NoMedia => f.write_str(".nomedia"),
            Self::List { header, rule, .. } => match rule {
                Rule::File(path) => write!(f, "{header} / file / {}", path.display()),
                Rule::Folder(path) => write!(f, "{header} / folder / {}", path.display()),
                Rule::Keyword { text, .. } => write!(f, "{header} / keyword / {text}"),
                Rule::MetadataTag {
                    field,
                    value,
                    exact,
                } => {
                    if *exact {
                        write!(f, "{header} / metadata tag / {field} = {value}")
                    } else {
                        write!(f, "{header} / metadata tag / {field} contains {value}")
                    }
                }
            },
        }
    }
}
