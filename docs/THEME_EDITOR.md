# Optional Theme Editor

**Status:** Source editor plus structured geometry/menu controls. Rust and interactive runtime verification are pending.
**Format:** JPEG Viewer theme schemas v1 and v2 (TOML). New-theme template uses schema v2.

## Purpose

The optional editor is an authoring aid for the existing external TOML theme format. It is not required to install, select, use, reload, or hand-edit themes. It does not introduce another theme schema or a second runtime validation implementation.

The editor combines a source-oriented TOML editor with focused structured controls for the properties introduced by the theme migration. The structured controls edit Light and Dark independently and include:

- The three numeric corner presets: `square`, `subtle`, and `rounded`.
- All ten menu metrics: item minimum height, horizontal padding, item spacing, popup margin, submenu gap, icon size, icon-action size, border stroke, bevel stroke, and separator stroke.
- Image viewport padding in top/right/bottom/left order and the fit-window padding policy.

The TOML text editor remains available for the complete schema, including colors, typography, capabilities, preferences, component-specific styles, opacity, toolbar/titlebar/desktop-menu geometry, and asset references. This keeps uncommon and future schema properties editable without a parallel GUI schema.

## Working-copy rules

- Loading the active theme or browsing to `theme.toml` copies its source text into `ViewerApp::theme_editor`.
- The installed theme definition, registry entry, selected theme IDs, and source file are not mutated by editing.
- `New theme` creates a minimal schema-v2 dual-variant template with no external asset references, all three numeric corner radii, and the complete menu metric table in both variants.
- Schema-v1 files remain editable. The structured panel offers an explicit **Upgrade working copy to schema v2** action. It changes only the private working copy, creates required Light/Dark radius tables for variants that exist, and inserts documented menu/viewport defaults. It does not rewrite the installed source.
- Structured property updates use `toml_edit` so unrelated comments and formatting are retained rather than serializing the entire document through a generic TOML value tree.
- Text and structured-property changes invalidate the previous validation result.
- Preview and export remain disabled until the current text is successfully validated. Resolved Light/Dark preview variants are cached in the working-copy state and are not rebuilt on every Settings frame.
- The editor source is limited to 1 MiB.
- The optional editor state is independent of Settings Save/Discard. Since editing does not apply the working copy to application settings, discarding Settings does not need to roll back the editor buffer.

## Validation and preview

`ThemeRegistry::validate_source` calls the same TOML parser, schema validator, and asset resolver used by installed themes. It returns an immutable `ThemeDefinition` but does not insert it into a registry or change the active selection.

When a working copy was loaded from a theme directory, relative asset paths resolve against that original directory. A scratch theme has no asset root and therefore cannot validate external asset references until it is loaded from a directory containing those files.

The preview displays metadata, available Light/Dark core colors (`window`, `panel`, `surface`, `text`, `accent`), a sample control, all three resolved corner presets, and a small menu sample using the variant's menu geometry. Preview is intentionally non-invasive: it does not apply the working copy to the main application or replace the currently active theme. A light-only or dark-only theme previews only the variant it actually supplies; the editor never invents a missing variant.

The structured editor's defaults match the runtime normalizer for optional schema-v2 menu and viewport properties. When a value is omitted, the panel shows the effective default; it does not insert that value into the source until the user changes it.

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

- This is not a WYSIWYG editor and does not apply a working copy to the running application.
- Structured controls are intentionally limited to the main migration-specific geometry and menu metrics. The TOML editor remains the full-fidelity interface for every other schema property.
- There are no separate color-picker forms for every color role. Direct TOML editing keeps the editor aligned with the full schema and avoids maintaining a second set of form controls.
- The preview is a palette, shape and menu sample, not a full application screenshot or live style application.
- Syntax assistance is limited to egui's code-editor text-edit mode; no external language server is added.
- Theme installation, selection, and runtime cache behavior remain owned by the existing theme manager.

## Verification

Focused Rust tests cover the new-theme template, editor validation isolation, source-size limits, RGB/RGBA preview parsing, structured property editing with comment preservation, schema-v1-to-v2 upgrade, export of the working text, refusal to overwrite existing destinations, and traversal-path rejection. These tests are written but could not be executed in this environment because `cargo`, `rustc`, and `rustfmt` are unavailable.
