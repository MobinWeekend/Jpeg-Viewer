//! Central visibility rules from `visibility.json` in the app config
//! directory. Nothing here modifies user files or filesystem attributes.

mod config;
mod draft;
mod evaluate;
mod filters;
mod header_edit;
mod hidden;
mod indicators;
mod lists;
mod loader;
mod migration;
mod query;
mod quick_rules;
mod rules;
mod session;
mod shortcuts;
mod storage;
mod switches;
#[cfg(test)]
mod tests;
mod transfer;
mod undo;

pub use config::{Config, Header, StartupMode};
pub use draft::{commit_draft, discard_draft, draft_scope, has_draft_changes};
pub use evaluate::DirFilter;
pub use filters::{has_active_filters, has_active_visibility_filters, needs_tag_index};
pub use header_edit::{
    HeaderEdit, edit_header, folder_includes_subfolders, saved_keyword_rule_index, saved_rules,
    saved_tag_rule_index, saved_tag_rules,
};
pub use hidden::{HiddenItem, always_show, find_hidden_until, set_always_show};
pub use indicators::{home_indicator_enabled, home_indicators, set_home_indicator};
pub use lists::{
    ListKind, header_in_list, is_in_list, opens_directly, paths_in, set_header_in_list,
    set_system_in_list, set_system_when_opened, system_in_list, system_when_opened, visible_paths,
};
pub use loader::{
    config, discard_damaged_config_and_show_all, keep_last_good_config, problem,
    recovery_has_last_good_config,
};
pub use query::{
    hidden_rules, invalidate_path_cache, is_path_visible, path_reasons, revision, unhide,
};
pub use quick_rules::{
    ItemTag, RuleState, hide, item_tags, remove_rules, rule_state, unhide_paths,
};
pub use rules::{Keyword, Reason, Rule};
pub use session::{
    Session, save_custom_startup_session, session, set_session, set_session_and_remember,
    set_startup_mode, startup_mode,
};
pub use shortcuts::{Shortcut, set_shortcut, shortcut};
pub use switches::{
    Switch, engine_enabled, folder_watch_interval_secs, folder_watching_enabled, header_states,
    hide_all_headers, saved_headers, saved_switches, set_folder_watch_interval_secs,
    set_folder_watching, set_header, set_switch, toggle_show_all_headers,
};
pub use transfer::{
    ImportPathList, ImportPathMapping, ImportPreview, export_to, import_reviewed, inspect_import,
};
pub use undo::{can_undo, undo_hide};

// Lets the modules above share their internal items through `use super::*`.
use config::*;
use draft::*;
use evaluate::*;
use header_edit::*;
#[cfg(test)]
use hidden::*;
#[cfg(test)]
use indicators::*;
use lists::*;
use loader::*;
use migration::*;
use query::*;
#[cfg(test)]
use quick_rules::*;
use rules::*;
use session::*;
use storage::*;
use switches::*;
use transfer::*;
use undo::*;
