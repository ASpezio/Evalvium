# Evalvium

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/brand/precision-logo-inverse.svg"><img src="docs/brand/precision-logo.svg" width="92" alt="Evalvium symbol"></picture>

[![CI: main branch build and checks](https://img.shields.io/github/actions/workflow/status/ASpezio/Evalvium/release.yml?branch=main&label=CI)](https://github.com/ASpezio/Evalvium/actions/workflows/release.yml?query=branch%3Amain) [![Latest release](https://img.shields.io/github/v/release/ASpezio/Evalvium?label=release)](https://github.com/ASpezio/Evalvium/releases/latest) · [Русский](README.md)

Evalvium is an app for teachers with Russian and English interfaces. Review submissions against an assignment and rubric, check comments against the student's file, then record the grade in your class gradebook. The model suggests a grade; you decide. Attendance, manual grades and Excel export work without a model.

**[Download Evalvium for Windows x64](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Setup.exe)** · [All platforms and editions](https://github.com/ASpezio/Evalvium/releases/latest) · [Explore the interface](https://aspezio.github.io/Evalvium/#demo) · [Teacher handbook (Russian)](https://aspezio.github.io/Evalvium/handbook.html)

**Packages:** Windows x64, Linux x86-64 (DEB and AppImage), macOS Intel/Apple Silicon (DMG, not notarized by Apple). **Local development:** [first build on Windows, macOS and Linux](docs/contributing/quickstart.en.md) · [native packages and platform limits](docs/desktop/packaging.md). **Upgrade path:** version 2.6.4 under the legacy name is the update bridge to Evalvium 3.0.0. Existing `.proverka` packages remain importable; new packages use `.evalvium`. Do not move an existing profile manually. Automatic update installation, native PowerPoint automation and some Microsoft Office integrations remain Windows-only.

<a href="docs/screenshots/evalvium-precision-report.png"><img src="docs/screenshots/evalvium-precision-report.png" width="680" alt="Final grade report in the new Precision appearance"></a>

<a href="docs/screenshots/evalvium-precision-works.png"><img src="docs/screenshots/evalvium-precision-works.png" width="330" alt="Student submissions in Precision"></a> <a href="docs/screenshots/evalvium-precision-journal.png"><img src="docs/screenshots/evalvium-precision-journal.png" width="330" alt="Group gradebook in Precision"></a>

*Actual screenshots of a synthetic local Evalvium profile on the local test server. [First-run setup](docs/screenshots/evalvium-precision-onboarding.png) · [Settings](docs/screenshots/evalvium-precision-settings.png) · [Appearance styles](docs/screenshots/evalvium-precision-styles.png) · [Dark appearance](docs/screenshots/evalvium-precision-dark.png). All static interface images have been refreshed; older videos and GIFs remain available only in the explicitly labelled archive.*

### Try one submission

1. Install the app for your OS (see above). On the first setup page choose Russian or English, then your workflow, data protection, gradebook format (JSON or SQLite) and appearance. You can keep the current format; a gradebook needs no model. [Gradebook-only and review-only editions](https://github.com/ASpezio/Evalvium/releases/latest) are also available.
2. In **Assignments**, add the task and an optional reference answer. For a review without an assignment, choose **Without assignment**.
3. Open **Submissions**, add a sample file and check its author, group and semester.
4. Start with a manual review without a model, or use **Model & MCP** to configure OpenAI, Anthropic or local Ollama. Check the destination before sending any material.
5. In **Results**, open a submission. Choose **Discuss with the model** to ask, for example, “How did the student calculate the 120-ruble discount?” [See the conversation](https://aspezio.github.io/Evalvium/checking.html#checking-chat). Verify the result before transferring the grade.

The AI chat starts inside the main window. Use **Detach** or **Dock** to move the same conversation and draft, or choose the preferred layout in Settings.

### Features

- **Precision and navigation:** a 14th appearance style in light and dark palettes; an existing explicit style and palette choice is preserved. Icon-led navigation, logically grouped actions, a direct link to settings sections and keyboard focus for filters.

- **Quick start and language:** manually review your own file or a practice example without configuring a model or gradebook; switch the interface language in Settings.
- **Imports:** local ZIP files and folders from Moodle, Canvas, Google Classroom and other LMS systems, with an author review step. Source projects, Jupyter notebooks (.ipynb) and LaTeX (.tex) are inspected as data without running their code.
- **Local AI:** the Ollama setup wizard helps locate the server and choose a model. Gradebook and manual grading require no AI.
- **Analytics and comparison:** inspect submissions and gradebook information, and compare semantic similarity within a single class, assignment and semester using a local Ollama model. Similarity is a manual review hint, not proof of authorship, and never changes grades automatically.
- **Evidence and queue:** ambiguous quotations list candidate matches; choose an actual Excel cell to inspect. AI and copying indicators are labelled separately from instructor decisions. Name, grade, grading date, sorting and saved queue filters do not change the review run scope. [Evidence](https://aspezio.github.io/Evalvium/checking.html#checking-citation-matches) · [Filters](https://aspezio.github.io/Evalvium/checking.html#checking-queue-filters).
- **Documents and markup:** approximate built-in Excel/PPTX chart previews, including scatter and treemap; structural inventory of PPTX arrow shapes. Draw on pictures or PNG scan pages and export a separate copy without changing sources or grades or sending markup to AI. [Charts](https://aspezio.github.io/Evalvium/checking.html#checking-office-charts) · [Markup](https://aspezio.github.io/Evalvium/checking.html#checking-photo-annotation).
- **Errors:** readable troubleshooting guidance and a current-session error history without keys, paths or student data; a separate diagnostic archive is created on request.

**Gradebook storage:** JSON remains the default. In the first-run wizard or Settings, an unencrypted gradebook can be explicitly migrated to SQLite with a verified backup and a return path. Protected profiles are not moved to an unencrypted database. [Details in Russian](https://aspezio.github.io/Evalvium/platform.html#sqlite-working-storage).

Already keeping grades in Excel? Open **Gradebook → Import from Excel…** and review the column and semester mapping before importing.

**Local extended workflows:** [teacher tools and deployment](docs/TEACHER-TOOLS.md) · [backups and recovery](docs/PROFILE-BACKUPS.md).

[Topic index](https://aspezio.github.io/Evalvium/search.html) · [Architecture](ARCHITECTURE.md) · [Contributing](CONTRIBUTING.md) · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Report a vulnerability](SECURITY.md)

Inspect slide backgrounds, theme colors, shapes, SmartArt and saved chart data in the PPTX preview. For a faithful static view, request an image from the same saved presentation already open in PowerPoint on Windows, or import locally exported PNG slides on any OS. Text extraction and grades remain separate. [Presentation guide (Russian)](https://aspezio.github.io/Evalvium/checking.html#checking-presentation).

Compare Excel submissions by cell address; shared formulas and extractor labels do not establish plagiarism. [Comparison guide (Russian)](https://aspezio.github.io/Evalvium/checking.html#checking-comparison).
