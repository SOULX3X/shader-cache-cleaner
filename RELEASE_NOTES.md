## Shader Cache Cleaner v1.6.0

This Windows x64 release keeps the cache table usable during scans and remembers its order across launches.

- Every launch starts with no selected caches. Legacy saved selections are ignored.
- First startup offers **Local AppData (recommended)** or **Same folder as the EXE (portable)**. You can switch under **Settings storage**. Existing installations keep their current location.
- Open Settings, sort the table, and browse available cache folders during a scan. The active row shows an animated progress bar and an entry count.
- The app restores the last completed row order and sort choice on startup. Newly discovered rows append during the scan, and refreshed results are sorted once the scan finishes.

**Upgrading from v1.0.0:** Close the application and manually replace its EXE with the newer executable. Automatic updates are available starting with v1.1.0.

**Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

Close games before cleaning. Clearing shader caches can temporarily cause stutter while shaders recompile.

Windows 11 desktop testing and automated safety tests passed during development. Windows 10 and additional hardware configurations have limited verification.
