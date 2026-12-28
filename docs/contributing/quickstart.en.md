# Your first local build
[Русский](quickstart.ru.md) · [Starter tasks](good-first-issues.md) · [Windows packages](../desktop/packaging.md)

Build **one full edition** and try two synthetic spreadsheets. Start in the working copy's root. No AI key, Office installation or GitHub account is needed for these checks. Downloading toolchains and uncached dependencies requires a network connection. “Ten minutes” describes a walkthrough of a prepared environment, not a cold-build guarantee.


**Container option:** use *Dev Containers: Reopen in Container*, or run `docker build -t evalvium-dev -f .devcontainer/Dockerfile .devcontainer`, followed from Bash by `docker run --rm -it -v "$PWD:/workspaces/Evalvium" evalvium-dev bash tools/ci/devcheck.sh`. No privileged mode, exposed port, signing key or teacher profile is needed. This is a Linux development environment, not a Linux desktop edition or a substitute for testing the Windows app.

1. Install Rust/Cargo, Node.js and Python 3. Run `python3 tools/fixtures/contributor-demo/test_fixture.py` (Windows: `py -3`) and `node tools/test_edition_ui.js`. Look for `OK` and both standalone-edition reports. [Sample and expected values](../../tools/fixtures/contributor-demo/README.md).
2. Use a Windows x64 host to build the desktop app. The package script never publishes a release. The app expects the OS desktop runtime, not only a compiler.
3. Run the synthetic check at the end before opening a native app against a real profile.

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

After building the devserver and installing Playwright, run `bash tools/check-local-features.sh` in the Linux development environment. Scenarios use temporary synthetic profiles; no real student data, LMS accounts, or models are used. Port 11434 must be free for the semantic comparison test, which starts its own local Ollama mock and fails if the port is occupied. Do not run that test against an active Ollama instance.
