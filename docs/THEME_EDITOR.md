# Optional Theme Editor

**Status:** Stage 10 implementation added; Rust and interactive verification pending.  
**Format:** JPEG Viewer theme schema v1 (TOML).

## Purpose

The optional editor is an authoring aid for the existing external TOML theme format. It is not required to install, select, use, reload, or hand-edit themes. It does not introduce another theme schema or a second validation implementation.

The first iteration is deliberately source-oriented. It provides a code-editor text area for the complete TOML document, a validation action, Light/Dark palette and sample-control previews, and export to a new theme directory. Colors, widgets, buttons, menus, typography, capabilities, preferences, and asset references are edited through their existing TOML schema tables.

## Working-copy rules

- Loading the active theme or browsing to `theme.toml` copies its source text into `ViewerApp::theme_editor`.
- The installed theme definition, registry entry, selected theme IDs, and source file are not mutated by editing.
- `New theme` creates a minimal dual-variant template with no external asset references.
- Text changes invalidate the previous validation result.
- Preview and export remain disabled until the current text is successfully validated. Resolved Light/Dark preview variants are cached in the working-copy state and are not rebuilt on every Settings frame.
- The editor source is limited to 1 MiB.
- The optional editor state is independent of Settings Save/Discard. Since editing does not apply the working copy to application settings, discarding Settings does not need to roll back the editor buffer.

## Validation and preview

`ThemeRegistry::validate_source` calls the same TOML parser, schema validator, and asset resolver used by installed themes. It returns an immutable `ThemeDefinition` but does not insert it into a registry or change the active selection.

When a working copy was loaded from a theme directory, relative asset paths resolve against that original directory. A scratch theme has no asset root and therefore cannot validate external asset references until it is loaded from a directory containing those files.

The preview displays metadata and the available Light and Dark core colors (`window`, `panel`, `surface`, `text`, `accent`) plus a sample control surface. Preview is intentionally non-invasive: it does not apply the working copy to the main application or replace the currently active theme. A light-only or dark-only theme previews only the variant it actually supplies; the editor never invents a missing variant.

## Export

`Export working copy…` asks the user to select a parent directory and creates a new child folder named after the validated theme ID:

```text
chosen-parent/
└── theme-id/
    ├── theme.toml
    └── referenced-assets/...
```

Export behavior:

- Existing files, folders, and symlinks at the destination are never overwritten.
- The destination directory is created exclusively. A failed export removes only the directory created by that attempt.
- The edited working-copy text is written as `theme.toml`; it does not copy the original TOML over the user's edits.
- Referenced preview, font, icon, and texture assets are copied from the immutable byte buffers that passed validation. Export does not reopen the source paths after validation.
- Asset paths are checked for absolute paths, parent traversal, canonical paths outside the source root, and non-regular files.
- The file count is limited to 1,024 and the aggregate bundle size to 64 MiB, enforced during copying.
- A scratch theme with external asset references cannot be exported until those assets are available from a loaded source directory.
- Export does not automatically install or activate the new theme. The user can import the exported folder through the existing theme-management controls.

Only directory export is included in this iteration; ZIP archive export is deferred.

## Deliberate limitations

- This is not a WYSIWYG editor. It edits TOML directly and uses the schema's existing names and accepted values.
- There are no separate color-picker forms for every color role. Direct TOML editing keeps the editor aligned with the full schema and avoids maintaining a second set of form controls.
- The preview is a palette/control-surface sample, not a full application screenshot or live style application.
- Syntax assistance is limited to egui's code-editor text-edit mode; no external language server or TOML editor dependency is added.
- Theme installation, selection, and runtime cache behavior remain owned by the existing theme manager.

## Verification

Stage 10 adds seven focused Rust tests for new-template schema validity, editor validation isolation, source-size limits, RGB/RGBA preview parsing, export of the working text, refusal to overwrite existing destinations, and traversal-path rejection. These tests are written but could not be executed in this environment because `cargo`, `rustc`, and `rustfmt` are unavailable.
