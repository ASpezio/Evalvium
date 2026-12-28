# Первая локальная сборка
[English](quickstart.en.md) · [Небольшие задачи](good-first-issues.md) · [Пакеты Windows](../desktop/packaging.md)

**Цель:** собрать одну полную редакцию, найти результат и проверить его на искусственных данных. Все команды начинаются в корне рабочей копии. Ключ ИИ, Office и доступ к GitHub для самой проверки не нужны. Установка инструментов и первая загрузка зависимостей требуют сети. Ориентир «10 минут» относится к знакомству с готовой средой, а не к холодной компиляции Rust.


## 1. Проверьте копию

Установите Rust с Cargo, Node.js и Python 3 (на Windows вместо `python3` используйте `py -3`). Если сначала нужна только воспроизводимая проверка данных:

```sh
python3 tools/fixtures/contributor-demo/test_fixture.py
node tools/test_edition_ui.js
```

Первая команда должна показать `OK`; вторая выводит сведения о проверяемых редакциях. [Готовый пример](../../tools/fixtures/contributor-demo/README.md): один DOCX и два XLSX. В обеих ячейках видно **12**, но лишь у одного студента это результат формулы.

## 2. Соберите приложение на Windows x64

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

**Если не собирается:** «link.exe not found» означает, что стоит проверить компоненты MSVC и открыть Developer PowerShell. Если меняли `CARGO_TARGET_DIR`, Cargo сохраняет бинарник там, а не в стандартной папке. Не отключайте защиту ОС для запуска пакета неизвестного происхождения.

### Локальный прогон новых сценариев

После сборки тестового сервера и установки Playwright выполните `bash tools/check-local-features.sh` в Linux-стенде. Сценарии создают временные синтетические профили, не используют реальных студентов, аккаунты LMS или модели. Для проверки семантики порт 11434 должен быть свободен: тест запустит собственный локальный имитатор Ollama и завершится с отказом, если порт уже занят. Не запускайте его поверх работающего Ollama.
