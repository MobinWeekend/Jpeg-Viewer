# Visibility & Exclusion System: Handoff

Project: JPEG Viewer (Rust, egui). State as of 25 December 2026.

## Prompt for the next agent

Copy everything in this block. Attach the repository, **the original specification** ("Implement a Visibility & Exclusion System") and this file.

```
You are continuing the Visibility & Exclusion System in this Rust/egui JPEG Viewer.
Read VISIBILITY_HANDOFF.md and the original specification first. Stages 1 to 11
build without errors (user report); later stages have not been compiled. The specification
is the source of truth; the handoff says what exists.

Before changing anything, run `cargo build` and `cargo test`, and fix any failures.
Then work through "Remaining work" in order, one phase at a time.

Rules:
- All visibility decisions go through src/imaging/visibility.rs. No second filter.
- Never delete, move or modify excluded files or filesystem attributes.
- With all filters off, behaviour must match the app without this feature.
- Disabling or revealing must never erase saved rules.
- Tests must not read or write the real user's config.
- Follow the existing code and UI style. Add tests for new engine behaviour.
- After each phase: build, test, run clippy, commit, update this handoff, and
  report what you verified and what you did not.
Do not mark a requirement done unless you have checked it.
Ask me only when the specification is ambiguous and the choice is hard to reverse.
```

## Stages added without a compiler

**Read this first.** These stages were written where no Rust toolchain or crate registry was reachable (the repository pins Rust 1.99.1). **Nothing below has been compiled, tested, formatted or linted.** The build status under "Done" describes only the code as it was before these stages. The original specification was not attached either.

**Update:** the user built stages 1 to 10 and reported no errors. No test count or warning list was given, and nothing was reported as tried by hand. A later report: stage 11 also built with no errors. Stages after 11 are uncompiled.

Before any new work: `cargo fmt`, `cargo build`, `cargo test`, `cargo clippy`, and fix what fails.

### Stage 1: fixes found by reading the code
- "Hide under" now releases temporary switches that would have revealed the file again (exclusion list off, or that header off). "Show all" is left on, and the status line says the files are still shown.
- A file in Always Show inside an excluded folder was listed in the folder but dropped from recents, favorites and session restore. `check_path` now agrees with `DirFilter`.
- "Hide under" on a selection with no files (archive entries only) now reports an error instead of turning a header on.
- Tests added, not run: `always_show_overrides_an_excluded_parent_folder`, `hiding_releases_only_the_switches_that_would_reveal_it`.
- Open question: an Always Show **folder** inside an excluded folder is visible itself, but its contents stay hidden. Check the specification.

### Stage 2: invalid `visibility.json` is shown in the UI
- The toolbar button reads "Visibility ⚠" and the menu shows the parse or read error.
- Only the Masonry toolbar shows it. A warning visible from the viewer and Home is still to do (Phase 5).
- Test added, not run: `invalid_config_reports_why`.

### Stage 3: all folder tabs follow switch changes
- A switch change, "Hide under" or Undo marks every folder Masonry tab stale. The current tab reloads at once and others when next shown.
- Edits made to `visibility.json` outside the app still need ↻. Non-folder Masonry tabs still don't update.
- No new tests (UI code). Check by hand with two folder tabs open.

### Stage 4: wildcard keywords (part of Phase 2)
- `*` matches any run of characters, `?` exactly one. With `exact` the pattern must match the whole name; otherwise it may match anywhere in it.
- Each keyword is lowercased or compiled once, on first use. The file name is still lowercased on every check.
- Behaviour change: a saved keyword containing a literal `*` or `?` is now a pattern. There is no escape. Confirm this against the specification.
- Test added, not run: `keywords_match_plain_text_and_wildcards`.

### Stage 5: coverage gaps (part of Phase 3)
Found by searching for code that lists or expands files. Excluded items are now skipped by:
- Compare's previous/next pane buttons.
- Opening a favorite in the viewer (other excluded favorites were included).
- Queue playback. The queue itself is unchanged, and the item you pick still opens.
- Playlists (`.jvq`/`.txt`) opened from Home or expanded into Masonry, and their Home preview.
- Judgement call: queue entries are filtered like favorites. Check this against the specification.
- Not covered at this stage: entries inside archives (see stage 11). Sidebar queue thumbnails still show excluded items.
- No new tests (UI code paths).

### Stage 6: Home previews follow visibility changes
- Switch changes, "Hide under" and Undo now discard cached Home previews and running preview jobs, so a card is rebuilt without the hidden image.
- Outside edits to `visibility.json` still don't refresh them.

### Stage 7: the info panel says why a file is excluded (part of Phase 3)
- When the current file is excluded, the info panel lists each reason under "Excluded by visibility rules". Reasons are still strings (structured reasons remain Phase 2).
- The path cache now stores reasons; `is_path_visible` and `path_reasons` share it.
- Archive entries show nothing.
- Test added, not run: `reasons_from_a_parent_folder_are_listed_once`.

### Stage 8: structured reasons (part of Phase 2)
- `DirFilter::reasons` and `path_reasons` return `Reason` values (layer, and for list matches the header and rule) in place of strings. The info panel shows the same text as before.
- `path_reasons` sorts by layer: OS hidden, `.hidden`, `.nomedia`, list.
- The header is identified by name, because stable IDs don't exist yet.
- Tests changed or added, not run: `reasons_from_a_parent_folder_are_listed_once`, `reasons_are_in_layer_order`.

### Stage 9: multi-level Undo (part of Phase 4)
- The Visibility menu's "Undo last hide" can be used repeatedly, up to the last 20 hides.
- An outside edit to `visibility.json` drops the whole undo history.
- History is per run of the app. An Undo button right after hiding is still to do.
- Test added, not run: `undo_steps_back_until_an_outside_edit`.

### Stage 10: review of stages 1 to 9
- Fixed a stage 5 bug: "Play queue" treated the first item as picked, so it was shown even when excluded. Only an item you click is exempt now.
- The empty-queue message now mentions excluded entries.
- No new tests (UI code). Check by hand: exclude the first queued image, press Play, then click that image in the queue.

### Stage 11: archive contents are filtered (part of Phase 3)
- ZIP, 7z and RAR listings skip images hidden by keyword rules or, with the dot switch on, by a dot-prefixed name. Folder names inside the archive count.
- Marker files and exact file or folder rules don't apply inside archives.
- Session restore now drops archive images that are excluded, or whose archive file is.
- Open archive views don't update when switches change; reopen the archive.
- Judgement call: which layers apply inside archives. Check against the specification.
- Test added, not run: `archive_members_follow_dot_and_keyword_rules`.

### Stage 12: saved switches in Settings (part of Phase 5)
- New Settings page, "Visibility & Exclusions": the seven saved switches and each header's on/off.
- Changes are written to `visibility.json` at once, not on the Settings window's Save button, and the page says so.
- Saving keeps rules and unknown fields, drops the matching temporary override, and clears the Undo history.
- Folder Masonry tabs and Home previews update. The Viewer's current image list and open archives don't until reopened.
- OS-hidden and Windows-system switches are greyed out on platforms where they do nothing.
- Not done: header add/rename/recolor/remove, rule editors, confirmations, a settings search entry.
- Tests added, not run: `saving_a_switch_keeps_rules_and_unknown_fields`, `every_switch_reads_the_field_it_writes`.

### Stage 13: fix the reported `cargo check` diagnostics
- Removed the unused `Switch` import from `src/app/settings_menu/visibility.rs`.
- Wrapped the `Some(Err(error))` match arm in a block and terminated `insert_temp` with a semicolon. This discards its `RawKey` return value so every match arm returns `()`.
- Removed the unused `super::*` import from `src/app/workspace/compare_tools.rs`.
- Validation is blocked in this environment: the repository pins Rust 1.99.1, but `rustc`, `cargo`, `rustup` and `rustfmt` are not installed. No build, test, formatting or clippy result is claimed.
- The supplied ZIP has no `.git` metadata, so no commit could be made.
- No new visibility stage was started. Phase 1 remains open until the repaired tree is checked with the pinned Rust toolchain. The original specification is also absent from the supplied files; consult it before making requirements-level decisions.

## Done

**Historical build status (before stages 1–12):** all earlier rounds, including Hide under, were reported to compile with Rust 1.97 on Linux with no warnings, and 496 tests passed. Clippy was not run. Nothing was tried by hand in the running app, and Windows and macOS were untested. This is not validation of the current snapshot; see Stage 13.

**Engine** (`src/imaging/visibility.rs`)
- Dot-prefixed items, Windows Hidden/System attributes, macOS hidden flag
- `.hidden`, `.nomedia`, optional hiding of `.nomedia` folders
- Headers with file, folder and keyword rules (contains/exact; files, folders or both)
- Always Show paths (override the exclusion list only)
- All matching reasons are collected as strings
- `visibility.json` in `<config dir>/Jpeg Viewer/`, created with NSFW, Sketchy and Private (all layers off), reloaded on change
- Temporary session overrides, including Show All

**Filtering wired into**
- Folder loading, recursive scans, folder previews (`imaging/loader.rs`, `app/queues/actions.rs`)
- Recent, pinned, Favorites opening and sidebar (`app/workspace/new_tab.rs`, `app/queues/ui/sidebar.rs`)
- Session restore (`app/workspace/session.rs`)
- An explicitly opened excluded file stays in the list (`app/loading.rs`)

**UI:** Visibility menu on the Masonry toolbar (`app/workspace/visibility_menu.rs`).

**Hide under:** Masonry right-click on an image (or the selection) adds exact file rules, turns on that header and the list, saves atomically and keeps unknown fields. Undo sits in the Visibility menu (multi-level since stage 9).

## Known limitations

- Session restore drops excluded files, even explicitly opened ones; saving then removes them from the session.
- Non-folder tabs don't update when rules or switches change (see stage 3).
- No filesystem watching. Cached path checks expire after 5 seconds.
- Each config edit or switch change leaks a small `Config` allocation so `config()` can return `&'static`. Consider `Arc`.
- Path checks run on the UI thread and may stall on slow network drives.
- Rules match paths as written (no normalization for case, symlinks or separators).
- Session header overrides are keyed by header name, not a stable ID.
- An invalid `visibility.json` at startup silently means no filtering (error goes to stderr only). The Masonry Visibility menu shows this (stage 2).

- Turning on the list through Hide under also activates rules in other enabled headers.
- Undo restores the config, but non-folder Masonry tabs do not get the removed entries back.
- Hide under covers files only, not folders or archive entries.

## Remaining work

**Phase 1: Verify**
- Compile and test stages after 11.
- Run clippy. Try Hide under, Undo and the toolbar menu in the running app.
- Manually test each layer on Linux, Windows and macOS.

**Phase 2: Data model**
- Stable header IDs; version field; extend the existing atomic save to all edits.
- Metadata tag rules (any/all) using `app/workspace/tag_index.rs`, re-evaluated when tags arrive.
- ~~Wildcard keywords; precompiled keyword matching.~~ Written in stage 4, unverified.
- ~~Structured reasons in place of strings, in layer order~~ (stage 8, unverified).

**Phase 3: Coverage** (spec section 11)
- Stages 5 and 6 cover part of this list, unverified. Archive entries: stage 11. Still open: sidebar queue thumbnails, search, slideshow, multi-selection, printing, contact sheets, tab restore.
- Check Home thumbnails and shortcuts, search, slideshow, previous/next, multi-selection, printing, contact sheets, queue, archives and tab restore.
- ~~Show why an explicitly opened file is excluded~~ (stage 7, unverified); keep it out of Home recents and don't reveal siblings.

**Phase 4: Masonry actions** (section 10)
- Extend Hide under to folders and archive entries; ~~multi-level~~ (stage 9, unverified) Undo shown right after hiding.

**Phase 5: Settings and manager** (sections 3, 6, 8, 15)
- Visibility & Exclusions tab: ~~persistent switches~~ (stage 12); header add, rename, recolor, remove; rule editors with file and folder pickers; confirmations.
- Manage Hidden Items: reasons, reveal, edit or remove rule, disable header, open folder, Always Show, unavailable paths.

**Phase 6: Quick controls** (section 9)
- Configurable keyboard shortcut and window; link to the manager; header switches in the popover already exist.

**Phase 7: Import and export** (section 14)
- Versioned JSON; merge and replace with warning; duplicate IDs; cross-platform path warnings.

**Phase 8: Performance and updating** (sections 12, 13)
- Watch markers and folders, refresh all open views, cache folder decisions, measure on a large library.

## Format of `visibility.json` today

See `visibility.example.json` in the repository root for keyword rules. Top-level switches: `dot_hidden`, `os_hidden`, `windows_system`, `hidden_files`, `nomedia`, `hide_nomedia_folders`, `exclusions_enabled`; plus `headers` and `always_show`.
