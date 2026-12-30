[Русский](README.md) · [English](README.en.md)

# <img src="ui/brand/full.svg" width="46" alt=""> Evalvium

**Student work assessment and class gradebook software**

**Windows 10/11 x64** | Russian and English interfaces

## What is Evalvium?

Evalvium is an open-source desktop application for teachers at universities, colleges and other educational institutions. It brings assignments, student reports (Word/PDF), Excel spreadsheets, PowerPoint presentations and other materials together with grading criteria, feedback and class records. One workflow replaces separate chats and grade spreadsheets. Review manually or with AI; the teacher makes the final decision.

**[Download Evalvium](https://github.com/ASpezio/Evalvium/releases)** · [Explore the interface (RU)](https://aspezio.github.io/Evalvium/#demo) · [Getting started](docs/desktop/guide-en.md)

It is designed for both individual submissions and batches of work from multiple classes. Teachers can assess content, formatting, calculations and document structure against their own rubric. With an AI model connected, the application produces a suggested grade, an explanation, feedback and references to supporting excerpts when they can be located. Teachers can compare these against the original file, adjust the grade and transfer the confirmed result to the gradebook.

**AI is optional.** Every submission can be reviewed manually. Data is stored on the teacher's computer. For AI-assisted review, teachers can connect a local model via Ollama, LM Studio, llama.cpp or Basalt, or choose a cloud model provider. Cloud review sends assessment materials to the selected provider.

## How assessment works

1. **Assignment.** Add a task, reference answer and weighted criteria, or review without an assignment.
2. **Submissions.** Import individual files, a class folder or an LMS export. Check student names and group related files into a single submission.
3. **Assessment.** Run batch review with a selected model, or assess work manually. Each submission has its own saved result.
4. **Evidence.** Inspect the rubric and feedback alongside the original document. Ambiguous citations, AI indicators and similarities between answers require human review.
5. **Gradebook.** Once confirmed, transfer grades to the appropriate subject and semester or export the grade report.

## Key capabilities

**Basic** keeps the everyday assignments, submissions, grading, grade sheet and gradebook tools included in your edition. Connect a model from Settings. **Professional** adds MCP, advanced rules and bulk operations without changing saved data. The built-in Office view is for quick inspection; open the original in installed Office when needed.

### <img src="ui/brand/checking.svg" width="32" alt=""> Student work assessment

- **Rubrics and assignment variants.** Custom criteria, reference answers, required sections, formatting rules and configurable assessment parameters.
- **Preview and evidence.** Inspect feedback alongside the original work. Verify excerpts, jump to an Excel cell, compare two submissions and annotate an image or scan.
- **Isolated document reading.** Supported Office, ZIP and PDF assessment inputs are processed by a restricted child process. If the trusted PDF backend is unavailable, automated extraction stops; the separate manual preview remains. [PDF details](tools/NATIVE-PDFIUM-CANDIDATE.md).
- **Batch review.** Submission queue, filters by name, review time, grade and status, grouped attachments, recovery and review of disputed results.
- **Review history and reproducibility.** Review records contain rubric revisions, hashes, model parameters and actual requests; compare results and edit draft feedback. Set request and reserve limits for external queues.
- **Similarity and AI indicators.** Look for potentially similar answers or signs of AI-generated text. These are review signals, not proof of copying or authorship.
- **Models.** Local processing with Ollama, LM Studio, llama.cpp and Basalt, supported cloud providers, a library of rubrics and prompts, model comparison and conversations about assessment results.
- **Voice input.** The AI chat offers [offline TinyASR dictation](docs/desktop/guide-en.md#offline-dictation): download the optional language pack once, then transcribe audio on your computer into an editable draft.

[Review guide (RU)](https://aspezio.github.io/Evalvium/checking.html) · [LMS imports (RU)](docs/LMS-IMPORT.md) · [Extended teacher tools (RU)](docs/TEACHER-TOOLS.md)

### <img src="ui/brand/journal.svg" width="32" alt=""> Class gradebook

- **Class records.** Groups, subjects, semesters, assignment grades, attendance, assessment rules and outstanding work. Import class rosters from CSV or Excel.
- **Analytics.** Grade distributions, student progress, repeated difficulties, competency heatmaps, group comparisons, item statistics and assessment consistency measures.
- **Reporting and transfer.** Excel/Word/CSV grade sheets, configurable group PDF reports and individual feedback reports. Course packs transfer assignments and reference materials without gradebooks.
- **LMS and recovery.** Moodle and Canvas offer a preview before explicit publication of grades and comments; inspect and export a verified snapshot if the gradebook is damaged.

[Gradebook guide (RU)](https://aspezio.github.io/Evalvium/journal.html) · [Gradebook workbench](docs/JOURNAL-WORKBENCH.md)

**System status:** measured memory, detected Office applications, isolation check, gradebook and updater state. Testing a model connection requires explicit consent; review the anonymized report before saving it. Nothing is sent automatically. [Details](docs/SYSTEM-DIAGNOSTICS.md).

## Supported materials

| Type of submission | Main formats |
| --- | --- |
| Reports and essays | Word (DOC/DOCX), PDF, RTF, ODT, TXT |
| Spreadsheets and calculations | Excel (XLS/XLSX), CSV, ODS |
| Presentations | PowerPoint (PPT/PPTX), ODP |
| Diagrams and images | Draw.io, VSDX, XMind, SVG, PNG/JPEG, TIFF/TIF, AVIF |
| Databases | Access (MDB/ACCDB, with limitations) |
| Programming assignments | Python, C++, JavaScript and other source code, Jupyter (.ipynb), LaTeX (.tex) |
| Submission batches | Folders and ZIP exports from Moodle, Canvas, Google Classroom |

During import and preview, source code and notebooks are read as study materials, without executing submitted code. Preview fidelity, text recognition and formula analysis depend on the file format. Access support also depends on the OS and installed components. [Format and preview limitations (RU)](https://aspezio.github.io/Evalvium/checking.html).

The built-in PPTX view preserves table grids, text and explicitly stored formatting. For OLE objects it shows the stored raster preview or icon without opening the embedded object or treating the picture as cell data. If no preview is available or it uses an unsupported vector EMF/WMF, check the original in PowerPoint.

## Inside Evalvium

**Results view** — grade distribution, filters, feedback on individual submissions and reporting.

[![Results view with individual and aggregate assessment results](docs/screenshots/evalvium-precision-report.png)](docs/screenshots/evalvium-precision-report.png)

[Submission review with rubric and teacher's grade](docs/screenshots/report-teacher.png) · [Compare Excel files](docs/screenshots/comparison-excel.png) · [Submission queue](docs/screenshots/evalvium-precision-works.png)

**Class gradebook** — assignment grades, semester results, attendance and outstanding work.

[![Class gradebook with assignment grades and semester results](docs/screenshots/evalvium-precision-journal.png)](docs/screenshots/evalvium-precision-journal.png)

Under **Settings → Appearance**, Precision offers **Use system setting**, **Light**, and **Dark**. System mode follows Windows in the app and open AI chat; a manual choice stays fixed.

[Dark theme](docs/screenshots/evalvium-precision-dark.png) · [First-run setup](docs/screenshots/evalvium-precision-onboarding.png) · [Appearance settings](docs/screenshots/evalvium-precision-styles.png)

*The screenshots show Evalvium's real Russian interface with fictional class data. Open either image to see it at full size.*

## Install

Choose **Full** for both review and gradebook tools. Choose **Checking** if you review submissions but record grades elsewhere, or **Journal** if you only need grades, attendance and reports.

From 3.0.0 onward the desktop app is available only for **Windows 10/11 x64**. Choose the file ending in `-Setup.exe` to install it, or the EXE without `-Setup` to run the same edition without installing. Both require the WebView2 Runtime.

| Edition | Installer | Run without installing |
|---|---|---|
| Full | [Evalvium-Setup.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Setup.exe) | [Evalvium.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium.exe) |
| Checking | [Evalvium-Checking-Setup.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Checking-Setup.exe) | [Evalvium-Checking.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Checking.exe) |
| Journal | [Evalvium-Journal-Setup.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Journal-Setup.exe) | [Evalvium-Journal.exe](https://github.com/ASpezio/Evalvium/releases/latest/download/Evalvium-Journal.exe) |

There are no macOS or Linux desktop builds. The headless Linux environment is for development and testing only.

## Try one submission

1. Choose your language on the first screen. In the Full or Checking edition, select **Review one submission**. You do not need to configure a model or gradebook.
2. Under **Practice example**, read the answer about database primary keys, choose a grade and select **Review example**. The example is not added to your submissions or gradebook.
3. To review real work, select **Choose a file and review**, open your file, enter a grade and save your feedback.

In the Journal edition, start with a class, subject and semester. You can [import your roster from CSV or Excel (RU)](docs/JOURNAL-WORKBENCH.md) instead of typing every name.

## Data and platform support

- **What the model receives.** Submissions and gradebooks are stored on your computer. Manual review sends nothing to a model. Connect Ollama on your machine for local processing; if you choose a cloud provider, review materials are sent to that provider.
- **Moving a gradebook.** JSON is the default. SQLite is available for unencrypted gradebooks. To move your work to another computer, use a [profile backup (RU)](docs/PROFILE-BACKUPS.md) rather than copying an open database.
- **Office preview.** The built-in layout is approximate. To compare it with the original you need the corresponding Microsoft Office application. You can also import an exported PowerPoint slide as a PNG. [Native preview requirements (RU)](docs/NATIVE-REFERENCE-AND-UPDATES.md).

For legacy **DOC, XLS and PPT**, use **Office window** to inspect the visible portion of an already-open, saved document. The built-in DOC view shows recognised table cells, not exact Word pagination.

## Documentation

[Getting started](docs/desktop/guide-en.md) · [Teacher tools (RU)](docs/TEACHER-TOOLS.md) · [Topic index (RU)](https://aspezio.github.io/Evalvium/search.html)

[Build from source](docs/contributing/quickstart.en.md) · [Contributing (RU)](CONTRIBUTING.md) · [Changelog (RU)](CHANGELOG.md) · [Roadmap (RU)](ROADMAP.md) · [Report a vulnerability (RU)](SECURITY.md) · [MIT license](LICENSE)
