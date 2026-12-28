# Состояние системы / System status

## Русский

Откройте настройки приложения → **Состояние системы…**.

- Память: измеренные данные ОС (RAM и доступная RAM). Выделенная видеопамять показывается для обнаруженных адаптеров, если драйвер предоставил численные данные. «Неизвестно» не означает нулевой объём.
- Office: обнаруженные системные установки и версия при наличии корректных метаданных. Программы не запускаются; вывод не подтверждает работоспособность конкретного документа. Нестандартное размещение может остаться необнаруженным. LibreOffice на Windows отмечен как установленная, но не интегрированная среда, если он найден.
- Изоляция документов: приложение читает собственный маленький синтетический RTF через настоящий ограниченный процесс. Студенческий файл не нужен. Результат не является доказательством безопасности всех входных документов.
- База: текущая читаемость сохранённого журнала, состояние несохранённых изменений и последней версии журнала. Экран не меняет формат хранения и не восстанавливает резервную копию. Закрытый профиль не разблокируется.
- Обновления: разрешения политики, выбранная периодичность, возможность автоматической установки, наличие сохранённой проверки и категория последней операции этого процесса. Открытие окна само по себе не обращается к GitHub и не запускает установку.
- Модель: выбранный API и статус настройки не требуют отправки данных. Кнопка «Проверить подключение к модели…» с отдельным согласием выполняет один ограниченный GET списка моделей существующего API с настроенными учётными данными. Она не включает генерацию, отправку работ/промптов, загрузку модели или внешний сервис диагностики. Запрет перенаправления защищает учётные данные. Наличие модели в списке не доказывает качество или возможность генерации.
- Отчёт: отдельно разрешите запоминание категорий ошибок, ознакомьтесь с точным JSON и подтвердите сохранение ZIP. В архиве ровно `diagnostics.json`: категории, численные замеры, версия приложения/обнаруженных программ, ОС/архитектура/редакция и два вида локальных отметок. В архив **не включаются** название модели, имя GPU, серийный номер, параметры модели, пути, имена, журнал, документы, логи, URL, токены, текст ошибки или отметка времени. Точные значения памяти являются техническими характеристиками, поэтому их тоже нужно проверить перед самостоятельной передачей отчёта. При обновлении снимка старый предпросмотр не разрешает сохранение нового отчёта. Отправки ZIP из программы нет.

В редакциях проверки/журнала скрытые модули не проверяются. Политика организации и отсутствие защищённого локального хранилища согласий могут ограничить формирование отчёта, но не превращают неизвестное состояние в успешное.

## English

Open Settings → **System status…**. The screen measures RAM/available RAM and reported dedicated GPU memory, detects Office/LibreOffice in standard system locations without launching them, reads a synthetic RTF through the restricted worker, and shows gradebook health and locally observed updater state. Unknown readings are not zero; installation detection is not a functional Office test. Hidden modules are not probed.

Testing the active model connection requires a separate explicit confirmation. The only request is a bounded model-list GET to the configured endpoint with its existing credentials, without redirects, submissions, prompts, generation or model download. A listed model is not a test of generation or grading quality.

Enable local reporting, review the exact JSON, and explicitly confirm saving a new ZIP. The archive contains only `diagnostics.json`, with categories, numeric system readings, numeric program versions, operating system/architecture/edition, and two consent-based error categories. It contains no paths, device or GPU names/IDs, model names, connection URLs, secrets, student records, documents, raw log/exception text or timestamps. Review the system characteristics before sharing the archive yourself; the application does not send it.

## Проверки / Tests

- `cargo test --locked --manifest-path tools/devserver/Cargo.toml -p evalvium-engine --lib diagnostic_system::tests`
- `cargo test --locked --manifest-path tools/devserver/Cargo.toml -p evalvium-engine --lib exact_snapshot_zip_requires_review_and_explicit_confirmation`
- `node tools/diagnostic_system_ui_smoke.cjs` (Chromium; synthetic IPC fixtures, two languages)
- `node tools/diagnostics_smoke.js` (actual devserver, disposable profile; existing protected consent test)
