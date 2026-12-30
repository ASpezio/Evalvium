# Первый вклад в Evalvium

**Путь пользователя:** [сайт](https://aspezio.github.io/Evalvium/) → [справочник](https://aspezio.github.io/Evalvium/handbook.html). **Путь разработчика:** [архитектура](ARCHITECTURE.md) → [первое изменение на стенде](https://aspezio.github.io/Evalvium/start.html) → [правила границ модулей](AGENTS.md). Обсуждать изменения можно по-русски или по-английски.

**Начать с нуля:** [первая локальная сборка для Windows x64](docs/contributing/quickstart.ru.md) · [English quickstart](docs/contributing/quickstart.en.md) · [задачи good first issue](docs/contributing/good-first-issues.md) · [пример двух работ](tools/fixtures/contributor-demo/README.md).

## Начать в контейнере

В VS Code выберите **Dev Containers: Reopen in Container**. Можно и без расширения (из корня клона в Bash):

```sh
docker build -t evalvium-dev -f .devcontainer/Dockerfile .devcontainer
docker run --rm -it -v "$PWD:/workspaces/Evalvium" evalvium-dev bash tools/ci/devcheck.sh
```

Контекст сборки содержит только конфигурацию контейнера, а не работы студентов. Rust 1.100.1, Node 22.24.0 и Tauri CLI 2.13.1 закреплены; первый запуск загружает зависимости Debian и npm. Контейнер работает без root, привилегированного режима, реальных профилей и проброса ключей. Для ручной разработки замените последнюю команду на `bash`. Если UID владельца клона отличается от 1000, используйте Dev Containers с включённым `updateRemoteUserUID` либо отдельный доступный рабочий каталог. Порты наружу не публикуются.

Быстрая проверка: `python3 -m unittest discover -s tools/ci -p 'test_*.py' -v`. Она проверяет точный состав пакетов и поведение публикации на синтетических данных. Для интеграции с нативным окном, Office и системными хранилищами по-прежнему нужны проверки на Windows. Контейнер предназначен для разработки и тестов, не для выпуска настольных сборок.

## Воспроизвести без настоящего журнала

Нужны Rust с Cargo, Node.js с npm, Python 3 и Chromium для Playwright. Все три настольные редакции собираются на Windows x64. В новой копии репозитория запустите:

```sh
cargo test --locked --manifest-path tools/devserver/Cargo.toml -p devserver -p evalvium-engine
cargo build --release --locked --manifest-path tools/devserver/Cargo.toml
npm install --no-save --package-lock=false playwright@1.47.2
npx playwright install chromium
node tools/excel_to_journal_e2e.js
```

Последняя команда сама создаёт учебный XLSX и временный профиль, запускает стенд и тестовый локальный ответчик. В Chromium файл проходит через «Работы студентов» и «Проверку», оценка попадает из ведомости в журнал. Затем через «Настройки» восстанавливается снимок: новая ячейка исчезает, ранее выполненная проверка остаётся. Ключ, Office и доступ к модели не нужны. На минимальном Linux для браузера может потребоваться `npx playwright install --with-deps chromium`.

Приложение, ядро, стенд и два локальных порта входят в один Cargo workspace с корнем `src-tauri`. У них один `src-tauri/Cargo.lock`; в ночной LibFuzzer-сборке отдельно фиксируется `tools/devserver/fuzz/Cargo.lock`. Кэш загрузок общий, но наличие зависимости в lock **не означает**, что она попадёт в стенд или в бинарник Windows. При работе без сети сначала наполните кэш (в том числе индекс) для общего workspace. Чтобы не пропустить сотни тестов из библиотеки, явно указывайте оба `-p`, как в команде выше. Не заменяйте её общим `--workspace`: тот дополнительно подключает платформенные порты Tauri.

Для ручного запуска из корня: в PowerShell задайте `$env:EVALVIUM_DATA = Join-Path $env:TEMP ("pz-test-" + [guid]::NewGuid())`, в Bash — `export EVALVIUM_DATA="$(mktemp -d)"`. Затем `cargo run --release --manifest-path tools/devserver/Cargo.toml -- serve 8790 ui`. Откройте показанный локальный адрес. Не направляйте стенд в действующий профиль и не прикладывайте его к issue.

## Что реально проверяет CI

| Команда из корня | Условие успеха |
|---|---|
| `python3 tools/quality/rust_gate.py fmt` | Новые Rust-файлы отформатированы. Список ранее неотформатированных файлов открыт в [базовой линии](tools/quality/rust-debt.json). |
| `python3 tools/quality/rust_gate.py clippy` | Ядро и тестовые цели devserver компилируются; число предупреждений не растёт для каждой пары файл + правило. Для воспроизводимости обе проверки используют Rust 1.100.1 с компонентами rustfmt и clippy. |
| `npm ci --prefix tools/quality --ignore-scripts && npm --prefix tools/quality run typecheck` | JSDoc проверяется реальным `tsc --checkJs`, без генерации JS. Строгий охват пока ограничен файлами в [tsconfig](tools/quality/tsconfig.json), не всем монолитным UI. |
| `cargo audit --file src-tauri/Cargo.lock` и то же для `tools/devserver/fuzz/Cargo.lock` | По текущей RustSec-базе не осталось блокирующих известных уязвимостей зависимостей. Это не аудит исходного кода приложения. |
| `cargo deny --workspace --manifest-path src-tauri/Cargo.toml --config tools/quality/deny.toml check sources` | Только разрешённые источники зависимостей. Проверяются все члены общего workspace, отдельно — fuzz; лицензии этим правилом не оцениваются. |
| В `tools/devserver`: `cargo llvm-cov -p devserver -p evalvium-engine --locked --lcov --output-path coverage.lcov` | Запущены тесты переносимого ядра, получен LCOV. Показатель не относится ко всему Windows-приложению; порог не назначен без исходного измерения. |

Два специальных теста не входят в стандартный `cargo test`. Задача `sqlite-volume` в [Release](.github/workflows/release.yml) проверяет 30 000 вымышленных оценок, индекс и атомарное изменение отдельной записи; `subject-runtime` проверяет реальный WinPython на Windows. Обе задачи обязательны перед выпуском и отвергают пустой прогон.

Версии анализаторов и загрузка артефактов перечислены в [quality.yml](.github/workflows/quality.yml). Исторические предупреждения видны в CI; нельзя добавлять исключения ради зелёной галочки. При переносе неизменённого блока можно обосновать перенос старого лимита с исходного пути; новые предупреждения исправляются.

## Прежде чем открыть pull request

1. Опишите наблюдаемое отклонение и ожидаемый результат на одном вымышленном примере. Для ошибки используйте [форму](https://github.com/ASpezio/Evalvium/issues/new/choose).
2. Сохраните разделение редакций. Покажите и успешный сценарий, и отказ/отмену. Не отправляйте реальные ключи, записи микрофона, оценки, ФИО и профили преподавателей.
3. Для изменений интерфейса приложите кадр с демонстрационными данными. Для формата проверьте отдельно просмотр и данные, доступные модели.
4. Обновите соответствующую главу сайта и раздел «Не выпущено» в [CHANGELOG](CHANGELOG.md). Если поменялась граница модулей или процедура проверки, обновите AGENTS. README нужен только для начала работы.
5. Укажите точные команды, ОС и то, что не проверено. Для Windows-сборок дождитесь Actions. Релиз оформляется из `main`, не из рабочей ветки.
