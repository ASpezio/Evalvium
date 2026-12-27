# Your first local build
[Русский](quickstart.ru.md) · [Starter tasks](good-first-issues.md) · [All package formats](../desktop/packaging.md)

Build **one full edition** and try two synthetic spreadsheets. Start in the working copy's root. No AI key, Office installation or GitHub account is needed for these checks. Downloading toolchains and uncached dependencies requires a network connection. “Ten minutes” describes a walkthrough of a prepared environment, not a cold-build guarantee.


1. Install Rust/Cargo, Node.js and Python 3. Run `python3 tools/fixtures/contributor-demo/test_fixture.py` (Windows: `py -3`) and `node tools/test_edition_ui.js`. Look for `OK` and both standalone-edition reports. [Sample and expected values](../../tools/fixtures/contributor-demo/README.md).
2. Pick the native build below. The package script never publishes a release. The app expects the OS desktop runtime, not only a compiler.
3. Run the synthetic check at the end before opening a native app against a real profile.

**Linux (Debian/Ubuntu with WebKitGTK 4.1):**

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf
cargo install tauri-cli --version 2.13.1 --locked
PV_DEBUG_BUNDLE=1 bash tools/build-desktop.sh full native deb
dpkg-deb -f dist/linux/x86_64/debug/Evalvium-Full-linux-x86_64.deb Package Version Architecture
```

Use `aarch64` instead of `x86_64` in the output path on an ARM64 host. Use `dpkg-deb -c <package>` to inspect the launcher and help files without installing. Omit `PV_DEBUG_BUNDLE=1` for release mode. The desktop needs a graphical session and session D-Bus. Protected profiles also need libsecret-tools and an unlocked Secret Service provider. If pkg-config cannot find webkit2gtk-4.1, install the 4.1 **development** package.

**macOS 12+ (Apple Silicon / Intel):** install Xcode Command Line Tools, Rust and Node.js. Then:

```sh
xcode-select -p
cargo install tauri-cli --version 2.13.1 --locked
bash tools/build-desktop.sh full native dmg
```

The .app remains in Cargo's bundle directory. The .dmg is copied to `dist/macos/<arch>/release/`. For a dual-architecture build, run `rustup target add aarch64-apple-darwin x86_64-apple-darwin` and replace `native` with `universal`. This is a local ad-hoc build, not a Developer ID signed/notarized distribution.

**Windows 11 x64:** install Visual Studio C++ Build Tools, the Windows SDK, Rust MSVC, Node.js and WebView2 Runtime. Use a Developer PowerShell:

```powershell
cargo build --locked --manifest-path src-tauri/Cargo.toml
Get-Item .\src-tauri\target\debug\Evalvium.exe
```

For all three NSIS installers, install NSIS 3 and run `powershell -NoProfile -File .\tools\make_setup.ps1 -NoPause`. Look in `dist` for the Full, Checking and Journal installers. If link.exe is missing, verify the MSVC components and use a Developer PowerShell. A custom `CARGO_TARGET_DIR` changes the binary location.

**Run the file checks** with a clean temporary profile:

```sh
export EVALVIUM_DATA="$(mktemp -d)"
cargo run --locked --manifest-path tools/devserver/Cargo.toml -- check tools/fixtures/contributor-demo/sample/assignment tools/fixtures/contributor-demo/sample/submissions
```

In PowerShell use `$env:EVALVIUM_DATA = Join-Path $env:TEMP ("evalvium-demo-" + [guid]::NewGuid())` instead of the export. Expect **ПР1** and two submissions: **Студент 01/ПР1.xlsx**, **Студент 02/ПР1.xlsx**. This verifies import, not a model grade. To explore the GUI in a browser using that same temporary profile, run `cargo run --locked --manifest-path tools/devserver/Cargo.toml -- serve 8790 ui` and open the local address it prints.

### Local regression suite

After building the devserver and installing Playwright, run `bash tools/check-local-features.sh` on Linux/macOS. Scenarios use temporary synthetic profiles; no real student data, LMS accounts, or models are used. Port 11434 must be free for the semantic comparison test, which starts its own local Ollama mock and fails if the port is occupied. Do not run that test against an active Ollama instance.
