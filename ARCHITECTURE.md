# Как проходит одна работа в Evalvium

Это карта для первого изменения в коде. Настольная оболочка: пакет Rust `evalvium`, исполняемый файл `Evalvium`. Оболочка и HTTP-стенд используют один независимый пакет [`evalvium-engine`](src-tauri/src/engine/Cargo.toml). [Граница ядра и IPC](docs/engine-ipc.md) показывает, где менять обработчик, генерировать типы и запускать тесты без Tauri. Технический идентификатор `com.spezio.proverka` сохранён на переходе для совместимости обновления, запуска и старых профилей. Форматы и миграция описаны в документации. [Полная архитектура, схемы и указатель исходников](https://aspezio.github.io/Evalvium/architecture.html) и [пользовательский справочник](https://aspezio.github.io/Evalvium/handbook.html) доступны отдельно.

```text
Файл студента  →  приём и привязка автора/группы/семестра  →  извлечение
                                                                   ↓
Журнал группы  ←  решение преподавателя  ←  ведомость  ←  ответ модели
     ↓                                                         ↑
Excel / Word                                             условие и рубрика
```

**Граница:** модель получает подготовленный материал, а не произвольный доступ к профилю преподавателя. Ответ и запись в журнал не одно и то же: результат может требовать ручной сверки. Подробности и исключения для разрешённого преподавателем автопереноса описаны [в главе проверки](https://aspezio.github.io/Evalvium/checking.html).

| Если меняете… | Начните здесь | Что проверить после изменения |
|---|---|---|
| Окно, ввод, выбор работы | [ui/](ui), [ui/app.js](ui/app.js) | Клавиатуру, обе палитры и соответствующие редакции. |
| Чат о работе | [ui/chat.js](ui/chat.js), [engine/chat](src-tauri/src/engine/chat) | Сохранилась ли связь с версией источника; ошибочная ссылка не становится доказательством. |
| Команду интерфейса | [engine/api.rs](src-tauri/src/engine/api.rs), [app_mode.rs](src-tauri/src/engine/app_mode.rs) | Команда отклоняется в сборке без нужного модуля; неправильные данные не изменили состояние. |
| Очередь или оценивание | [core.rs](src-tauri/src/engine/core.rs), [grader.rs](src-tauri/src/engine/grader.rs), [grading_gate.rs](src-tauri/src/engine/grading_gate.rs) | Изменение результата, спорная оценка, остановка, возобновление и повторная проверка. |
| Форматы работ | [detect.rs](src-tauri/src/engine/detect.rs), [docview.rs](src-tauri/src/engine/docview.rs), [drawio/](src-tauri/src/engine/drawio) | Предпросмотр, извлечение, отказ на неподдерживаемой версии. Красивый снимок не доказывает, что ячейка попала в запрос. |
| Отметки, семестры, импорт | [journal.rs](src-tauri/src/engine/journal.rs), [attestation.rs](src-tauri/src/engine/attestation.rs), [operations.rs](src-tauri/src/engine/operations.rs) | Один студент и одно обозначение ПР в двух семестрах; повторное открытие профиля и корректный откат. |
| Установщик | [tools/editions.ps1](tools/editions.ps1), [release.yml](.github/workflows/release.yml) | Обе специализированные редакции содержат только положенные компоненты; проверка установленных программ на Windows. |

## Нативные ES-модули интерфейса

Переход выполняется по сценариям без сборщика. [index.html](ui/index.html) загружает классическую оболочку, затем [modules/start.mjs](ui/modules/start.mjs) связывает модули до первого обновления состояния. Обработка команд, подтверждений и состояние остаются в оболочке; просмотр документов и графики получают зависимости явно.

| Участок | Новый код |
|---|---|
| Просмотр и редактирование документов | [document-workspace.mjs](ui/modules/checking/document-workspace.mjs), [office-renderer.mjs](ui/modules/checking/office-renderer.mjs), [office-charts.mjs](ui/modules/checking/office-charts.mjs), [word-edits.mjs](ui/modules/checking/word-edits.mjs) |
| Задания, работы студентов, выбор модели | [assignment-screen.mjs](ui/modules/checking/assignment-screen.mjs), [submissions-screen.mjs](ui/modules/checking/submissions-screen.mjs), [model-screen.mjs](ui/modules/checking/model-screen.mjs) |
| Проверка, ведомость, журнал MCP | [check-rules.mjs](ui/modules/checking/check-rules.mjs), [report-screen.mjs](ui/modules/checking/report-screen.mjs), [mcp-log.mjs](ui/modules/checking/mcp-log.mjs) |
| Журнал группы и календарь заданий | [gradebook-screen.mjs](ui/modules/journal/gradebook-screen.mjs), [calendar.mjs](ui/modules/journal/calendar.mjs) |
| Фото и листы | [picture-gallery.mjs](ui/modules/checking/picture-gallery.mjs), [workbook-grid.mjs](ui/modules/checking/workbook-grid.mjs) |
| Текстовый Markdown | [passive-markdown.mjs](ui/modules/passive-markdown.mjs) (просмотр документов и обновлений) |
| Графики журнала | [charts.mjs](ui/modules/journal/charts.mjs) |

[Генератор редакций](tools/prepare_edition_ui.js) сохраняет только импорты и ресурсы соответствующей редакции; [tsconfig](tools/quality/tsconfig.json) перечисляет область строгого checkJs. Представления всех семи маршрутов используют модули. В `app.js` пока остаются обработчики команд, части сложных экранов и диалоги; проверка типизации ещё не охватывает весь UI. [Ратчет](tools/quality/checkjs-ratchet.cjs) сверяет реальные файлы программы TypeScript с [перечнем покрытия](tools/quality/checkjs-files.json) и предыдущей версией в Git: добавив JS в строгую проверку, запишите его в перечень; заменять или исключать прежние пути нельзя. Новые участки тестируются на стенде и в составе каждой редакции, нативная проверка Windows остаётся отдельной.

Общий Cargo workspace в `src-tauri` содержит приложение, engine, devserver и два локальных порта. Стенд явно выбирает пакеты `devserver` и `evalvium-engine`; настольная оболочка не является зависимостью переносимого графа. Фаззинг оставлен самостоятельным nightly workspace. Обязательные CI-проверки `workspace_contract.py` и `vendor_diff.py` сверяют соответственно границы зависимостей и полное отличие локальных портов от проверенных архивов crates.io.

## Две оболочки, одна предметная логика

В поставке локальный HTML/JS работает в WebView2; Tauri передаёт команды и события между окном и Rust. Чат в обоих режимах работает в одном дочернем WebView с отдельной меткой и ограниченными командами. Перенос между главным и отдельным окном не меняет его полномочия; скрытие останавливает диктовку. В браузерном стенде [tools/devserver](tools/devserver/src/main.rs) подключает тот же модуль Rust и предоставляет тестовый транспорт на loopback. Успех Playwright не доказывает работу Windows-микрофона, системного диалога, подписи EXE или AppContainer.

Полная редакция позволяет выбирать состав видимых модулей. Специализированные `checking-only` и `journal-only` собираются отдельно. Скрыть кнопку недостаточно: метод на стороне ядра должен проверять режим. Данные профиля, включая работы и ключи, в тестовые примеры и issues не копируют.

## Как читать изменения

[Принятые решения](docs/decisions/README.md) объясняют *почему*. [CONTRIBUTING](CONTRIBUTING.md) ведёт от чистого профиля до первого теста. [План](ROADMAP.md) отличает готовую возможность от намерения; [CHANGELOG](CHANGELOG.md) отличает ещё не выпущенную правку от доступного установщика.


## Новые границы и точки входа

- [model_transport.rs](src-tauri/src/model_transport.rs) — общий HTTP-адаптер моделей и диктовки на ureq 3: явная обработка статусов и редиректов, отключение прокси для локального адреса.

- [photo_edit.rs](src-tauri/src/engine/photo_edit.rs) — подготовленная копия фото; версия исходного файла и неизменность оригинала.
- [journal_sqlite.rs](src-tauri/src/engine/journal_sqlite.rs) — отдельная репетиция на копии; [journal_store.rs](src-tauri/src/engine/journal_store.rs) — рабочее хранилище с единственным выбранным источником, атомарным маркером и транзакциями; [структура записей](src-tauri/src/engine/journal_store/records.rs) разделяет данные журнала на таблицы и индексы. Встроенный формат переноса остаётся логическим JSON. SQLite доступен только на локальном диске и для незашифрованного профиля; защищённый JSON не переводится в открытую БД. [ADR](docs/decisions/0003-journal-storage.md).
- Команды веб-служб Moodle: [api/moodle_api.rs](src-tauri/src/engine/api/moodle_api.rs); пробные прогоны и пересмотр оценки: [grader/trial.rs](src-tauri/src/engine/grader/trial.rs), [grader/second_opinion.rs](src-tauri/src/engine/grader/second_opinion.rs). Имена IPC и ограничения редакций проверяются в общей таблице [api.rs](src-tauri/src/engine/api.rs).
- [api_journal_sheets.rs](src-tauri/src/engine/api_journal_sheets.rs) — выгрузки журнала; [core_backups.rs](src-tauri/src/engine/core_backups.rs) — резервные копии и отмена.
- [crypto.rs](src-tauri/src/engine/crypto.rs) — проверенные библиотечные примитивы; [diagnostics.rs](src-tauri/src/engine/diagnostics.rs) — локальный минимальный отчёт без автоматической передачи.
- [Структура ответов и интервалы](https://aspezio.github.io/Evalvium/checking.html#checking-structured-confidence), [изоляция Python](https://aspezio.github.io/Evalvium/platform.html#python-sandbox), [канал диагностики](https://aspezio.github.io/Evalvium/platform.html#local-diagnostic).
