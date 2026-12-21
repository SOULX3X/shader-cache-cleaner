## Shader Cache Cleaner v1.3.0

This Windows x64 release introduces an interactive, non-blocking update experience.

- A compact bottom-right notification shows update checks without interrupting normal use.
- Confirm before downloading a new release, or dismiss the offer.
- See live download progress and cancel an in-progress download.
- After checksum verification, choose **Restart now** or **Restart later**. Deferred updates install when the application closes.
- Existing cache discovery, scanning, cleaning and shortcut management are preserved.

**Upgrading from v1.0.0:** Close the application and manually replace its EXE with the v1.3.0 executable. Automatic updates are available starting with v1.1.0.

**Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

Close games before cleaning. Clearing shader caches can temporarily cause stutter while shaders recompile.

Windows 11 desktop testing and automated safety tests passed during development. Windows 10 and additional hardware configurations have limited verification.
