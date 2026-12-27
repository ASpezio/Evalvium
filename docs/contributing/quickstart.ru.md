# Первая локальная сборка
[English](quickstart.en.md) · [Небольшие задачи](good-first-issues.md) · [Все форматы пакетов](../desktop/packaging.md)

**Цель:** собрать одну полную редакцию, найти результат и проверить его на искусственных данных. Все команды начинаются в корне рабочей копии. Ключ ИИ, Office и доступ к GitHub для самой проверки не нужны. Установка инструментов и первая загрузка зависимостей требуют сети. Ориентир «10 минут» относится к знакомству с готовой средой, а не к холодной компиляции Rust.


## 1. Проверьте копию

Установите Rust с Cargo, Node.js и Python 3 (на Windows вместо `python3` используйте `py -3`). Если сначала нужна только воспроизводимая проверка данных:

```sh
python3 tools/fixtures/contributor-demo/test_fixture.py
node tools/test_edition_ui.js
```

Первая команда должна показать `OK`; вторая выводит сведения о проверяемых редакциях. [Готовый пример](../../tools/fixtures/contributor-demo/README.md): один DOCX и два XLSX. В обеих ячейках видно **12**, но лишь у одного студента это результат формулы.

## 2. Соберите на своей ОС

**Linux (Debian/Ubuntu, WebKitGTK 4.1).** Установите штатные пакеты разработки и CLI. Пример для систем, в репозитории которых доступен WebKitGTK 4.1:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf
cargo install tauri-cli --version 2.13.1 --locked
PV_DEBUG_BUNDLE=1 bash tools/build-desktop.sh full native deb
```

Результат для x86-64: `dist/linux/x86_64/debug/Evalvium-Full-linux-x86_64.deb`. Посмотрите содержимое без установки:

```sh
dpkg-deb -f dist/linux/x86_64/debug/Evalvium-Full-linux-x86_64.deb Package Version Architecture
dpkg-deb -c dist/linux/x86_64/debug/Evalvium-Full-linux-x86_64.deb
```

В первой команде укажите один файл, если в папке несколько редакций. Для обычной release-сборки опустите `PV_DEBUG_BUNDLE=1`. Для запуска нужны графическая сессия и пользовательская шина D-Bus; для защищённого профиля нужны libsecret-tools и разблокированное системное хранилище секретов.

**macOS 12+ (Apple Silicon или Intel).** Установите Xcode Command Line Tools, Rust, Node.js и Tauri CLI. Затем:

```sh
xcode-select -p
cargo install tauri-cli --version 2.13.1 --locked
bash tools/build-desktop.sh full native dmg
```

Получите .app в каталоге bundle и образ `dist/macos/<архитектура>/release/*.dmg`. Если нужны **обе** архитектуры: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, затем замените `native` на `universal`. Это локальная сборка: подпись Developer ID и нотариализация для распространения не выполняются.

**Windows 11 x64.** Нужны Visual Studio Build Tools с компонентами «Разработка классических приложений на C++» и Windows SDK, Rust MSVC, Node.js и WebView2 Runtime. В Developer PowerShell:

```powershell
cargo build --locked --manifest-path src-tauri/Cargo.toml
Get-Item .\src-tauri\target\debug\Evalvium.exe
```

Для трёх установщиков установите NSIS 3, затем выполните `powershell -NoProfile -File .\tools\make_setup.ps1 -NoPause`. Ищите `Evalvium-Setup.exe`, `Evalvium-Checking-Setup.exe` и `Evalvium-Journal-Setup.exe` в `dist`. Эти команды не создают релиз.

## 3. Проверьте результат без настоящего журнала

Для проверки обработчика файлов используйте стенд и отдельный временный профиль (не запускайте новую программу поверх рабочего журнала):

```sh
export EVALVIUM_DATA="$(mktemp -d)"
cargo run --locked --manifest-path tools/devserver/Cargo.toml -- check tools/fixtures/contributor-demo/sample/assignment tools/fixtures/contributor-demo/sample/submissions
```

В PowerShell вместо первой строки: `$env:EVALVIUM_DATA = Join-Path $env:TEMP ("evalvium-demo-" + [guid]::NewGuid())`. Ожидаются код задания **ПР1** и две строки **Студент 01/ПР1.xlsx**, **Студент 02/ПР1.xlsx**. Это проверка чтения, не вывод о качестве модели. Для UI-стенда: `cargo run --locked --manifest-path tools/devserver/Cargo.toml -- serve 8790 ui`; откройте локальный адрес из терминала.

**Если не собирается:** «webkit2gtk-4.1 not found» означает, что нужны именно dev-пакет 4.1 и pkg-config; «link.exe not found» означает, что стоит проверить компоненты MSVC и открыть Developer PowerShell. Если меняли `CARGO_TARGET_DIR`, Cargo сохраняет бинарник там, а не в стандартной папке. Не отключайте защиту ОС для запуска пакета неизвестного происхождения.

### Локальный прогон новых сценариев

После сборки тестового сервера и установки Playwright выполните `bash tools/check-local-features.sh` на Linux/macOS. Сценарии создают временные синтетические профили, не используют реальных студентов, аккаунты LMS или модели. Для проверки семантики порт 11434 должен быть свободен: тест запустит собственный локальный имитатор Ollama и завершится с отказом, если порт уже занят. Не запускайте его поверх работающего Ollama.
