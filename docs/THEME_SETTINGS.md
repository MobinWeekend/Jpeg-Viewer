# External Theme Settings Integration

**Stage:** 8 — Settings integration  
**Status:** PARTIALLY COMPLETE  
**Settings schema introduced by Stage 8:** 17  
**Current settings schema:** 18 (Stage 11 adds optional theme auto-reload)

## Purpose and ownership

The Settings window now separates three related choices:

- **Look profile** (`look_preference`): legacy application layout and desktop-integration behavior such as toolbar placement and profile-specific feature availability.
- **Appearance mode** (`theme_preference`): `system`, `light`, or `dark`; independent of the selected visual theme.
- **External theme selection**: one theme for both modes, or separate theme IDs for Light and Dark.

Selecting an external theme does not rewrite the Look profile or appearance mode. The value `auto` means that the external theme selection follows the currently resolved legacy Look profile. This preserves existing behavior for users who have not selected an external theme.

## Persisted settings

The INI `Settings` section now stores:

| Key | Meaning | Default |
|---|---|---|
| `external_theme_id` | Theme used for both modes when separate mode selection is disabled | `auto` |
| `external_theme_light_id` | Theme used in Light mode when separate mode selection is enabled | `auto` |
| `external_theme_dark_id` | Theme used in Dark mode when separate mode selection is enabled | `auto` |
| `external_theme_use_separate_modes` | Whether the Light and Dark theme IDs are independent | `false` |

Theme IDs are validated as lowercase ASCII letters, digits, hyphens, and underscores, with a maximum length of 64 bytes. Paths and display names are not accepted as IDs. Invalid IDs fall back to `auto` during load.

The settings schema was incremented from 16 to 17 for these keys. Existing INI files retain the default `auto` behavior and continue to use their existing Look profile.

## Selection and resolution flow

1. `ViewerApp::new` discovers user-installed and bundled themes into `ThemeRegistry`.
2. Startup applies the saved appearance mode and legacy Look profile.
3. `apply_external_theme_from_settings` resolves `auto` IDs from the active Look profile and validates that each selected theme supplies the required variant.
4. `ThemeRegistry::prepare_selection` prepares both variants before any active selection is committed.
5. The adapter applies the selected resolved variant, cached paint tokens, feature preferences, and supported TTF/OTF font assets.
6. The registry commits the prepared Light/Dark pair only after application succeeds.
7. `ViewerApp::logic` checks whether System appearance changed and switches to the already-resolved counterpart. It does not read theme files or parse TOML in the frame loop.

A shared-theme selector only lists definitions that provide both Light and Dark. Separate selectors list definitions that provide the corresponding mode. A missing or invalid saved theme falls back to the resolved Look-profile theme and produces a visible notice rather than leaving a partially applied style.

When separate selection is disabled, the active theme for the current appearance mode becomes the shared selection. When separate selection is enabled, the previous shared selection is copied into both mode fields.

## Settings preview and Save/Discard

Theme selection, Light/Dark/System changes, and Look profile changes apply immediately as Settings previews. They update the in-memory `AppSettings` and the active runtime theme, but they do not write the INI file automatically.

- **Save** persists the selected theme IDs, separate-mode flag, appearance mode, and other settings through the existing `SettingsManager::save_if_dirty` transaction.
- **Discard** restores the pre-session `AppSettings` snapshot and calls `restore_preview_runtime`, which reapplies the saved appearance mode, Look profile, theme selection, fonts, and backdrop settings.
- **Restore theme defaults** changes only the external theme selectors back to `auto`; it does not change Light/Dark/System or unrelated settings.

Theme file management operations are explicit filesystem actions. Importing a theme installs its validated bundle in the user theme directory; exporting creates a copy in the chosen folder; reloading refreshes the selected file-backed theme. These file operations are not undone by Settings Discard. Discard does restore the previous settings and active theme selection. If a theme file was edited and explicitly reloaded during the Settings session, the reloaded file/cache itself remains the current installed version.

## Theme information and preview

The Settings section shows the active theme name, ID, version, author, description, license, and the theme selected for the other appearance mode. The palette preview displays window, panel, surface, and accent colors. Selecting a theme also previews it live in the application until Save or Discard.

The optional image preview asset is loaded and cached by the theme loader, but Stage 8 does not yet render that image in Settings. The palette swatches are the current static preview surface.

## Import, export, reload, and user directory

The user theme directory is:

1. `dirs::data_local_dir()/JPEG Viewer/themes`, when available;
2. otherwise `dirs::config_dir()/JPEG Viewer/themes`;
3. otherwise the home directory fallback.

This matches the first theme discovery root so imported files are discoverable after restart. Each imported theme is placed in its own directory named by its stable theme ID, with `theme.toml` at the directory root.

Import accepts a selected file named exactly `theme.toml`. The file is parsed and validated before it is copied. Only the manifest and assets referenced by the validated definition are copied; unrelated files in the source folder are ignored. The imported copy is loaded and validated again before it is registered and selected.

Import/export safeguards include:

- Stable theme IDs rather than display names or arbitrary paths.
- Refusal to replace an already-installed ID or an existing export directory.
- `symlink_metadata` checks so dangling symlink destinations are not mistaken for absent paths.
- Relative asset-path validation and canonical source containment checks.
- Rejection of non-regular files and paths that escape the theme directory.
- A limit of 1,024 referenced files and 64 MiB total copied content.
- A bounded read during copying, so a file that grows after metadata inspection cannot bypass the aggregate size limit.
- Partial destination cleanup on a failed copy.
- Embedded built-in themes export their embedded TOML source, so export does not depend on the original development checkout path.

Export never overwrites an existing destination. The user must choose another folder or remove/rename the existing export themselves. Reload is explicit and only enabled when at least one currently selected theme is file-backed.

## Error handling and limitations

- Invalid themes and failed selection preparation leave the previous active style in place and display an error/diagnostic.
- Discovery diagnostics are shown in a collapsible Settings group.
- Import/export success messages are separate from error messages.
- The current `egui` adapter only registers TTF/OTF font files. Other validated font containers remain cached but are not passed to egui.
- Button-animation preferences remain modeled but are not applied by the shared button component yet.
- The optional image preview is not rendered in this stage.
- Rust compilation and interactive Save/Discard verification remain outstanding because the available environment does not contain Cargo, rustc, or rustfmt.

## Verification

The Stage 8 static validator checks settings persistence, startup/runtime hooks, Save/Discard restoration hooks, selection/import/export controls, embedded export source, and import/export containment/size safeguards. Existing theme, preference, menu, and packaging validators remain applicable. Rust tests were added for embedded export, no-overwrite behavior, dangling symlink detection (Unix), and relative path validation, but they have not been executed without a Rust toolchain.
