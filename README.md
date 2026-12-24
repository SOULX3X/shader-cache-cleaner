# Shader Cache Cleaner

**v1.6.0 · Windows 10 and 11 · x86-64 · Portable · MIT License**

A portable Rust and egui utility for inspecting and clearing local GPU shader caches. The executable runs as the current user, contacts GitHub for update checks, collects no telemetry and installs no service. Its OpenGL renderer requires a working graphics driver.

[![Windows CI](https://github.com/SOULX3X/shader-cache-cleaner/actions/workflows/windows.yml/badge.svg)](https://github.com/SOULX3X/shader-cache-cleaner/actions/workflows/windows.yml)
[![Latest release](https://img.shields.io/github/v/release/SOULX3X/shader-cache-cleaner)](https://github.com/SOULX3X/shader-cache-cleaner/releases/latest)

## Download

Download the EXE or portable ZIP from [GitHub Releases](https://github.com/SOULX3X/shader-cache-cleaner/releases/latest). Extract the ZIP if applicable and launch the executable. A standard Windows user account is sufficient.

Upgrading from v1.0.0? Close the application and replace its EXE with the latest version manually. Starting with v1.1.0, the application can automatically download and install subsequent releases.

> **Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

## AI-assisted development

This project was developed with assistance from generative AI tools for planning, implementation, documentation and review. The code was then inspected, tested and refined by the maintainer. Shader Cache Cleaner does not call an AI service at runtime, send data to an AI provider, or include an AI model in the distributed executable.
## Features

- Direct3D and NVIDIA cache cleanup with an explicit file preview.
- Scan-only AMD, Intel, Steam and custom cache discovery.
- GPU and driver information, allocated disk size and actual recovery totals.
- Cache table defaults to largest-first size sorting, with a Sort menu for size, name, file count, provider or discovery order. The last completed order carries over when you reopen the app.
- Background scanning with per-row progress, cancellation, and error logs.
- First-run choice between Local AppData and portable settings beside the EXE.
- Windows-native caption controls and system-aware light and dark themes.
- Optional Desktop and Start Menu shortcuts, GitHub update confirmation, download progress and restart choices in a non-blocking corner notification.

## Use

1. Run `shader-cache-cleaner.exe`. Use **Scan** to refresh the inventory. While a scan runs, Settings and table browsing remain available. The active row shows a progress bar and the number of directory entries visited. The last completed row order and sort choice are saved with settings, so reopening the app keeps that order until fresh results are available. Cleanup waits until the scan finishes. With automatic scanning off, startup lists available folders without measuring them.
2. Check each row's provider, size and path. Caches are sorted by allocated size, largest first, by default. Use **Sort** to change the display order. Unmeasured caches appear after measured caches when sorting by size or file count. Hover over a shortened path for its full location. Click the folder icon to open it. Click the GPU line to see all present display adapters and driver versions reported by Windows SetupAPI.
3. Close games and applications using the selected caches. Every launch starts with no caches selected. Select individual entries, use **Select All**, or choose **Clean** on one row. **Clean All** and **Select All** include verified Direct3D and NVIDIA rows only. All other folders are scan only.
4. Review the file list and folder paths in the confirmation dialog. Hover over long paths for the full location. **Clean now** permanently removes eligible files, bypassing the Recycle Bin. Recompiling shaders may cause temporary stutter. Clearing caches routinely can be counterproductive.
5. **Cancel** stops further work between entries. Completed deletions remain in effect. Cleanup starts a separate inventory that can also be cancelled. **Results** reopens the last report. Expand the error log for details. Copied reports may contain private paths.

**Cache on disk** uses file allocation reported by Windows. Hover over a size to see logical length. Remaining size is the total detected allocation, including scan-only rows, across the new inventory. An incomplete rescan is marked as such. A compressed file may have a much larger logical length. The session counter includes allocation only when deletion was confirmed. Free space measured elsewhere can differ due to filesystem metadata, snapshots, and concurrent writes.

## Custom caches

Choose **Add Custom Cache**, enter a display name and use **Browse** to select a dedicated shader cache subfolder. The pencil opens the editor. **Remove entry** only changes the list. Custom entries are always scan only in this version.

Use a fixed local drive and a sufficiently deep folder ending in Cache or Caches, or named Shader, Shaders, Pipelines or ShaderData. Generic Cache folders have a stricter depth check. System, profile, save, Steam installation and other sensitive locations are restricted. The app recognizes common shader formats and hash names. Unknown files and protected subtrees are retained and logged. Custom binary files need a hash-like name or a shader, pipeline or cache marker. A filename cannot establish ownership or purpose. Only register folders you know contain disposable cache data.

## Cache discovery and evidence

The paths below use familiar Windows shorthand. The cleaner resolves its driver roots using [Windows known folders](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath). Editing environment variables, Steam manifests or the JSON settings cannot add a deletion root. Missing built-in paths are omitted. No GPU vendor or driver version implies that any particular directory exists. The application never creates a missing cache.

| Provider | Candidate folders | Evidence |
| --- | --- | --- |
| Microsoft | `%LOCALAPPDATA%\D3DSCache` | [Unity Windows troubleshooting](https://docs.unity.com/en-us/engine/6000.0/manual/platform-specific/windows/develop/troubleshoot-gpu-crash) and local DirectX cache files |
| NVIDIA | `%LOCALAPPDATA%\NVIDIA\DXCache`, `%LOCALAPPDATA%\NVIDIA\GLCache` | [UNIGINE driver PSO cache](https://developer.unigine.com/en/docs/future/editor2/shaders_precompile/) and local .nvph, .bin and .toc files |
| NVIDIA | `%USERPROFILE%\AppData\LocalLow\NVIDIA\DXCache` | Observed locally with .nvph entries and listed by [Kudu](https://usekudu.com/cleaners/nvidia) |
| NVIDIA | `%USERPROFILE%\AppData\LocalLow\NVIDIA\PerDriverVersion\DXCache`, `%PROGRAMDATA%\NVIDIA Corporation\NV_Cache` | [Kudu cache catalog](https://usekudu.com/cleaners/nvidia) lists these driver-dependent paths |
| NVIDIA | `%LOCALAPPDATA%\NVIDIA\VkCache`, `%USERPROFILE%\AppData\LocalLow\NVIDIA\PerDriverVersion\GLCache` | No authoritative confirmation or local example during development. These exact paths are scan only. Vulkan may use GLCache. |
| AMD | `%LOCALAPPDATA%\AMD\` followed by DxCache, DxcCache, GLCache or VkCache | [Unity driver shader cache table](https://docs.unity.com/en-us/engine/6000.0/manual/platform-specific/windows/develop/troubleshoot-gpu-crash) |
| Intel | `%LOCALAPPDATA%\Intel\ShaderCache`, `%USERPROFILE%\AppData\LocalLow\Intel\ShaderCache` | [Unity](https://docs.unity.com/en-us/engine/6000.0/manual/platform-specific/windows/develop/troubleshoot-gpu-crash), [UNIGINE](https://developer.unigine.com/en/docs/future/editor2/shaders_precompile/) and local LocalLow hash files |
| Steam | `<library>\steamapps\shadercache\<numeric AppID>` | [Intel support for per-game Steam caches](https://community.intel.com/t/shader-cache/143496/1) and [Valve discussion](https://github.com/ValveSoftware/Proton/issues/8926) |

Steam discovery uses the current-user and machine registry plus conventional install locations. It parses bounded UTF-8 metadata from steamapps or config libraryfolders.vdf, handles legacy and current keys, and reads appmanifest files for names. Unnamed entries use their AppID. Steam games have separate scan-only rows. Game install directories, workshop downloads and saves are outside Steam cache discovery.

## Safety and limitations

Only D3DSCache and the five verified NVIDIA roots listed above accept deletion. The cleaner checks the exact catalog path and provider again at cleanup time. NVIDIA filenames must use recognized hexadecimal stems and cache extensions. Direct3D database and index files must use recognized GUID-shaped stems. Subfolders must have recognized hexadecimal names. This conservative policy may leave unfamiliar driver formats in place. Always review the preview before confirming. A file that mimics a legitimate cache entry cannot be distinguished by name alone.

The original dashboard order is retained. The custom title bar uses a native Windows subclass, [non-client hit testing for Snap Layouts](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-snap-layout-menu) and a [DWM system backdrop](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type) when available. Older systems retain an opaque surface. The frame falls back to system decorations if subclass installation fails.

- The scanner records metadata and retains a sorted file list only for eligible roots. It never reads shader contents. Inventory and cleanup run on a worker. Memory scales with the number of files, not the amount of shader data.
- The path policy rejects drive roots, relative paths, UNC and device syntax, streams, ambiguous components and traversal. Directory handles stay open without delete sharing while a subtree is in use. Normalized handle paths and file identities are checked again before deletion.
- Reparse points, junctions, symbolic links, hard-linked files, offline files and system files are excluded. Duplicate and overlapping roots are counted once. Directory depth is bounded. Only files are removed. The entire folder structure remains.
- A new, changed, locked, read-only or inaccessible file is preserved. For recognized DirectX databases and NVIDIA data/index pairs, all present group members must pass exclusive checks before the first deletion. Deletions are individually verified, not transactional. There is no rollback or protection against every possible concurrent modification.
- The log retains the first 200 events plus an omitted count. Read failures or missing custom entries can leave a partial inventory. Rescan after closing applications. The cleaner never closes processes, changes permissions or requests elevation.
- Implementation references include Microsoft's [file disposition](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_disposition_info), [standard allocation](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_standard_info) and [compression information](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_compression_info) APIs.

## Settings

On first startup, choose **Local AppData (recommended)** to keep preferences and custom cache entries in `%LOCALAPPDATA%\ShaderCacheCleaner\settings.json`, or **Same folder as the EXE (portable)** to save them in `ShaderCacheCleaner.portable.json` beside the executable. The portable folder must be writable. Existing settings keep their location, with the beside-EXE file taking precedence if both exist. To switch, choose a location under **Settings storage** and save. Custom cache paths are absolute and may need editing on a new PC.

System, Light and Dark modes are available. Startup scanning can be disabled. The settings file saves the sort choice and last completed row order. Cache selections are kept only for the current session. The confirmation setting adds a second check while retaining the mandatory path review. Reset restores default preferences and keeps custom entries and the storage location.

Use **Create desktop shortcut** and **Create Start Menu shortcut** to create or remove shortcuts for the current executable. These changes apply immediately.

Click the **GitHub** icon in the Settings header to open the [official repository](https://github.com/SOULX3X/shader-cache-cleaner) in your browser.

**Check for updates on launch** is enabled by default and can be disabled in Settings. A compact corner notification shows that the application is checking GitHub while you continue working, and automatically closes if the application is up to date. **Check for updates** also starts a manual check. If a newer stable release is available, confirm the update to download it with a progress bar and verify its published SHA-256 checksum. Choose **Restart now** to apply the update once the application is idle and unsaved Settings changes are resolved, or **Restart later** to apply it when the application closes. A deferred download remains available through **Restart to update** in Settings. The updater replaces the executable at its current location and retains the previous executable alongside it as a recovery backup. The executable directory must be writable for updates.

## Build and test

Install stable Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ build tools and a Windows SDK including the resource compiler. Run `build.bat` from a Windows checkout. The equivalent checks are below.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
cargo build --release --locked
```

The release executable is `target\release\shader-cache-cleaner.exe`. The static MSVC runtime, size optimization, LTO, stripping and one code generation unit are configured in this repository. The icon and as-invoker, per-monitor DPI manifest are embedded at build time. The executable needs no adjacent runtime or asset files.

Automated deletion tests create temporary fixtures only. Use `cargo test -- --nocapture` to see whether Windows denied symbolic-link creation. The separate junction and hard-link tests run without enabling Developer Mode. Do not test cleanup against real user caches.

For the isolated interactive test run `cargo test --locked desktop_fixture::desktop_cleanup -- --ignored --exact --nocapture`. Only the test executable contains this fixture. It creates a new temporary directory, suppresses real Steam discovery and user preference writes, and supplies simulated known folders to the same scan and cleanup implementation. Review the simulated NVIDIA DirectX row, cancel once, then confirm that row only. Closing the test window checks that the two writable dummy files were removed and all protected and unselected data survived.

## Versioning and automated releases

Cargo.toml is the canonical application version. Update its version, Cargo.lock, app.manifest and RELEASE_NOTES.md together for the next semantic version (for example 1.6.1). Run cargo check to refresh Cargo.lock, then run build.bat and commit the changes.

GitHub Actions runs formatting, linting, tests and builds only when `Cargo.toml` or `app.manifest` changes (or when manually dispatched). A push to the default branch publishes a release only when the Cargo version has no matching release tag. Unpublished versions can be retried by pushing a fix. The release job creates the matching version tag at the tested commit, uploads the executable, ZIP and SHA-256 checksums, and preserves existing releases. Ordinary changes at the same version never create or replace a published release. Tags and workflow-dispatch builds alone do not publish releases.

## License

MIT. See [LICENSE](LICENSE).

The GitHub mark is from [Octicons](https://github.com/primer/octicons), licensed under MIT.

