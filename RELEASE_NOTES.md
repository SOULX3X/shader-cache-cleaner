## Shader Cache Cleaner v1.1.0

This Windows x64 release adds shortcut management and automatic updates.

- Create or remove Desktop and Start Menu shortcuts directly from Settings.
- Check for updates automatically on launch, or manually from Settings.
- Download newer stable GitHub releases, verify SHA-256 checksums, replace the executable in its current location, and restart when idle.
- Keep the previous executable as a recovery backup after an update.
- Existing cache discovery, scanning and cleaning functionality is preserved.

**Upgrading from v1.0.0:** Close the application and manually replace its EXE with the v1.1.0 executable. Automatic updates are available starting with v1.1.0.

**Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

Close games before cleaning. Clearing shader caches can temporarily cause stutter while shaders recompile.

Windows 11 desktop testing and automated safety tests passed during development. Windows 10 and additional hardware configurations have limited verification.
