# Evalvium

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/brand/precision-logo-inverse.svg"><img src="docs/brand/precision-logo.svg" width="92" alt="Знак Evalvium"></picture>

[![CI: сборка и проверки основной ветки](https://img.shields.io/github/actions/workflow/status/ASpezio/Evalvium/release.yml?branch=main&label=CI)](https://github.com/ASpezio/Evalvium/actions/workflows/release.yml?query=branch%3Amain) [![Последний выпуск](https://img.shields.io/github/v/release/ASpezio/Evalvium?label=release)](https://github.com/ASpezio/Evalvium/releases/latest) · [English](README.en.md)

Evalvium — программа для преподавателей: проверяйте работы по условию и рубрике, сверяйте замечания с исходным файлом и переносите оценки в журнал группы. Модель предлагает балл, последнее слово за вами. Посещаемость, ручные оценки и экспорт в Excel работают без модели.

**[Скачать Evalvium для Windows x64](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Setup.exe)** · [Все платформы и редакции](https://github.com/ASpezio/Evalvium/releases/latest) · [Посмотреть программу в действии](https://aspezio.github.io/Evalvium/#demo) · [Справочник преподавателя](https://aspezio.github.io/Evalvium/handbook.html)

**Пакеты:** Windows x64, Linux x86-64 (DEB и AppImage), macOS Intel/Apple Silicon (DMG без нотариализации Apple). **Локальная разработка:** [первая сборка на Windows, macOS и Linux](docs/contributing/quickstart.ru.md) · [нативные пакеты и ограничения](docs/desktop/packaging.md). **Переход со старых выпусков:** версия 2.6.4 под прежним названием служит мостом обновления к Evalvium 3.0.0. Старые пакеты `.proverka` остаются читаемыми; новые пакеты сохраняются как `.evalvium`. Существующий профиль не нужно перемещать вручную. Автоматическая установка обновлений, нативная автоматизация PowerPoint и некоторые интеграции Microsoft Office пока доступны только в Windows.

<a href="docs/screenshots/evalvium-precision-report.png"><img src="docs/screenshots/evalvium-precision-report.png" width="680" alt="Ведомость в актуальном оформлении Precision"></a>

<a href="docs/screenshots/evalvium-precision-works.png"><img src="docs/screenshots/evalvium-precision-works.png" width="330" alt="Работы студентов в Precision"></a> <a href="docs/screenshots/evalvium-precision-journal.png"><img src="docs/screenshots/evalvium-precision-journal.png" width="330" alt="Журнал группы в Precision"></a>

*Реальные снимки локальной копии Evalvium на вымышленных учебных данных на локальном стенде. [Первый запуск](docs/screenshots/evalvium-precision-onboarding.png) · [Настройки](docs/screenshots/evalvium-precision-settings.png) · [Выбор оформления](docs/screenshots/evalvium-precision-styles.png) · [Тёмная палитра](docs/screenshots/evalvium-precision-dark.png). Все статичные снимки интерфейса актуализированы; прежние видеозаписи и GIF доступны только как явно обозначенный архив.*

### Первая проверка за пять шагов

1. Установите приложение для своей ОС (см. ссылки выше). На первой странице мастера выберите русский или английский язык, затем задачу, защиту, формат журнала (JSON или SQLite) и оформление. Формат можно не менять; для журнала подключение к ИИ не нужно. [Отдельные редакции](https://github.com/ASpezio/Evalvium/releases/latest).
2. В **Заданиях** добавьте условие и, если есть, эталон. Для свободной проверки выберите **Без задания**.
3. В **Работах студентов** добавьте пробный файл. Проверьте автора, группу и семестр.
4. Начните с ручной проверки без модели или подключите OpenAI, Anthropic либо локальную Ollama в **Нейросети и MCP**. Перед проверкой с ИИ убедитесь, куда уйдут материалы.
5. В **Ведомости** откройте результат. Кнопка **Обсудить с моделью** позволяет уточнить: «Как студент получил скидку 120 ₽?» [Пример диалога](https://aspezio.github.io/Evalvium/checking.html#checking-chat). После сверки перенесите оценку в журнал.

По умолчанию «Написать ИИ» открывается в основном окне. «Отделить» переносит тот же диалог в отдельное окно, «Прикрепить» возвращает его обратно. Режим можно выбрать в настройках.

### Возможности

- **Precision и навигация:** новый 14-й стиль в светлой и тёмной темах; выбранные ранее стили и палитры не сбрасываются. Пиктограммы в меню, группы команд на рабочих экранах, быстрый переход к настройкам и доступ к фильтрам с клавиатуры.
- **Быстрый старт и язык:** ручная проверка собственного файла или учебного примера без настройки модели и журнала; язык можно сменить в настройках.
- **Импорт:** локальные ZIP/папки Moodle, Canvas, Google Classroom и других LMS с предварительной сверкой авторов; исходные проекты, Jupyter (.ipynb) и LaTeX (.tex) анализируются как данные без исполнения кода.
- **Локальный ИИ:** мастер Ollama помогает обнаружить сервер и выбрать модель. Можно работать с журналом и ручными оценками без ИИ.
- **Аналитика и сравнение:** сведения по работам и журналу, смысловое сходство ответов внутри одной группы, задания и семестра через локальную модель Ollama. Сходство — подсказка для ручной проверки, не доказательство авторства и не автоматическое изменение оценки.
- **Сверка результатов:** неоднозначные цитаты показывают список совпадений, в Excel можно открыть выбранную ячейку. ИИ и списывание имеют отдельные статусы наблюдения и решения преподавателя. Фильтры очереди по ФИО, оценке, дате, порядку и сохранённым наборам не меняют область запуска. [Цитаты](https://aspezio.github.io/Evalvium/checking.html#checking-citation-matches) · [Фильтры](https://aspezio.github.io/Evalvium/checking.html#checking-queue-filters).
- **Файлы и разметка:** встроенный приближённый просмотр диаграмм Excel/PPTX, включая scatter и treemap, выделение фигур-стрелок в структуре PPTX. Рисуйте на фото и PNG страниц сканов, сохраняйте отдельную копию без изменения оригинала, оценок или передачи пометок ИИ. [Диаграммы](https://aspezio.github.io/Evalvium/checking.html#checking-office-charts) · [Разметка](https://aspezio.github.io/Evalvium/checking.html#checking-photo-annotation).
- **Ошибки:** понятные пояснения и журнал ошибок текущего сеанса без ключей, путей и данных студентов; диагностический архив создаётся отдельно по запросу.

**Хранение журнала:** JSON остаётся по умолчанию. В мастере первого запуска или в настройках можно явно перенести незашифрованный журнал в SQLite с проверенной копией и обратным переносом. Защищённые профили не переводятся в открытую БД. [Подробнее](https://aspezio.github.io/Evalvium/platform.html#sqlite-working-storage).

**Просмотр презентаций:** фон, цвета, фигуры и SmartArt можно сверять во встроенном макете. Для точного статического кадра нажмите «Вид PowerPoint» и получите снимок из уже открытой сохранённой презентации в PowerPoint на Windows либо на любой ОС выберите локальный PNG-экспорт. Текст и оценки остаются отдельными. [Что поддерживается](https://aspezio.github.io/Evalvium/checking.html#checking-presentation).

**Сравнение работ:** различия значений в книгах Excel видны по адресам ячеек. Общие формулы и служебные подписи не доказывают списывание. [Как сверять работы](https://aspezio.github.io/Evalvium/checking.html#checking-comparison).

Ведёте журнал в Excel? Откройте **Журнал группы → Из Excel…** и проверьте соответствие колонок и семестров перед импортом.

**Локальные расширенные сценарии:** [журнал, проверка, отчёты, ИИ и развёртывание](docs/TEACHER-TOOLS.md) · [резервные копии и восстановление](docs/PROFILE-BACKUPS.md).

[Указатель тем](https://aspezio.github.io/Evalvium/search.html) · [Архитектура](ARCHITECTURE.md) · [Как помочь](CONTRIBUTING.md) · [Планы](ROADMAP.md) · [Изменения](CHANGELOG.md) · [Сообщить об уязвимости](SECURITY.md)
