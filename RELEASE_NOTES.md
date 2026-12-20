## Shader Cache Cleaner v1.0.0

Initial public release for Windows x64.

- Portable executable with no installer required.
- Detects GPU shader caches and offers a file-by-file review before cleanup.
- Cleaning is limited to verified Direct3D and NVIDIA locations. Other providers, Steam and custom folders support scanning.
- System-aware dark and light themes, native Windows caption controls, cancellation and recovery reports.
- Each release includes SHA-256 checksums.

**Unsigned Windows executable:** Shader Cache Cleaner is distributed without an Authenticode signature. Microsoft Defender Antivirus may incorrectly flag the executable (false positive), and Defender SmartScreen or Smart App Control may warn or block it because of its publisher or reputation. A detection is not automatically a false positive. Download only from the official release, compare the published SHA-256 checksum, and submit suspected false positives to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).

Close games before cleaning. Clearing shader caches can temporarily cause stutter while shaders recompile.

Windows 11 desktop testing and automated safety tests passed during development. Windows 10 and additional hardware configurations have limited verification.
