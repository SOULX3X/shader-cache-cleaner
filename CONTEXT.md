# Shader Cache Cleaner handoff

This document describes the v1.6.0 baseline at commit `47150e5`. Use the source and the latest commit to confirm details if the repository has moved on. The [README](README.md) is the user guide, [RELEASE_NOTES.md](RELEASE_NOTES.md) supplies the next GitHub release body, and this file explains how the pieces fit together. The [v1.6.0 release](https://github.com/SOULX3X/shader-cache-cleaner/releases/tag/v1.6.0) was published after the Windows workflow passed.

## Start here

Shader Cache Cleaner is a portable Windows x64 desktop app built with Rust 2024, eframe, egui and the Glow renderer. It inventories shader caches, reports allocated disk space, and offers file-by-file confirmation before clearing eligible caches. It runs as the current user with no installer or elevation. The app checks GitHub for updates and can open the repository in the browser from Settings.

Keep changes scoped to the requested feature. Inspect `git status --short` and the current diff before editing. A request to build or test locally does not authorize a GitHub release. Preserve the cleanup authorization chain and use only isolated fixtures when testing deletion.

## Source map

| File | Responsibility |
| --- | --- |
| [src/main.rs](src/main.rs) | Starts the native eframe app with the system cache catalog, loaded preferences, icon, window size and test-compatible event loop. The release uses the Windows subsystem. |
| [src/app.rs](src/app.rs) | Application state and orchestration. Owns current settings, session selection, the measured inventory, dialogs, worker, update state and window chrome. Connects the scan and cleanup workers to the UI and persists settings. |
| [src/cache/mod.rs](src/cache/mod.rs) | Cache specs, providers, built-in roots, provider-specific filename rules and the cleanup allowlist. Resolves built-in roots using Windows known folders and supplies a separate catalog for tests. |
| [src/cache/steam.rs](src/cache/steam.rs) | Finds Steam libraries from the registry and conventional locations, reads bounded VDF/ACF metadata, and lists numeric per-game shader cache directories as scan-only. App manifests supply optional display names. |
| [src/scanner.rs](src/scanner.rs) | Validates and de-duplicates roots, walks eligible cache directories, counts allocation and logical file lengths, and records sorted file stamps for verified roots. Defines `Row`, `Scan`, cancellation and per-cache scan progress. |
| [src/safety.rs](src/safety.rs) | Windows path, identity and handle checks shared by discovery, scanning, configuration and cleanup. Includes directory pinning, metadata measurements, deletion authorization and handle-based disposal. |
| [src/cleaner.rs](src/cleaner.rs) | Consumes confirmed file snapshots. Handles companion files, cancellation, skip/failure accounting and recovered bytes. |
| [src/config.rs](src/config.rs) | Persists preferences, custom folder definitions and table order as bounded JSON in the chosen location. Handles old config files and migration from portable config to Local AppData. |
| [src/gpu.rs](src/gpu.rs) | Queries Windows SetupAPI for display adapter names and driver versions. The UI shows the first adapter and a dialog for the full list. |
| [src/logging.rs](src/logging.rs) | Formats times, counts and binary sizes. Stores bounded scan/cleanup logs and builds the cleanup report. A log keeps up to 200 lines plus an omitted count. |
| [src/shortcuts.rs](src/shortcuts.rs) | Uses Windows Shell/COM to inspect and manage the current user's Desktop and Start Menu shortcuts. A same-name link pointing elsewhere is preserved. |
| [src/updater.rs](src/updater.rs) | Checks for stable GitHub releases, downloads and verifies the executable after approval, and installs it with restart and rollback handling. |
| [src/window.rs](src/window.rs) | Installs the Win32 window subclass for the title bar, hit testing, resizing and system actions. Handles DPI and the DWM backdrop and falls back to native decorations when needed. |
| [src/ui/mod.rs](src/ui/mod.rs) | Composes the header, totals, adapter summary, cache table, scan footer and dialogs. Maintains the enabled states for scan and cleanup actions. |
| [src/ui/table.rs](src/ui/table.rs) | Draws virtualized rows, sorts display indices, restores saved order, displays per-row scan progress and routes actions back to the correct inventory row. |
| [src/ui/dialogs.rs](src/ui/dialogs.rs) | First-run storage choice, Settings, custom cache editor, file-by-file cleanup preview, reports, logs and adapter dialog. |
| [src/ui/theme.rs](src/ui/theme.rs) | System/light/dark palettes, Windows font loading and common text, button and card styles. |
| [src/ui/update_dialog.rs](src/ui/update_dialog.rs) | Presents update states as a compact, non-modal notification above the bottom-right controls. Existing dialogs take precedence. |
| [src/ui/github.rs](src/ui/github.rs) | Draws the MIT-licensed Octicons GitHub mark and opens this repository from the Settings header. |
| [src/tests.rs](src/tests.rs) | Filesystem safety and behavior tests using isolated temporary directories. |
| [src/desktop_fixture.rs](src/desktop_fixture.rs) | Opt-in, test-only desktop fixture with synthetic cache files, directories and protected cases. Suppresses real Steam discovery, settings writes, updater requests and shortcut changes. |

## Scan and UI data flow

1. `main` loads preferences and creates a `Catalog`. `App::new` starts the inventory worker. With startup measurement disabled, the worker lists validated roots without walking file contents for totals.
2. `Catalog::discover` combines built-in specs, Steam cache specs and user-defined custom specs. The worker sends a validated discovery preview before the full measurement pass on ordinary scans.
3. The preview preserves previous measurements when the path, kind and root identity match. A previously visible row may remain until the final inventory arrives. `App::visible_rows` supplies the preview to the table during scanning. `App::scan` remains the completed inventory for totals and cleanup.
4. `scanner::scan` walks each root once for measurement, using metadata and file handles to calculate allocation and logical length. It records `Progress::scanning_cache` for the active path and count of directory entries visited. The row bar is indeterminate because a recursive walk does not know its total in advance.
5. `App::poll` accepts completed results, reconciles the current session's selected paths with eligible rows, and refreshes the totals. When cleaning finishes, the worker performs a separately cancellable rescan, then reports space recovered and, if the scan completed without errors, remaining allocation.

Settings, sorting and folder browsing stay usable during an ordinary scan. A scan already in progress blocks a second scan, cache definition edits and cleanup. Cleaning keeps the table and Settings disabled. The folder-open action rechecks the root's current identity before launching Explorer.

### Sorting and persistence

The default is allocated size, largest first. The Sort menu also supports ascending size, name, file count, provider and discovery order. Numeric sorts place unmeasured rows after measured rows. Sorting operates on display indices. The scanner's row order and deletion snapshots stay intact.

`TableOrder` saves the sort choice and ordered path/source keys in the settings JSON after a completed measurement. At launch and while a scan is in progress, the table seeds its display from the previous order and appends new rows. A deliberate Sort change can reorder the display immediately. Once measurements are available, the table applies the selected sort to fresh results. Equal sort values preserve their relative order, except when the user chooses discovery order, which follows the inventory. The saved data covers display order only. File measurements, stamps and selection live in memory.

First-run storage choices are:

- **Local AppData**, saved at `%LOCALAPPDATA%\ShaderCacheCleaner\settings.json`.
- **Same folder as the EXE**, saved at `ShaderCacheCleaner.portable.json` beside the executable.

An existing portable file takes precedence over Local AppData. When switching from portable to Local AppData, write the new file successfully before removing the portable override. Settings reads and writes are capped at 1 MiB. Writes stage a same-directory temporary file, sync it and replace the destination. Invalid or unreadable settings are surfaced to the user with defaults. Custom cache paths are absolute and the list is capped at 256. Removing a custom entry removes the preference and leaves the folder and files in place. Legacy `remember` and `selected` settings are ignored. Each launch starts with an empty selection.

## Cleanup authorization

The cleanup chain is `Catalog::rule` → `scanner::scan` → `App::confirm` → file preview → `cleaner::clean` → `safety::authorize` → `Authorized::prepare` → `Target::erase`.

- Cleanup eligibility comes from the exact built-in path and kind in `Catalog::rule`. Only the verified Direct3D and NVIDIA roots qualify. AMD, Intel, Steam, candidate NVIDIA roots and all custom paths are scan-only. Registry values, environment variables, saved settings and table order cannot add trusted cleanup roots.
- The scanner rejects unsafe roots, prevents duplicate/overlapping inventories, limits traversal depth and skips protected subtrees and reparse points. A verified file also has to match its provider's path/name rules. A row is ready only with a root identity, matching rule and a nonempty scan snapshot.
- The preview renders the exact snapshot handed to the cleaner. Relative file paths are sorted for lookup. Cleanup uses that list rather than enumerating newly discovered files after confirmation.
- Windows directory handles pin the verified ancestry. Before deleting a file, the code checks its identity, timestamps and sizes against the scan stamp, verifies its final path and rejects protected, linked, changed, locked or read-only files as applicable. It requests file deletion through a verified handle and confirms the path is gone. Cleanup leaves the directory structure in place and bypasses the Recycle Bin.
- Known Direct3D databases and indexes, and NVIDIA data/index pairs, require exclusive checks on all available family members before deletion begins. Group checks prevent common partial deletions, while individual deletions can still fail. Cleanup is not transactional and has no undo.

For a change in cache coverage, inspect [README.md](README.md#cache-discovery-and-evidence) and the catalog tests first. Keep display and measurement changes separate from deletion permission.

## Update flow

`Updater::start` checks the official repository's latest stable release in a background thread. It compares the tag against `CARGO_PKG_VERSION` and offers only a newer stable version. Approval starts a separate download of the published checksum and EXE. The app uses WinHTTP with HTTPS and restricted redirect hosts, validates the expected asset names and URLs, bounds download sizes, and verifies the file size, executable magic and SHA-256. If GitHub supplies an asset digest, it must agree with the checksum.

The user can cancel the check or download and choose **Restart now** or **Restart later** after verification. Immediate restart waits for active work and unsaved settings to resolve. Deferred installation occurs on normal exit and remains available from Settings. Verified bytes are kept in memory until installation. The installer verifies the current EXE identity, uses an update lock and a staged file beside the current binary, keeps a backup of the old executable and attempts rollback on a replacement or launch failure. Keep the existing asset names because older versions expect them. Release executables are unsigned.

## Build and release files

| File | Responsibility |
| --- | --- |
| [Cargo.toml](Cargo.toml) | Canonical application version, dependencies, edition and build profiles. |
| [Cargo.lock](Cargo.lock) | Locked dependency graph and local package version. Keep it in sync with the manifest. |
| [.cargo/config.toml](.cargo/config.toml) | Enables the static MSVC C runtime for the Windows x64 target. |
| [build.bat](build.bat) | Runs formatting checks, Clippy with warnings treated as errors, locked tests and the locked release build. |
| [build.rs](build.rs) | Generates icon files in Cargo's output directory and embeds the manifest and Windows resource metadata. |
| [icon.rs](icon.rs) | Generates the app icon pixels and ICO resource used by the build. |
| [ShaderCacheCleaner.ico](ShaderCacheCleaner.ico) | Checked-in icon asset. The build generates its embedded resource from `icon.rs`. |
| [app.manifest](app.manifest) | Windows assembly version, as-invoker execution level, DPI awareness and long-path support. |
| [.github/workflows/windows.yml](.github/workflows/windows.yml) | Builds and tests Windows releases and publishes versioned GitHub assets after successful checks. |
| [.gitignore](.gitignore) | Excludes `target/`, portable settings files and temporary files. |
| [LICENSE](LICENSE) | MIT license and attribution for the GitHub mark. |
| [README.md](README.md) | User instructions, cache coverage, safety limits and release process. |
| [RELEASE_NOTES.md](RELEASE_NOTES.md) | Body for the release currently being prepared. Prior published notes remain on their GitHub release pages. |

### Build and test locally

Use the stable `x86_64-pc-windows-msvc` Rust toolchain, Visual Studio C++ Build Tools, and a Windows SDK with the resource compiler. Run from the repository root in PowerShell:

```powershell
cmd /c build.bat
```

The output is `target\release\shader-cache-cleaner.exe`. To run focused tests:

```powershell
cargo test --locked ui::table::tests
cargo test --locked config::tests
cargo test --locked updater::tests
```

At v1.6.0, the standard suite passed 44 tests with 3 ignored. It covers deletion safety, settings migration, startup order, progress, shortcut ownership, update consent and rollback. The ignored desktop fixture requires a Windows GUI and user interaction. Follow the [README's fixture procedure](README.md#build-and-test) and run it by exact name. The ignored live updater test uses the network. The ignored running-image fixture is driven by its parent replacement test. Running the entire ignored suite is unnecessary for routine verification. CI sets `TEMP` and `TMP` to the runner's canonical temp directory so path-safety tests avoid Windows short-name aliases.

### Publish only when requested

1. Update the requested version in `Cargo.toml`, the root package in `Cargo.lock` and `app.manifest` (`major.minor.patch.0`). Check the custom cache dialog's version text in `src/ui/dialogs.rs` and update the README and release notes.
2. Run `build.bat`, verify the embedded Windows product version, and inspect the exact diff. Commit the release changes and push them to `main` once publication is authorized.
3. The workflow triggers on pushes and pull requests touching `Cargo.toml` or `app.manifest`, or by manual dispatch. Publication requires a default-branch push and an unused version tag. A manual dispatch can test a build but does not publish. Let the workflow create the version tag and release at the tested commit.
4. Verify both workflow jobs, the new tag and the public EXE, portable ZIP and their SHA-256 files. Existing releases should remain immutable. Keep the unsigned-executable notice in the README and release notes.

## Keeping this handoff useful

Track `CONTEXT.md` if it stays repository-specific and safe for public readers. Use relative source links, keep the baseline and behavior current, and leave credentials, personal file paths, local logs and private notes out of it. Put private working notes in a separate ignored file.
