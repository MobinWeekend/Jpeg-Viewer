# Automatic External Theme Reload

Automatic reload is an optional convenience for themes selected from external files. It is disabled by default and is configured in **Settings → Look → External themes → Theme files**.

## Behavior

- Only the selected external `theme.toml` files for the Light and Dark theme slots are watched.
- Duplicate Light/Dark paths are collapsed into one watcher.
- Bundled themes use embedded TOML and are not watched.
- No timer polls file contents or modification times. Worker threads wait on operating-system directory/file notifications. A bounded 100 ms wait is used only so a worker can observe its shutdown flag and exit cleanly.
- Notifications are coalesced with a 350 ms quiet period to handle editor save bursts and atomic-replacement saves.
- A baseline file signature is sampled once when a watcher starts; subsequent metadata checks happen only after native notifications. TOML and asset IO, validation, variant resolution, and egui application are performed on the UI thread after receiving the event.
- Referenced assets are part of the theme definition's loaded asset snapshot. Editing an asset without changing `theme.toml` requires **Reload selected**; automatic asset-only watching is not implemented.

## Native backends

| Platform | Notification mechanism | Watched objects |
|---|---|---|
| Linux | `inotify` plus `poll` | Theme directory, filtering events to the exact `theme.toml` filename; handles close-write and atomic move/create events. |
| Windows | `FindFirstChangeNotificationW` and `WaitForSingleObject` | Theme directory; after a notification, the selected file signature is compared so unrelated sibling changes are ignored. |
| macOS | `kqueue` / `EVFILT_VNODE` | Both the selected theme file and its parent directory. File vnode events catch in-place writes; directory events and file-vnode rename/delete events handle atomic replacement and re-register the new file vnode. |

Unsupported operating systems report a watcher setup error. They do not silently poll.

## Transactional reload

Reload is a prepare/apply/commit sequence:

1. Read and parse the replacement TOML with the normal loader.
2. Validate its schema and referenced assets.
3. Resolve both selected Light and Dark variants into a temporary candidate selection.
4. If the file supplies the currently active variant, apply the candidate to egui.
5. Commit the new definition and selection to the registry only after application succeeds.

A parse, schema, asset, variant, or adapter failure leaves the prior registry definition and active appearance in place. A stale prepared reload is rejected if the registry generation changed before commit. Manual **Reload selected** uses the same transaction.

## Lifecycle and failure handling

- Watcher workers are owned by `ViewerApp`; disabling the option or changing selected themes stops and joins the old workers.
- Native waits have bounded timeouts to make shutdown responsive.
- Worker failures are delivered to the UI as status messages. The watcher is not silently described as active after a backend error; a later selection refresh or manual reload can restart a stopped worker.
- Invalid edits are reported and are not applied. The next filesystem event can trigger another attempt.
- A deleted/recreated or renamed containing directory can invalidate a watcher; the UI reports that the watcher stopped. Re-selecting the theme or toggling the setting rebuilds the watcher.

## Limits

- The 350 ms debounce interval is currently fixed, not a user setting.
- A very slow or streaming writer can still produce a parse/validation failure. The old theme remains active; another change event is needed to retry.
- Windows compares ordinary file metadata after a directory notification. A rewrite that preserves every tracked metadata field exactly may not be detected.
- Only `theme.toml` is watched, not all referenced assets.
- Native backend behavior still requires build and runtime testing on each target OS.
