## Shader Cache Cleaner v1.5.0

This Windows x64 release adds customizable cache table sorting.

- Cache rows are sorted by allocated size, largest first, by default.
- Use the **Sort** menu to choose size, name, file count, provider or discovery order.
- Unmeasured caches appear after measured caches when sorting by size or file count.
- Sorting changes the display order while preserving selection, scan snapshots and cleanup behavior.

**Upgrading from v1.0.0:** Close the application and manually replace its EXE with the v1.5.0 executable. Automatic updates are available starting with v1.1.0.

**Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

Close games before cleaning. Clearing shader caches can temporarily cause stutter while shaders recompile.

Windows 11 desktop testing and automated safety tests passed during development. Windows 10 and additional hardware configurations have limited verification.
