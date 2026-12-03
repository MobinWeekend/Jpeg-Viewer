//! Optional working-copy state for the external TOML theme authoring tool.
//!
//! The editor never mutates a registered definition. A working copy must pass
//! the normal external-theme validation pipeline before it can be previewed or
//! exported as a new directory.

use std::path::PathBuf;
use std::sync::Arc;

use crate::ui_theme::external::{ResolvedThemeVariant, ThemeDefinition};

pub(crate) const MAX_THEME_EDITOR_SOURCE_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct ThemeEditorState {
    pub(crate) source: String,
    pub(crate) asset_root: Option<PathBuf>,
    pub(crate) source_label: Option<String>,
    /// Original source file when this working copy came from a file theme.
    /// Saving in place is separately restricted to the per-user theme folder.
    pub(crate) target_file: Option<PathBuf>,
    pub(crate) validated: Option<Arc<ThemeDefinition>>,
    pub(crate) preview_light: Option<Arc<ResolvedThemeVariant>>,
    pub(crate) preview_dark: Option<Arc<ResolvedThemeVariant>>,
    pub(crate) validation_error: Option<String>,
}

impl ThemeEditorState {
    pub(crate) fn set_working_copy(
        &mut self,
        source: String,
        asset_root: Option<PathBuf>,
        source_label: impl Into<String>,
    ) -> Result<(), String> {
        if source.is_empty() || source.len() > MAX_THEME_EDITOR_SOURCE_BYTES {
            return Err(format!(
                "theme source must be between 1 byte and {} bytes",
                MAX_THEME_EDITOR_SOURCE_BYTES
            ));
        }
        self.source = source;
        self.asset_root = asset_root;
        self.source_label = Some(source_label.into());
        self.target_file = None;
        self.validated = None;
        self.preview_light = None;
        self.preview_dark = None;
        self.validation_error = None;
        Ok(())
    }

    pub(crate) fn invalidate(&mut self) {
        self.validated = None;
        self.preview_light = None;
        self.preview_dark = None;
        self.validation_error = None;
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_copy_rejects_empty_or_oversized_source() {
        let mut state = ThemeEditorState::default();
        assert!(state.set_working_copy(String::new(), None, "test").is_err());
        assert!(
            state
                .set_working_copy("x".repeat(MAX_THEME_EDITOR_SOURCE_BYTES + 1), None, "test")
                .is_err()
        );
    }

    #[test]
    fn editing_invalidates_a_previous_validation_result() {
        let mut state = ThemeEditorState::default();
        state
            .set_working_copy("[theme]".to_owned(), None, "test")
            .expect("small working copy");
        state.validation_error = Some("old error".to_owned());
        state.invalidate();
        assert!(state.validated.is_none());
        assert!(state.preview_light.is_none());
        assert!(state.preview_dark.is_none());
        assert!(state.validation_error.is_none());
    }
}
