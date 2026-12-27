# Native desktop builds and release packages

**Migration from earlier releases:** version 2.6.4 is the bridge under the previous package names. Evalvium 3.0.0 uses the crate `evalvium`, binary `Evalvium` and Evalvium installation artifacts. The internal bundle identifier `com.spezio.proverka` remains compatible for update paths, single-instance routing and existing profiles. New transfer packages use `.evalvium`; legacy `.proverka` packages can still be imported. A fresh profile uses `%APPDATA%/evalvium` on Windows, `$XDG_CONFIG_HOME/evalvium` or `~/.config/evalvium` on Linux, and `~/Library/Application Support/evalvium` on macOS. Existing real legacy profiles can be reused; do not move them manually.


[Managed Windows deployment, MSI, portable ZIP and machine policy](../enterprise/deployment.md).

The release workflow packages all three editions: Windows x64, Linux x86-64 DEB and AppImage (Ubuntu 24.04 based), and macOS Intel/Apple Silicon DMG. The macOS artifacts use ad-hoc signing and are not notarized. Successful packaging is not a substitute for installing and running the artifacts on target systems. No local build command here pushes, tags or publishes the project. Build each platform on its own OS. Node.js is used to assemble the frontend for each standalone edition; npm dependencies are not needed by the app. Use a stable Rust toolchain compatible with Cargo.lock, Node.js, and Tauri CLI v2 (`cargo install tauri-cli --version '^2' --locked` or the official `tauri` CLI on PATH). Use the Evalvium display name, keep the compatible internal bundle identifier. The three editions are alternatives for the same profile: quit before switching editions; do not copy a live SQLite database.

| Host | Local build | Result |
| --- | --- | --- |
| Windows x64 | Existing `Сделать установщик.bat` / `tools/make_setup.ps1` | Existing full, checking and journal EXE / NSIS installers |
| macOS 12+ with Xcode command line tools | `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, then `bash tools/build-desktop.sh all universal` | Universal .app + .dmg for Intel and Apple Silicon |
| macOS on Intel or Apple Silicon | `bash tools/build-desktop.sh full native` | Native .app + .dmg; specify `x86_64` or `aarch64` for one slice |
| Debian / Ubuntu desktop with WebKitGTK 4.1 | `bash tools/build-desktop.sh all native deb` | Debian packages, one per edition |
| Linux AppImage build host | `bash tools/build-desktop.sh all native appimage` | AppImages. Build on a suitably old supported distribution; verify on each target distro. |

Build prerequisites on Debian/Ubuntu: C/C++ toolchain, pkg-config, libwebkit2gtk-4.1-dev, libayatana-appindicator3-dev, librsvg2-dev, libxdo-dev, libssl-dev, patchelf and the platform's usual Tauri v2 bundling tools. The desktop needs a session D-Bus. Install Secret Service (GNOME Keyring or compatible provider) and libsecret-tools for protected profiles. Runtime microphone support also depends on the system audio devices and WebKit multimedia codecs. No camera, screen capture, blanket file access or automatic trust of external web pages is required. Separate resource files contain both onboard help languages; choosing English does not change students' document contents.

The script accepts `full|checking|journal|all`. To produce a smaller engineering test build set `PV_DEBUG_BUNDLE=1`. Files copied to `dist/<platform>/<arch>/<profile>/` are named `Evalvium-<Full|Checking|Journal>-<platform>-<arch>.<deb|AppImage|dmg>`. macOS .app is also kept in Cargo's native bundle directory. The script refuses overlapping packaging runs using the same target directory. Do not copy different named bundles under an updater's expected filename or mislabel one CPU architecture as another.

For public distribution, use the owner's Apple Developer ID signing/notarization process and verify Gatekeeper on clean machines. An unsigned local build is not a notarized release. Windows Authenticode / Linux publication policy remains separate. Do not disable Gatekeeper or browser capture protections as a substitute for testing.

## Native qualification before release

1. On Intel Mac and Apple Silicon: verify architecture with `lipo -archs`, verify the signature/ticket on the actual distribution artifact, install from DMG, launch from Finder, switch RU/EN, restart, detach/reattach chat, verify Command-C/V/Z and Dock reopening.
2. On Debian/Ubuntu and an AppImage host: open the installed launcher in a normal desktop session, verify file open/save dialogs and drag-and-drop, launch with and without a StatusNotifierWatcher (no invisible window), check the second launch focuses the first. Verify separately on Wayland and X11.
3. With a disposable profile only: import synthetic documents, open journal, edit a grade, restart, verify SQLite/JSON persistence; check that a protected profile refuses access without an unlocked credential store. Test the edition boundaries (journal build has no grading/chat).
4. With a test microphone: decline native consent (no stream), grant for an explicit foreground action, lose focus/close/detach the chat, ensure audio stops. Test external transcription only with explicit consent and a controlled endpoint. Verify the default main window cannot record.
5. Native PowerPoint automation and the isolated Windows subject-runtime installer are not equivalent to Unix tools. Check the user-visible fallback instead of claiming native parity for these Windows-only integrations. Do not test by executing untrusted submissions.
