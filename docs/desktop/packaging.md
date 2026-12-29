# Windows desktop builds and release packages

Starting with 3.0.0, Evalvium ships only for **Windows 10 and 11, x64, with WebView2 Runtime**. There are no macOS or Linux desktop packages or update channels. A Linux devcontainer or headless CI runner can test shared logic without being a supported desktop target.

| Edition | Standalone application | Installer (NSIS) |
|---|---|---|
| Full | `Evalvium.exe` | `Evalvium-Setup.exe` |
| Checking | `Evalvium-Checking.exe` | `Evalvium-Checking-Setup.exe` |
| Journal | `Evalvium-Journal.exe` | `Evalvium-Journal-Setup.exe` |

**Build locally.** On a Windows x64 build host, install Rust MSVC, Visual Studio C++ Build Tools, the Windows SDK, Node.js and NSIS 3. From the repository root run `Сделать установщик.bat` or `powershell -NoProfile -File .\tools\make_setup.ps1 -NoPause`. Check the edition-specific files in `dist`. Local commands do not publish a release. See the [build walkthrough](../contributing/quickstart.en.md). An end-user does not need these build tools.

**Migration.** Version 2.6.4 is the bridge from the older Windows installation. The existing internal bundle identifier is retained for update compatibility and single-instance routing. A new default Windows profile uses `%APPDATA%\evalvium`; existing profiles can be reused. New transfer archives use `.evalvium`, and legacy `.proverka` files can still be imported. Close Evalvium before switching editions; use a profile backup instead of copying a live database. [Managed deployment, locally built MSI and portable ZIP](../enterprise/deployment.md) are separate from the six public EXE files.

## Release qualification

The public release requires the three matching pairs above, not a Linux or macOS build. Check the version, edition, exact file names and SHA-256 digests on the uploaded draft; never substitute a renamed application for another edition. After creating a draft, the publisher rechecks an empty release listing up to four times (15 seconds of backoff in total). If the draft still is not visible, rerun only the failed publication job; do not delete the draft or rebuild the packages. Conflicting drafts and API errors stop publication without retry. Existing published versions are not overwritten. Source archives provided automatically by GitHub are not application packages.

Only independently verified standalone EXEs from an attested, merged owner PR with the same source tree can be reused. Rebuild the NSIS installers on the release branch; a cache hit is not release evidence.

Run `tools/installer_picker_smoke.ps1 -Nsis <makensis.exe>` on native Windows to verify the shared folder chooser, its cancellation, Unicode path selection and edit-field update on a private desktop without installing the application. This fixture does not replace full setup qualification.

Use a disposable Windows profile to verify setup, first and second launch, the chosen language, edition boundaries, import and restart. Test gradebook persistence, the updater, actual Office integration and any managed deployment on Windows. Do not equate headless checks or cross-compilation with testing a native installation. Do not call a release Authenticode-signed without verifying the actual files.

## Isolated PDF backend

The release pipeline verifies the PDFium 8216 Windows DLL from pypdfium2 5.16.1 and its notices before embedding it in each edition. Journal needs the component for importing PDF course syllabi. No runtime download is required. Verify the isolated PDF worker in the finished editions; neither the manual viewer nor browser-extracted text substitutes for grading evidence when the worker is unavailable. See the [native PDF qualification notes](../../tools/NATIVE-PDFIUM-CANDIDATE.md).
