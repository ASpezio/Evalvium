//! Состояние приложения: загруженные задания и работы, результаты, настройки.
//! Единая точка входа `api()` используется интерфейсом (через Tauri),
//! MCP-сервером и тестовым стендом.

use super::assign::{self, AssignmentSet, DocKind, TaskDoc};
use super::detect::{self, Scan};
use super::docx;
use super::http::HttpClient;
use super::journal::{Entry, Journal};
use super::json::{self, Json};
use super::settings;
use super::text;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "core_backups.rs"]
mod core_backups;
#[cfg(all(test,not(feature="journal-only")))]
mod contract_cases;

mod imports;
mod journal;
mod review;
mod settings_store;

pub type Emitter = Arc<dyn Fn(&str, String) + Send + Sync>;

pub const SUPPORTED: &[&str] = &[
    "drawio", "svg", "odg", "vsdx", "xmind", "mdb", "accdb", "sql", "py", "docx", "docm", "doc", "odt", "rtf", "txt", "md", "pdf", "html", "htm", // документы
    "pyw", "js", "mjs", "cjs", "ts", "c", "cpp", "cc", "cxx", "h", "hpp", "hh", "hxx", "tex", "bib", "sty", "cls", "cs", "java", "pas", "json", "xml", "css", "ipynb", // исходники, данные и Jupyter
    "ods", "odp", "csv", "tsv", "xlsx", "xlsm", "xls", "pptx", "ppsx", "pptm", "ppt", // таблицы и презентации
    "jpg", "jpeg", "png", "webp", "bmp", "gif", "heic", "heif", "tif", "tiff", "avif", // фото и скриншоты
];

/// Фото больше этого размера уменьшаются в интерфейсе перед отправкой модели.
pub const PAGE_MAX_BYTES: u64 = 1_500_000;

/// Изображение работы (фото, скан, страница PDF без текста), которое
/// распознаёт модель с поддержкой изображений.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// исходный файл (для страниц PDF — сам PDF)
    pub src: String,
    /// что отправлять модели (исходник или уменьшенная копия)
    pub file: String,
    /// Исходное изображение до уменьшения для модели. У рисунка из Word src — сам документ.
    pub original: Option<String>,
    /// ключ кэша распознанного текста
    pub hash: u64,
    /// готово к отправке (маленькое или уже уменьшено)
    pub ready: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Work {
    pub id: String,
    /// Не совпадает с временным id очереди; переносится вместе с сеансом.
    pub submission_id: String,
    /// Версия содержимого независима от идентификатора сдачи и путей на диске.
    pub revision: String,
    pub source_stamps: Vec<super::revision::Stamp>,
    pub unavailable: String,
    pub past_grades: Vec<Json>,
    pub passports: Vec<Json>,
    pub file_digests:Vec<String>,
    /// Только авторы, явно принятые при разборе; старые сеансы могут не иметь привязки.
    pub approved_authors: Vec<super::submission::Author>,
    pub path: String,
    pub name: String,
    pub group: String,
    pub marked: String,
    pub visible: String,
    pub hidden: Vec<String>,
    pub notes: Vec<String>,
    pub images: usize,
    pub needs_pdf: bool,
    pub hash: u64,
    pub size: u64,
    pub assignment: Option<String>,
    /// Выбор преподавателя для всей загружаемой партии. Пусто — без семестра.
    pub semester: String,
    /// Some("") — свободная проверка без пожелания, None — обычный подбор задания.
    pub free_note: Option<String>,
    /// Личные метки преподавателя; не участвуют в проверке, кэше и отзыве.
    pub review_tags: Vec<String>,
    /// ФИО студента, если известно точно (например, из Moodle)
    pub student: String,
    /// Преподаватель указал единственного автора, а не подсказку к автопоиску.
    pub confirmed_student: bool,
    /// изображения для распознавания (фото, сканы)
    pub pages: Vec<Page>,
    /// другие файлы, присоединённые к этой работе (страницы-фото, второй файл)
    pub sources: Vec<String>,
    /// Хэш и длина каждого вложения в момент чтения; не перечитываем файлы в цикле пар.
    pub source_hashes: Vec<(u64, u64)>,
    /// текст с изображений уже распознан и добавлен в visible
    pub transcribed: bool,
    /// распознанный текст (хвост visible/marked)
    pub transcript: String,
    /// ссылки в работе (в тексте и за гиперссылками)
    pub urls: Vec<String>,
    /// открытые ссылки (только на время сеанса)
    pub link_docs: Vec<super::links::LinkDoc>,
    /// присоединённые PDF, текст которых ещё читает интерфейс (pdf.js)
    pub pending_pdf: Vec<String>,
    /// другие виды сданного: вставленные в документ таблицы Excel, файлы
    /// из папки студента, которые приложение не читает (draw.io и т.п.)
    pub extra_kinds: Vec<(String, String)>, // (вид, откуда)
    /// книги Excel работы: (имя файла, факты для проверки формул и диаграмм)
    pub xlsx: Vec<(String, super::office::XlsxFacts)>,
    /// срок сдачи (секунды от 1970, UTC; 0 — не задан)
    pub deadline: u64,
    /// когда сдана (секунды от 1970, UTC), запомнено при загрузке работы. Время файла
    /// ненадёжно: перенос на другой компьютер, восстановление из файла экспорта или
    /// открытие в Word делают файл «сданным сейчас» — и работа вдруг «позже срока».
    pub submitted: u64,
}

/// «2026-11-24» из секунд (уже с поправкой на часовой пояс).
pub fn ymd(t: i64) -> String {
    let z = t.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// «4», «4,5»
pub fn fmt_grade(g: f64) -> String {
    if (g - g.round()).abs() < 0.01 {
        format!("{}", g.round() as i64)
    } else {
        // до сотых без лишних нулей: 4,5; 2,7; 2,75
        let t = format!("{:.2}", g);
        t.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
    }
}

/// Приводит оценку к шкале 2–5: целые или с половинками.
pub fn norm_grade(g: f64, half: bool) -> f64 {
    let g = if g.is_finite() { g.clamp(2.0, 5.0) } else { 2.0 };
    if half {
        (g * 2.0).round() / 2.0
    } else {
        g.round()
    }
}

/// Итог правил: оценка, причины, нарушение и подозрение на ИИ, ждущее решения преподавателя.
pub struct Verdict {
    pub grade: f64,
    pub reasons: Vec<String>,
    pub violation: String,
    pub suspect: Json,
    pub review: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub status: String, // pending | queued | running | done | error
    pub phase: String,
    pub message: String,
    pub grade: Option<f64>,
    pub llm: Json,
    pub reasons: Vec<String>,
    pub violation: String, // "" | ai | plagiarism
    pub ai_evidence: Vec<String>,
    pub plag: Vec<(String, f64)>,
    pub scan: Json,
    pub model: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub duration_ms: u64,
    pub override_grade: Option<f64>,
    pub override_comment: String,
    pub checked_at: u64,
    /// Уникальная версия завершённой проверки (в том числе повторных тех же байтов).
    pub chat_check_id: String,
    pub log: Vec<String>,
    /// поводы взглянуть преподавателю (расхождение моделей, сомнения насчёт ИИ)
    pub review: Vec<String>,
    /// Подтверждение относится к разбору этой сдачи, не к кэшу модели.
    pub review_confirmation: String,
    /// вопросы для устной защиты {questions:[{q,expect,why}], model, at}
    pub oral: Json,
    /// отзыв студенту (текст)
    pub feedback: String,
    /// решение преподавателя по подозрению на ИИ: "" — не принято, keep — по содержанию, two — «2»
    pub ai_decision: String,
    /// подозрение на ИИ, ждущее решения: {content_grade, signs:[{what, snippet, source}], ...}
    pub ai_suspect: Json,
    /// какие ссылки из работы открывались: [{url, kind, title, chars, ok, error}]
    pub links: Json,
    /// нарушение по правилам и ответу нейросети (до решения преподавателя)
    pub auto_violation: String,
    /// решение преподавателя: "" — как решила проверка, ai, plagiarism, none — нарушения нет
    pub override_violation: String,
    /// отпечаток работы, задания и модели, с которыми работа проверена (для кэша)
    pub fingerprint: String,
    /// результат взят из кэша: когда была настоящая проверка (0 — проверена сейчас)
    pub from_cache: u64,
}

impl Outcome {
    pub fn final_grade(&self) -> Option<f64> {
        // преподаватель отметил ИИ или списывание и сам оценку не ставил — «2»
        let teacher_two = matches!(self.override_violation.as_str(), "ai" | "plagiarism").then_some(2.0);
        self.override_grade.or(teacher_two).or(self.grade)
    }

    /// Данные, которые сохраняются в сеансе и не должны исчезать без предупреждения.
    pub(super) fn has_review_data(&self) -> bool {
        self.grade.is_some() || self.status == "done" || self.override_grade.is_some() || self.manual_review()
            || !self.override_comment.is_empty() || !self.override_violation.is_empty() || !self.feedback.is_empty() || !self.oral.is_null()
    }

    /// Нарушение по итогам проверки; итоговое учитывает решение преподавателя.
    pub fn set_auto_violation(&mut self, v: String) {
        self.auto_violation = v;
        self.apply_violation_override();
    }

    pub fn apply_violation_override(&mut self) {
        self.violation = match self.override_violation.as_str() {
            "" => self.auto_violation.clone(),
            "none" => String::new(),
            x => x.to_string(),
        };
    }
    pub fn to_json(&self, work_id: &str, path: &str) -> Json {
        Json::obj()
            .with("work_id", work_id)
            .with("path", path)
            .with("status", self.status.as_str())
            .with("phase", self.phase.as_str())
            .with("message", self.message.as_str())
            .with("grade", self.grade)
            .with("auto_violation", self.auto_violation.as_str())
            .with("override_violation", self.override_violation.as_str())
            .with("final_grade", self.final_grade())
            .with("llm", self.llm.clone())
            .with("reasons", self.reasons.clone())
            .with("violation", self.violation.as_str())
            .with("ai_evidence", self.ai_evidence.clone())
            .with("plag", Json::Arr(self.plag.iter().map(|(n, s)| Json::obj().with("name", n.as_str()).with("score", (*s * 100.0).round())).collect()))
            .with("scan", self.scan.clone())
            .with("model", self.model.as_str())
            .with("tokens_in", self.tokens_in)
            .with("tokens_out", self.tokens_out)
            .with("duration_ms", self.duration_ms)
            .with("override_grade", self.override_grade)
            .with("override_comment", self.override_comment.as_str())
            .with("checked_at", self.checked_at)
            .with("chat_check_id", &self.chat_check_id)
            .with("log", self.log.clone())
            .with("review", self.review.clone())
            .with("manual_review", self.manual_review())
            .with("review_confirmation", &self.review_confirmation)
            .with("oral", self.oral.clone())
            .with("feedback", self.feedback.as_str())
            .with("ai_decision", self.ai_decision.as_str())
            .with("ai_suspect", self.ai_suspect.clone())
            .with("links", self.links.clone())
            .with("grade_text", self.final_grade().map(fmt_grade))
            .with("fingerprint", self.fingerprint.as_str())
            .with("from_cache", self.from_cache)
    }
    pub fn from_json(j: &Json) -> Outcome {
        Outcome {
            status: j.get("status").str_or("pending"),
            phase: String::new(),
            message: j.get("message").str_or(""),
            grade: j.get("grade").as_f64(),
            llm: j.get("llm").clone(),
            reasons: j.get("reasons").str_list(),
            violation: j.get("violation").str_or(""),
            ai_evidence: j.get("ai_evidence").str_list(),
            plag: j.get("plag").as_arr().iter().map(|p| (p.get("name").str_or(""), p.get("score").f64_or(0.0) / 100.0)).collect(),
            scan: j.get("scan").clone(),
            model: j.get("model").str_or(""),
            tokens_in: j.get("tokens_in").i64_or(0),
            tokens_out: j.get("tokens_out").i64_or(0),
            duration_ms: j.get("duration_ms").i64_or(0) as u64,
            override_grade: j.get("override_grade").as_f64(),
            override_comment: j.get("override_comment").str_or(""),
            checked_at: j.get("checked_at").i64_or(0) as u64,
            chat_check_id: j.get("chat_check_id").str_or(""),
            log: vec![],
            review: j.get("review").str_list(),
            review_confirmation: j.get("review_confirmation").str_or(""),
            oral: j.get("oral").clone(),
            feedback: j.get("feedback").str_or(""),
            ai_decision: j.get("ai_decision").str_or(""),
            ai_suspect: j.get("ai_suspect").clone(),
            links: j.get("links").clone(),
            auto_violation: j.get("auto_violation").as_str().map(|x| x.to_string()).unwrap_or_else(|| j.get("violation").str_or("")),
            override_violation: j.get("override_violation").str_or(""),
            fingerprint: j.get("fingerprint").str_or(""),
            from_cache: j.get("from_cache").i64_or(0) as u64,
        }
    }
}

pub const FREE_LABEL: &str = "Свободная проверка";

impl Work {
    pub(crate) fn same_files_as(&self, other: &Self) -> bool {
        self.bundle().is_some_and(|bundle| other.bundle().as_ref() == Some(&bundle))
    }

    pub(crate) fn comparison_source(&self) -> &str {
        if matches!(ext_of(&self.path).as_str(), "accdb" | "mdb") { return ""; }
        if self.transcribed && self.embedded_pictures() && self.visible.split_whitespace().count() > 80 {
            return self.visible.strip_suffix(&self.transcript).unwrap_or(&self.visible);
        }
        &self.visible
    }

    pub(crate) fn comparison_material(&self) -> detect::Material {
        detect::Material::new(self.comparison_source(),detect::Material::is_workbook(&self.path),&self.sources)
    }

    pub fn free_check(&self) -> bool {
        self.free_note.is_some()
    }

    pub fn select_assignment(&mut self, p: &Json) {
        if let Some(term) = p.get("semester").as_str() {
            self.semester = term.trim().to_owned();
        }
        if p.get("free_check").bool_or(false) {
            self.assignment = None;
            let note = p.get("free_note").as_str().or(self.free_note.as_deref()).unwrap_or("");
            self.free_note = Some(note.trim().chars().take(500).collect());
        } else {
            self.free_note = None;
            self.assignment = p.get("code").as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        }
    }

    /// Когда работа сдана (секунды от 1970, UTC). Файлы из архива Moodle хранят время
    /// сдачи «по часам» сервера (без часового пояса) — переводим по поясу компьютера.
    pub fn submitted_at(&self, data_dir: &Path) -> u64 {
        if self.submitted > 0 {
            return self.submitted;
        }
        self.file_time(data_dir)
    }

    /// Время изменения файла работы (для ответов Moodle — с поправкой на пояс).
    pub fn file_time(&self, data_dir: &Path) -> u64 {
        let Some(t) = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()) else { return 0 };
        if Path::new(&self.path).starts_with(data_dir.join("moodle")) {
            let tz = super::report::TZ_MIN.load(Ordering::Relaxed) * 60;
            (t as i64 - tz).max(0) as u64
        } else {
            t
        }
    }

    /// Сдана позже срока: (когда сдана, срок).
    pub fn late(&self, data_dir: &Path) -> Option<(u64, u64)> {
        if self.deadline == 0 {
            return None;
        }
        let at = self.submitted_at(data_dir);
        (at > self.deadline).then_some((at, self.deadline))
    }

    /// Страницы — картинки, вставленные в сам документ (не фото и не скан).
    pub fn embedded_pictures(&self) -> bool {
        !self.pages.is_empty()
            && !docx::is_image(&self.path)
            && (ext_of(&self.path) != "pdf" || self.pages.iter().all(|p| is_pdf_figure(&p.file)))
            && self.pages.iter().all(|p| p.src == self.path || (p.file != p.src && self.sources.contains(&p.src) && !docx::is_image(&p.src) && ext_of(&p.src) != "pdf"))
    }

    /// Все ссылки работы: гиперссылки из файлов и адреса в тексте (в том числе из PDF и с фото).
    pub fn all_urls(&self) -> Vec<String> {
        let mut v = self.urls.clone();
        for u in super::links::find_in_text(&self.visible) {
            if !v.contains(&u) {
                v.push(u);
            }
        }
        v
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlagInfo {
    /// Observed comparisons, not a conclusion or an automatic penalty.
    pub list: Vec<(String, f64)>,

}

#[derive(Clone, Default)]
pub struct Workspace {
    pub tasks: Vec<TaskDoc>,
    pub sets: Vec<AssignmentSet>,
    pub works: Vec<Work>,
    /// Именованные фильтры хранятся с сессией: в поиске могут быть ФИО.
    pub review_presets: Vec<Json>,
    pub outcomes: HashMap<String, Outcome>,
    pub plag: Vec<(String, String, f64)>,
    /// Исключения текущего семестра для той же подсветки, что при поиске пар.
    pub comparison_ignored: HashMap<String, Arc<HashSet<u64>>>,
    /// Есть общий файл, но комплекты различаются. Это не доказательство списывания.
    pub shared_files: HashSet<String>,
    /// одинаковые работы напарников (одна работа пары, сданная двумя студентами)
    pub team_dups: Vec<(String, String)>,
    /// совпадения с архивом работ прошлых лет: id работы → [(чья работа, доля)]
    pub archive_hits: HashMap<String, Vec<(String, f64)>>,
    /// очередь, поставленная на паузу: продолжится по «Продолжить» (в том числе после перезапуска)
    pub paused: Vec<String>,
    /// очередь на паузе была «без кэша» (Проверить заново без кэша)
    pub paused_fresh: bool,
    pub checkpoint: super::recovery::Checkpoint,
    pub run_originals: HashMap<String, Option<Outcome>>,
}

pub struct Core {
    pub(super) friendly_errors: Mutex<super::friendly_errors::History>,
    pub data_dir: PathBuf,
    pub http: Arc<dyn HttpClient>,
    pub emit: Emitter,
    pub ws: Mutex<Workspace>,
    pub settings: Mutex<Json>,
    pub running: AtomicBool,
    pub run_transition: Mutex<()>,
    pub validation: Mutex<Json>,
    pub cancel: AtomicBool,
    pub llama_cancel: AtomicBool,
    /// «Пауза»: новые работы из очереди не берутся, начатые доделываются
    pub pause: AtomicBool,
    /// текущая проверка идёт без кэша результатов («проверить заново»)
    pub no_cache: AtomicBool,
    /// очередь идущей проверки: в неё можно добавлять и убирать работы на ходу
    #[cfg(not(feature = "journal-only"))]
    pub queue: Mutex<super::grader::RunQueue>,
    pub run_id: AtomicU64,
    pub event_seq: AtomicU64,
    /// токены текущей проверки: отправлено модели / получено от неё
    pub run_tokens_in: std::sync::atomic::AtomicI64,
    pub run_tokens_out: std::sync::atomic::AtomicI64,
    next_id: AtomicU64,
    restoring: AtomicBool,
    pub journal: Mutex<Journal>,
    pub(super) preview_only: bool,
    pub(super) profile: Mutex<super::app_mode::Mode>,
}

pub fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

pub(super) fn parent_name(p: &str) -> String {
    Path::new(p).parent().and_then(|x| x.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// «Лесовиков_стр2», «Лесовиков (3)», «Лесовиков-1» → «лесовиков»; «IMG_1234», «photo», «1» → "" (безымянное фото).
fn page_stem(p: &str) -> String {
    let stem = Path::new(p).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut t = stem.trim().to_string();
    loop {
        let before = t.clone();
        t = t.trim_end_matches(|c: char| c.is_ascii_digit() || " _-()[].,№#".contains(c)).to_string();
        for suf in ["страница", "стр", "лист", "page", "pg", "p", "фото", "photo", "img", "скрин", "screenshot"] {
            if t.ends_with(suf) && t.len() > suf.len() {
                t = t[..t.len() - suf.len()].to_string();
            }
        }
        if t == before {
            break;
        }
    }
    let t = t.trim().to_string();
    let generic = ["img", "image", "photo", "фото", "scan", "скан", "screenshot", "снимок", "скриншот", "whatsapp", "telegram", "pxl", "dsc", "dcim", "page", "страница", "стр", "без названия", "untitled", "изображение"];
    if t.chars().filter(|c| c.is_alphabetic()).count() < 2 || generic.iter().any(|g| t.starts_with(g)) {
        String::new()
    } else {
        t
    }
}

/// Добавляет распознанный с изображений текст в конец работы.
pub fn apply_transcript(w: &mut Work, texts: &[String]) {
    let n = texts.len();
    let mut t = String::new();
    for (i, x) in texts.iter().enumerate() {
        let src = w.pages.get(i).map(|p| p.src.clone()).unwrap_or_default();
        let label = if ext_of(&src) == "pdf" {
            format!("Страница {} из {} (скан PDF)", i + 1, n)
        } else if src == w.path && !docx::is_image(&src) {
            format!("Рисунок {} из {} в документе", i + 1, n)
        } else {
            format!("Изображение {} из {}: «{}»", i + 1, n, file_name(&src))
        };
        if n > 1 || !w.visible.trim().is_empty() {
            t.push_str(&format!("\n\n[{}]\n", label));
        }
        t.push_str(x.trim());
    }
    if w.visible.trim().is_empty() {
        t = t.trim_start().to_string();
    }
    w.visible.push_str(&t);
    w.marked.push_str(&t);
    w.transcript = t;
    w.transcribed = true;
    w.notes.retain(|x| !x.starts_with("Текст распознан") && !x.starts_with("Картинки внутри документа ("));
    w.notes.retain(|x| !x.starts_with("Картинки внутри документа не прочитаны"));
    w.notes.push(if w.embedded_pictures() {
        format!("Картинки внутри документа ({} шт.) описаны моделью и добавлены к тексту работы", n)
    } else {
        format!("Текст распознан с изображений ({} шт.) моделью — при спорной оценке сверьте с оригиналом", n)
    });
}

/// Таблицы, презентации и документы, вставленные внутрь файла Office (word/embeddings…).
/// Рисунок, извлечённый из PDF с текстом (а не страница скана).
pub fn is_pdf_figure(file: &str) -> bool {
    file.contains("-pdfimg-")
}

pub fn embedded_kinds(bytes: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if !bytes.starts_with(b"PK") {
        return out;
    }
    if let Ok(z) = super::zip::ZipArchive::open(bytes) {
        // схема, нарисованная фигурами, надписями, соединительными линиями или SmartArt, —
        // это тоже «схема», даже если файла draw.io нет
        let parts: Vec<String> = z
            .names()
            .into_iter()
            .filter(|n| *n == "word/document.xml" || (n.starts_with("ppt/slides/slide") && n.ends_with(".xml")) || (n.starts_with("xl/drawings/") && n.ends_with(".xml")))
            .map(|n| n.to_string())
            .collect();
        let shapes = parts.iter().any(|n| {
            let x = z.read_string(n).unwrap_or_default();
            ["<wps:wsp", "<wpg:wgp", "<wpc:wpc", "<v:rect", "<v:oval", "<v:line", "<v:group", "<v:roundrect", "<p:cxnSp", "<xdr:sp", "<xdr:cxnSp", "dgm:relIds"]
                .iter()
                .any(|m| x.contains(m))
        });
        if shapes {
            out.push(("drawio".to_string(), "фигуры или SmartArt в документе".to_string()));
        }
        for n in z.names() {
            if n.contains("/embeddings/") {
                let k = detect::file_kind(n);
                if ["word", "excel", "powerpoint"].contains(&k) && !out.iter().any(|(x, _): &(String, String)| x == k) {
                    out.push((k.to_string(), "вставлен в документ".to_string()));
                }
            }
        }
    }
    out
}

/// Все файлы в папке студента Moodle (в том числе те, что приложение не читает).
pub fn moodle_folder_files(path: &str) -> Vec<String> {
    let p = Path::new(path);
    let Some(dir) = p.parent() else { return Vec::new() };
    let dname = dir.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    if !dname.contains("_assignsubmission_") {
        return Vec::new();
    }
    std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|x| x.is_file() && x.as_path() != p).map(|x| x.to_string_lossy().to_string()).collect())
        .unwrap_or_default()
}

/// Другие файлы студента в его папке Moodle («Фамилия Имя_123_assignsubmission_file»).
pub fn moodle_siblings(path: &str) -> Vec<String> {
    let p = Path::new(path);
    let Some(dir) = p.parent() else { return Vec::new() };
    let dname = dir.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    if !dname.contains("_assignsubmission_") || super::moodle::parse_name(&dname).is_none() {
        return Vec::new();
    }
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|x| x.is_file() && x.as_path() != p && SUPPORTED.contains(&ext_of(&x.to_string_lossy()).as_str()))
                .map(|x| x.to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|x| natural_key(&file_name(x)));
    out
}

/// Делит найденные файлы на работы и присоединяемые к ним фото.
pub(super) fn group_pages(files: &[String], roots: &[String]) -> (Vec<String>, HashMap<String, Vec<String>>) {
    let mut dirs: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for f in files {
        let d = Path::new(f).parent().map(|x| x.to_path_buf()).unwrap_or_default();
        match dirs.iter_mut().find(|x| x.0 == d) {
            Some(x) => x.1.push(f.clone()),
            None => dirs.push((d, vec![f.clone()])),
        }
    }
    let mut mains = Vec::new();
    let mut attach: HashMap<String, Vec<String>> = HashMap::new();
    for (dir, list) in dirs {
        let (imgs, docs_all): (Vec<String>, Vec<String>) = list.into_iter().partition(|f| docx::is_image(f));
        // файлы одной работы с одинаковым именем: «Лесовиков_В5.docx» и «Лесовиков_В5.xlsx»
        let mut by_stem: Vec<(String, Vec<String>)> = Vec::new();
        for d in docs_all {
            let st = Path::new(&d).file_stem().map(|x| x.to_string_lossy().trim().to_lowercase()).unwrap_or_default();
            match by_stem.iter_mut().find(|g| g.0 == st) {
                Some(g) => g.1.push(d),
                None => by_stem.push((st, vec![d])),
            }
        }
        let mut docs: Vec<String> = Vec::new();
        for (_, mut g) in by_stem {
            if g.len() > 1 {
                let rank = |f: &String| match detect::file_kind(f) {
                    "word" => 0,
                    "pdf" => 1,
                    "powerpoint" => 2,
                    "excel" => 3,
                    _ => 4,
                };
                g.sort_by_key(|f| rank(f));
                let main = g.remove(0);
                attach.entry(main.clone()).or_default().extend(g);
                docs.push(main);
            } else {
                docs.extend(g);
            }
        }
        if imgs.is_empty() {
            mains.extend(docs);
            continue;
        }
        // папка студента внутри выбранной папки (а не сама выбранная папка)
        let sub = roots.iter().any(|r| {
            let r = Path::new(r);
            r.is_dir() && dir.starts_with(r) && dir != r
        });
        if docs.len() == 1 {
            attach.entry(docs[0].clone()).or_default().extend(imgs);
            mains.extend(docs);
            continue;
        }
        if docs.is_empty() && sub {
            let mut it = imgs.into_iter();
            if let Some(first) = it.next() {
                let rest: Vec<String> = it.collect();
                if !rest.is_empty() {
                    attach.insert(first.clone(), rest);
                }
                mains.push(first);
            }
            continue;
        }
        let doc_stems: Vec<(String, String)> = docs.iter().map(|d| (page_stem(d), d.clone())).collect();
        mains.extend(docs);
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for im in imgs {
            let st = page_stem(&im);
            if !st.is_empty() {
                if let Some((_, d)) = doc_stems.iter().find(|(s, _)| *s == st) {
                    attach.entry(d.clone()).or_default().push(im);
                    continue;
                }
                if let Some(g) = groups.iter_mut().find(|g| g.0 == st) {
                    g.1.push(im);
                    continue;
                }
            }
            groups.push((st, vec![im]));
        }
        for (_, g) in groups {
            let mut it = g.into_iter();
            if let Some(first) = it.next() {
                let rest: Vec<String> = it.collect();
                if !rest.is_empty() {
                    attach.insert(first.clone(), rest);
                }
                mains.push(first);
            }
        }
    }
    (mains, attach)
}

pub fn ext_of(p: &str) -> String {
    Path::new(p).extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// New installations use the native Evalvium profile directory. A recognized
/// existing profile (including a SQLite marker, a vault, or a redirect) is
/// opened *in place*. No startup rename, recursive copy, or deletion occurs.
pub fn default_data_dir() -> PathBuf {
    if let Some(p) = super::enterprise::profile() { return p; }
    if let Some(p) = portable_dir() { return p; }
    let dir = standard_data_dir();
    // The user's explicit relocation in Settings takes precedence over the
    // installer. Retain the pointer, even when the drive is disconnected.
    if moved_target(&dir).is_some() { return moved_dir(&dir).unwrap_or(dir); }
    installer_data_dir().unwrap_or(dir)
}

/// Valid absolute path from a persisted redirect; do not create it here.
fn moved_target(std_dir: &Path) -> Option<PathBuf> {
    read_pointer(&std_dir.join("moved_to.txt")).map(PathBuf::from).filter(|p| p.is_absolute())
}

pub(super) fn same_profile_path(a: &Path, b: &Path) -> bool {
    if a == b { return true; }
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) { if a == b { return true; } }
    #[cfg(windows)]
    { return a.to_string_lossy().replace('/', "\\").eq_ignore_ascii_case(&b.to_string_lossy().replace('/', "\\")); }
    #[cfg(not(windows))]
    false
}

/// Read-only exclusions; do not create/migrate any installed profile during
/// portable launch. Include every old and new standard root and each redirect.
#[allow(dead_code, reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode.")]
pub fn portable_exclusions() -> Vec<PathBuf> {
    profile_exclusion_paths(standard_profile_candidates(), installer_data_pointer())
}

#[allow(dead_code, reason = "Native deployment and isolated test fixtures") ]
fn profile_exclusion_paths(mut paths: Vec<PathBuf>, installer: Option<PathBuf>) -> Vec<PathBuf> {
    for dir in paths.clone() {
        if let Some(p) = moved_target(&dir) {
            if !paths.iter().any(|d| same_profile_path(d, &p)) { paths.push(p); }
        }
    }
    if let Some(p) = installer {
        if !paths.iter().any(|d| same_profile_path(d, &p)) { paths.push(p); }
    }
    paths
}

#[allow(dead_code, reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode.")]
pub fn legacy_portable_requested() -> bool {
    portable_parent().is_some_and(|p| portable_profile_requested(&p))
}

/// Текст файла-указателя: UTF-8 (с BOM или без) или UTF-16LE с BOM (так пишет установщик).
fn read_pointer(path: &Path) -> Option<String> {
    let b = std::fs::read(path).ok()?;
    let t = if b.len() >= 2 && b[0] == 0xFF && b[1] == 0xFE {
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).to_string()
    };
    let t = t.trim().trim_matches('\0').trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

/// Raw installer preference; it may have been written by an older installer.
fn installer_data_pointer() -> Option<PathBuf> {
    let exe = launch_executable()?;
    read_pointer(&exe.parent()?.join("data_location.txt")).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn selected_installer_dir(p: &Path, standard: &Path, candidates: &[PathBuf]) -> bool {
    // An installer may write a new default directory without initializing it.
    // That is not an explicit migration of an existing profile. Genuine custom
    // targets (even empty ones) remain the user's chosen installation location.
    !(profile_present(standard) && !same_profile_path(p, standard) && !profile_present(p)
        && candidates.iter().any(|d| same_profile_path(d, p)))
}

/// Existing user-selected installer location, never a new empty default that
/// would hide a recognized legacy profile.
pub fn installer_data_dir() -> Option<PathBuf> {
    let p = installer_data_pointer()?;
    let candidates = standard_profile_candidates();
    if !selected_installer_dir(&p, &choose_standard_profile(&candidates), &candidates) { return None; }
    if super::vault::create_profile_directory(&p).is_err() || !p.is_dir() { return None; }
    Some(p)
}

// A send grant is local to this principal and profile; it is not portable settings or chat data.
pub(super) const CHAT_SEND_CONSENT_FILE: &str = "chat-send-consent-v1.bin";
/// Что лежит в папке данных (для удаления приложения, когда папка выбрана вручную и в ней может быть чужое).
#[allow(dead_code, reason = "Вход установщика Windows из Tauri отсутствует у devserver")]
pub const DATA_ENTRIES: &[&str] = &[
    super::diagnostics::CONSENT, super::diagnostics::PANIC, super::diagnostics::PARSE,
    super::app_mode::PROFILE, "profile-mode.txt.tmp", "settings.json", "session.json", "session.json.tmp", "journal.json", "journal.json.tmp", "lessons.json", "remarks.json", "validation.json", "course-assist.json", "review-drafts.json", "vault.json", "vault.json.tmp", "vault-rotation.json", "vault-rotation.json.tmp",
    "journal-storage.sqlite3", "journal-storage.sqlite3-shm", "journal-storage.sqlite3-wal", "journal-storage.sqlite3-journal", "journal-storage.lock",
    "speed.json", "calibration.json", "data_dir.txt", "moved_to.txt", "app-icon.png", "results", "pages", "moodle", "imported", "undo", "backups",
    "archive", "fonts", "tasks_text", "llama.cpp", "updates", "открытые-файлы", "chat", CHAT_SEND_CONSENT_FILE, super::subject_runtime::EXECUTION_OPT_IN,
];

/// Физическое состояние SQLite (включая незавершённую миграцию) никогда
/// не копируется пофайлово. Для чтения/архива нужен логический снимок.
pub(super) fn sqlite_physical(name: &std::ffi::OsStr) -> bool {
    let n = name.to_string_lossy().to_ascii_lowercase();
    matches!(n.as_str(), "journal-storage.sqlite3" | "journal-storage.sqlite3-wal"
        | "journal-storage.sqlite3-shm" | "journal-storage.sqlite3-journal" | "journal-storage.lock")
        || n.starts_with("journal-storage-stage.")
}

fn sqlite_artifacts(dir: &Path, lock_counts: bool) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut d) => d.any(|e| e.map_or(true, |v| {
            let name = v.file_name();
            sqlite_physical(&name) && (lock_counts || name != "journal-storage.lock")
        })),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

fn profile_present(dir: &Path) -> bool {
    // A profile may be partially written or protected. Do not mask either
    // condition by choosing a new empty profile. A lock file alone is not data.
    [super::app_mode::PROFILE, "settings.json", "session.json", "journal.json", "vault.json", "vault-rotation.json",
     "course-assist.json", "review-drafts.json", "moved_to.txt", "data_dir.txt",
     "lessons.json", "remarks.json", "validation.json", "backups", "undo", "archive",
     "chat", "imported", "moodle", "fonts", "results"]
        .iter().any(|name| dir.join(name).try_exists().unwrap_or(true)) || sqlite_artifacts(dir, false)
}

/// Include old standard roots, but never claim an unrelated, empty directory
/// simply because its name matches. Explicitly selected custom locations are
/// handled as app-owned entries only, never as whole user directories.
#[allow(dead_code, reason = "Вход установщика Windows из Tauri отсутствует у devserver")]
pub(super) fn uninstall_data_dirs() -> Vec<(PathBuf, bool)> {
    profile_cleanup_dirs(&standard_profile_candidates(), installer_data_pointer())
}

fn profile_cleanup_dirs(roots: &[PathBuf], installer: Option<PathBuf>) -> Vec<(PathBuf, bool)> {
    let mut dirs = roots.iter().filter(|d| profile_present(d)).cloned().map(|d| (d, true)).collect::<Vec<_>>();
    for path in roots.iter().filter_map(|d| moved_target(d)).chain(installer) {
        if path.is_dir() && profile_present(&path)
            && !dirs.iter().any(|(dir, _)| same_profile_path(dir, &path)) {
            dirs.push((path, false));
        }
    }
    dirs
}

/// Удаление приложения: стандартные папки целиком, из выбранных вручную — только файлы приложения.
#[allow(dead_code, reason = "Вход установщика Windows из Tauri отсутствует у devserver")]
pub fn wipe_user_data() -> Vec<String> {
    let mut gone = Vec::new();
    for (d, whole) in uninstall_data_dirs() {
        if whole {
            if std::fs::remove_dir_all(&d).is_ok() {
                gone.push(d.to_string_lossy().to_string());
            }
            continue;
        }
        for e in DATA_ENTRIES {
            let p = d.join(e);
            let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { p.exists() && std::fs::remove_file(&p).is_ok() };
            if ok {
                gone.push(p.to_string_lossy().to_string());
            }
        }
        // папка опустела — убрать и её (если в ней что-то своё у пользователя — останется)
        let _ = std::fs::remove_dir(&d);
    }
    for k in super::vault::default_key_files() {
        if std::fs::remove_file(&k).is_ok() {
            gone.push(k.to_string_lossy().to_string());
        }
    }
    super::vault::clean_temp();
    gone
}

/// Check the current profile location first, then any historical candidates.
/// These lookups do not create or migrate a profile.
fn profile_candidates(native: &Path, alternate: Option<&Path>) -> Vec<PathBuf> {
    let alt = alternate.filter(|a| !same_profile_path(native, a));
    let mut paths = vec![native.join("evalvium")];
    if let Some(a) = alt { paths.push(a.join("evalvium")); }
    for base in alt.into_iter().chain(Some(native)) {
        paths.extend([base.join("proverka"), base.join("ru.pspu.proverka")]);
    }
    paths
}

fn standard_profile_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    { profile_candidates(&std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir), None) }
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        let legacy = xdg.or_else(|| home.as_ref().map(|h| h.join(".config")));
        #[cfg(target_os = "macos")]
        if let Some(h) = home {
            return profile_candidates(&h.join("Library/Application Support"), legacy.as_deref());
        }
        // Never create a predictable, shared /tmp profile with private data.
        profile_candidates(legacy.as_deref().unwrap_or_else(|| Path::new("/dev/null")), None)
    }
}

fn choose_standard_profile(candidates: &[PathBuf]) -> PathBuf {
    // If both independent real profiles exist, open Evalvium first. Never
    // combine them; the other profile remains available via explicit relocation.
    candidates.iter().find(|p| profile_present(p)).unwrap_or(&candidates[0]).clone()
}

/// Location of the running executable.
pub(super) fn launch_executable() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

pub(super) fn legacy_portable_parents() -> Vec<PathBuf> {
    let Some(exe) = launch_executable() else { return Vec::new() };
    let Some(dir) = exe.parent() else { return Vec::new() };
    // Historical profile lookup for the headless engine; never create a new
    // profile inside an archived bundle. This is not a desktop build target.
    #[cfg(target_os = "macos")]
    if let Some(parent) = dir.ancestors().find(|p|p.extension().and_then(|s|s.to_str())==Some("app")).and_then(Path::parent) {
        return vec![parent.join("Evalvium-Portable"), parent.join("Proverka-Portable")];
    }
    vec![dir.to_owned()]
}

fn portable_profile_requested(parent: &Path) -> bool {
    let data = parent.join("Данные");
    parent.join("portable.txt").exists()
        || [super::app_mode::PROFILE, "settings.json", "vault.json", "session.json", "journal.json"]
            .iter().any(|name| data.join(name).exists()) || sqlite_artifacts(&data, false)
}

pub(super) fn portable_parent() -> Option<PathBuf> {
    let candidates = legacy_portable_parents();
    candidates.iter().find(|p| portable_profile_requested(p)).or_else(|| candidates.first()).cloned()
}

/// Standard profile root (before a user-selected relocation/portable mode).
pub fn standard_data_dir() -> PathBuf {
    choose_standard_profile(&standard_profile_candidates())
}

/// Resolve a usable saved relocation. Keep the existing fallback to the same
/// standard root when the external drive is unavailable; never erase its pointer.
pub fn moved_dir(std_dir: &Path) -> Option<PathBuf> {
    let p = moved_target(std_dir)?;
    if same_profile_path(&p, std_dir) { return None; }
    // A disconnected/moved device is not a request to create a blank profile.
    p.is_dir().then_some(p)
}

/// Older unisolated portable mode, with the original user-chosen data layout.
pub fn portable_dir() -> Option<PathBuf> {
    if let Some(p) = super::enterprise::profile() { return Some(p); }
    let dir = portable_parent()?;
    let d = dir.join("Данные");
    if portable_profile_requested(&dir) {
        let _ = super::vault::create_profile_directory(&d);
        Some(d)
    } else { None }
}

/// Стандартный путь из диалога и расширенный путь от Windows canonicalize
/// могут обозначать один диск/UNC. Сравниваем компоненты, не текст подстроки;
/// прочие пространства имён устройств не считаем эквивалентными.
fn profile_tail<'a>(path: &'a Path, root: &Path) -> Option<&'a Path> {
    if let Ok(tail) = path.strip_prefix(root) { return Some(tail); }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let (mut child, mut parent) = (path.components(), root.components());
        if let (Some(Component::Prefix(a)), Some(Component::Prefix(b))) = (child.next(), parent.next()) {
            let aliases = match (a.kind(), b.kind()) {
                (Prefix::Disk(x), Prefix::VerbatimDisk(y)) | (Prefix::VerbatimDisk(x), Prefix::Disk(y)) => x.eq_ignore_ascii_case(&y),
                (Prefix::UNC(a, b), Prefix::VerbatimUNC(c, d)) | (Prefix::VerbatimUNC(a, b), Prefix::UNC(c, d)) => a == c && b == d,
                _ => false,
            };
            if aliases && parent.all(|c| child.next() == Some(c)) { return Some(child.as_path()); }
        }
    }
    None
}

/// Перенос профиля меняет только известные ссылки на файлы. Ни критерий/отзыв,
/// ни соседняя папка с таким же началом имени не принадлежат переносимым данным.
fn profile_document(text: &str, data_dir: &Path) -> Result<Json, String> {
    let mut doc = json::parse(text)?;
    let mut old_dirs = Vec::new();
    if let Ok(old) = std::fs::read_to_string(data_dir.join("data_dir.txt")) {
        let old = Path::new(old.trim());
        if old.is_absolute() && old != data_dir {
            old_dirs.push(old.to_owned());
        }
    }
    if let Some(parent) = data_dir.parent() {
        let legacy = parent.join("ru.pspu.proverka");
        if legacy != data_dir && !legacy.join("session.json").try_exists().unwrap_or(true) {
            old_dirs.push(legacy);
        }
    }
    let rebase = |field: &mut Json| {
        let Json::Str(value) = field else { return };
        let path = Path::new(value.as_str());
        let Some(tail) = old_dirs.iter().find_map(|old| profile_tail(path, old)) else { return };
        if tail.components().any(|c| c == std::path::Component::ParentDir) { return; }
        let target = if tail.as_os_str().is_empty() { data_dir.to_owned() } else { data_dir.join(tail) };
        *value = target.to_string_lossy().into_owned();
    };
    for section in ["tasks", "works"] {
        if let Some(Json::Arr(rows)) = doc.get_mut(section) {
            for row in rows {
                if let Some(p) = row.get_mut("path") { rebase(p); }
                if let Some(Json::Arr(files)) = row.get_mut("sources") {
                    files.iter_mut().for_each(rebase);
                }
                if let Some(p) = row.get_mut("outcome").and_then(|o| o.get_mut("path")) { rebase(p); }
            }
        }
    }
    if let Some(p) = doc.get_mut("backup").and_then(|b| b.get_mut("dir")) { rebase(p); }
    if let Some(llama) = doc.get_mut("llama") {
        for name in ["bin_dir", "models_dir"] {
            if let Some(p) = llama.get_mut(name) { rebase(p); }
        }
        if let Some(Json::Arr(files)) = llama.get_mut("selected") {
            files.iter_mut().for_each(rebase);
        }
    }
    Ok(doc)
}

impl Core {
    pub fn new(data_dir: PathBuf, http: Arc<dyn HttpClient>, emit: Emitter) -> Arc<Core> {
        let _ = super::vault::create_profile_directory(&data_dir);
        let exe = std::env::current_exe().ok();
        let profile = super::app_mode::Mode::startup(&data_dir, exe.as_deref().and_then(Path::parent));
        // шифрование персональных данных (152-ФЗ): ключ, расшифрованные копии, старые файлы
        super::vault::init(&data_dir);
        super::vault::clean_temp();
        let saved = std::fs::read_to_string(data_dir.join("settings.json")).ok().and_then(|t| profile_document(&t, &data_dir).ok()).unwrap_or(Json::Null);
        // в сохранённом списке направлений ещё нет школы — добавляем один раз
        let legacy_credentials = settings::has_credentials(&saved);
        let saved = {
            let mut sv = if super::vault::is_locked_in(&data_dir) { settings::locked_settings(&saved) } else { settings::open_disk_settings(saved) };
            if !sv.is_null() && !sv.get("programs_school").bool_or(false) {
                let mut list = sv.get("programs").str_list();
                if !list.is_empty() {
                    for (i, x) in ["Школа (1–4 класс)", "Школа (5–9 класс)", "Школа (10–11 класс)"].iter().enumerate() {
                        if !list.iter().any(|p| p == x) {
                            list.insert(i, x.to_string());
                        }
                    }
                    sv.set("programs", list);
                }
                sv.set("programs_school", true);
            }
            // окно первого запуска — только для новой установки, у кого настройки уже есть, его не показываем
            if !sv.is_null() && sv.get("onboarded").is_null() {
                sv.set("onboarded", true);
            }
            // оценки в журнал теперь записываются только кнопкой — один раз выключаем автозапись
            if !sv.is_null() && !sv.get("journal_manual").bool_or(false) {
                sv.set("journal_auto", false);
                sv.set("journal_manual", true);
            }
            sv
        };
        let st = settings::merge_profile(&saved);
        let data_dir_for_journal = data_dir.clone();
        let core = Self::bare(data_dir, http, emit, st, Journal::load_at_startup(&data_dir_for_journal), profile, false);
        if legacy_credentials && !super::vault::is_locked_in(&core.data_dir) {
            core.save_settings();
        }
        core.migrate_backup_credentials();
        core.load_session();
        // где лежат данные сейчас — чтобы после переезда (другая буква флешки) поправить пути
        if !cfg!(feature = "journal-only") && !core.restoring.load(Ordering::SeqCst) && std::fs::read_to_string(core.data_dir.join("data_dir.txt")).map(|t| t.trim() != core.data_dir.to_string_lossy()).unwrap_or(true) {
            core.save_session();
            core.save_settings();
            let _ = std::fs::write(core.data_dir.join("data_dir.txt"), core.data_dir.to_string_lossy().as_bytes());
        }
        // правила оценки могли поменяться (новая версия, присоединённые файлы) —
        // пересчитываем итог уже проверенных работ по сохранённому ответу модели
        // При первом открытии сессии список совпадений ещё не восстановлен.
        // Пересчёт без него снимал требование сверки одинаковых комплектов.
        #[cfg(not(feature = "journal-only"))]
        core.compute_plagiarism_inner(false);
        if !core.restoring.load(Ordering::SeqCst) {
            #[cfg(not(feature = "journal-only"))]
            if !super::vault::is_locked_in(&core.data_dir) {
                if let Err(e) = super::chat::store::prune(&core) { core.log(&format!("История диалогов: {e}")); }
            }
            core.backup_daily();
            // «Отменить» живёт до перезапуска: после него удалённые файлы Moodle уже не нужны
            let journal_access = core.ensure_backup_scope().is_ok();
            if journal_access {
                if let Err(e) = core.tidy_startup_undo() {
                    core.log(&format!("Не удалось проверить снимок для отмены: {e}"));
                }
            }
            core.cleanup_moodle();
            let migrated = if journal_access { super::vault::migrate(&core.data_dir) } else { 0 };
            if migrated > 0 {
                core.log(&format!("Зашифровано файлов с персональными данными: {}", migrated));
            }
        }
        if super::vault::is_locked() {
            core.log("Данные зашифрованы, а ключ не открылся. Настройки → Приватность и шифрование → «Открыть данные».");
        }
        core
    }

    fn bare(data_dir: PathBuf, http: Arc<dyn HttpClient>, emit: Emitter, st: Json, journal: Journal, profile: super::app_mode::Mode, preview_only: bool) -> Arc<Self> {
        Arc::new(Core {
            friendly_errors: Mutex::new(super::friendly_errors::History::default()),
            data_dir,
            http,
            emit,
            ws: Mutex::new(Workspace::default()),
            settings: Mutex::new(st),
            profile: Mutex::new(profile),
            running: AtomicBool::new(false),
            run_transition: Mutex::new(()),
            validation: Mutex::new(Json::obj()),
            #[cfg(not(feature = "journal-only"))]
            queue: Mutex::new(super::grader::RunQueue::default()),
            run_id: AtomicU64::new(0),
            event_seq: AtomicU64::new(0),
            run_tokens_in: std::sync::atomic::AtomicI64::new(0),
            run_tokens_out: std::sync::atomic::AtomicI64::new(0),
            cancel: AtomicBool::new(false),
            llama_cancel: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            no_cache: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            restoring: AtomicBool::new(true),
            journal: Mutex::new(journal),
            preview_only,
        })
    }

    /// Только для разрешённых локальных пересчётов. Ни записи, ни событий, ни запуска хранилища.
    pub(super) fn preview_copy(&self) -> Arc<Self> {
        let mut journal = self.journal.lock().unwrap_or_else(|e| e.into_inner()).clone();
        journal.preview_only = true;
        let copy = Self::bare(self.data_dir.clone(), self.http.clone(), Arc::new(|_, _| {}), self.settings(), journal, self.app_mode(), true);
        *copy.ws.lock().unwrap_or_else(|e| e.into_inner()) = self.ws.lock().unwrap_or_else(|e| e.into_inner()).clone();
        copy
    }

    /// Ключ открыт (код восстановления или файл ключа): перечитать работы и журнал.
    /// Блокировка паролем: работы, журнал и результаты убираются из памяти (на диске
    /// они остаются зашифрованными); сохранение сессии выключено до ввода пароля —
    /// иначе пустая сессия затёрла бы настоящую.
    pub fn forget_data(&self) {
        self.friendly_errors.lock().unwrap_or_else(|e|e.into_inner()).clear();
        {
            let mut st = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            let mut redacted = settings::locked_settings(&st);
            // Do not invoke the credential store on a locked screen.
            if let Some(disk) = std::fs::read_to_string(self.data_dir.join("settings.json")).ok().and_then(|s| json::parse(&s).ok()) {
                if let Some(blob) = disk.get("protected_service_credentials").as_str() { redacted.set("protected_service_credentials", blob); }
            }
            *st = redacted;
        }
        #[cfg(not(feature="journal-only"))]
        super::semantic_compare::invalidate(self);
        self.restoring.store(true, Ordering::SeqCst);
        #[cfg(not(feature="journal-only"))]
        super::chat::invalidate(self);
        *self.ws.lock().unwrap_or_else(|e| e.into_inner()) = Workspace::default();
        *self.journal.lock().unwrap_or_else(|e| e.into_inner()) = Journal::default();
    }

    pub(super) fn ensure_loaded(&self) -> Result<(), String> {
        if self.restoring.load(Ordering::SeqCst) || super::vault::is_locked_in(&self.data_dir) {
            return Err("Сначала откройте хранилище и восстановите сессию.".into());
        }
        Ok(())
    }

    pub fn reload_after_unlock(&self) {
        {
            let mut st = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            *st = settings::open_disk_settings(st.clone());
        }
        self.restoring.store(true, Ordering::SeqCst);
        *self.journal.lock().unwrap_or_else(|e| e.into_inner()) = Journal::load(&self.data_dir);
        self.load_session();
        #[cfg(not(feature = "journal-only"))]
        self.compute_plagiarism_inner(false);
        if !self.restoring.load(Ordering::SeqCst) {
            super::vault::migrate(&self.data_dir);
            #[cfg(not(feature="journal-only"))]
            if let Err(e)=super::chat::store::prune(self){self.log(&format!("История диалогов: {e}"));}
        }
    }

    /// Удалить из папки `moodle` файлы, которые больше не нужны ни одной работе
    /// (и тем, что вернёт «Отменить»), а также опустевшие папки.
    pub fn cleanup_moodle(&self) {
        // данные не открылись — список работ пуст, и «лишними» оказались бы все файлы
        if super::vault::is_locked() {
            return;
        }
        self.cleanup_files();
    }

    /// Убрать из папки данных всё, на что больше ничего не ссылается: распакованные ответы
    /// Moodle, фото и страницы сканов (с распознанным текстом), импортированные файлы,
    /// задания с фото — и опустевшие папки. Файлы состояния для «Отменить» сохраняются.
    pub fn cleanup_files(&self) {
        // В журнале незагруженная сессия не означает, что исходники больше не нужны.
        if cfg!(feature = "journal-only") { return; }
        if self.restoring.load(Ordering::SeqCst) || super::vault::is_locked_in(&self.data_dir) {
            return;
        }
        let mut keep: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        let mut hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
        {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            for w in &ws.works {
                // У неоткрытого комплекта ещё нет хешей связанных страниц.
                // Не удалять кэш и сопутствующие файлы до восстановления связи.
                if !w.unavailable.is_empty() && std::iter::once(&w.path).chain(&w.sources)
                    .any(|path| Path::new(path).starts_with(&self.data_dir)) {
                    return;
                }
                keep.insert(PathBuf::from(&w.path));
                hashes.insert(format!("{:016x}", w.hash));
                for s in &w.sources {
                    keep.insert(PathBuf::from(s));
                }
                for pg in &w.pages {
                    keep.insert(PathBuf::from(&pg.file));
                    keep.insert(PathBuf::from(&pg.src));
                    hashes.insert(format!("{:016x}", pg.hash));
                }
            }
            for t in &ws.tasks {
                keep.insert(PathBuf::from(&t.path));
            }
        }
        // состояние до последнего удаления («Отменить»): его файлы и страницы не трогаем
        if let Some(doc) = super::vault::read_to_string(self.data_dir.join("undo").join("session.json")).ok().and_then(|t| json::parse(&t).ok()) {
            let mut files: Vec<String> = Vec::new();
            for w in doc.get("works").as_arr() {
                files.push(w.get("path").str_or(""));
                files.extend(w.get("sources").str_list());
            }
            for t in doc.get("tasks").as_arr() {
                files.push(t.get("path").str_or(""));
            }
            for f in files {
                if let Ok(b) = super::vault::read(&f) {
                    hashes.insert(format!("{:016x}", fnv(&b)));
                }
                keep.insert(PathBuf::from(f));
            }
        }
        fn walk(dir: &Path, keep: &dyn Fn(&Path) -> bool) -> bool {
            // true — папка опустела
            let Ok(rd) = std::fs::read_dir(dir) else { return false };
            let mut empty = true;
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if walk(&p, keep) {
                        let _ = std::fs::remove_dir(&p);
                    } else {
                        empty = false;
                    }
                } else if keep(&p) {
                    empty = false;
                } else if std::fs::remove_file(&p).is_err() {
                    empty = false;
                }
            }
            empty
        }
        let by_path = |p: &Path| keep.contains(p);
        for sub in ["moodle", "imported", "tasks_text"] {
            let root = self.data_dir.join(sub);
            if root.is_dir() && walk(&root, &by_path) {
                let _ = std::fs::remove_dir(&root);
            }
        }
        // фото и страницы: имя начинается с хэша исходного файла или страницы
        let pages = self.data_dir.join("pages");
        if pages.is_dir() {
            let by_hash = |p: &Path| {
                keep.contains(p) || p.file_name().map(|n| n.to_string_lossy().chars().take(16).collect::<String>()).map(|h| hashes.contains(&h)).unwrap_or(false)
            };
            walk(&pages, &by_hash);
        }
    }

    pub fn settings(&self) -> Json {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn new_id(&self, prefix: &str) -> String {
        format!("{}{}", prefix, self.next_id.fetch_add(1, Ordering::SeqCst))
    }

    pub fn log(&self, line: &str) {
        (self.emit)("log", Json::obj().with("t", now_s()).with("line", line).to_string());
    }

    // -------------------------------------------------------------- загрузка

    /// Раскрывает папки в список файлов поддерживаемых форматов.
    pub fn expand(paths: &[String]) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        fn walk(dir: &Path, depth: usize, out: &mut Vec<(String, Option<String>)>) {
            if depth > 6 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if name.starts_with("~$") || name.starts_with('.') {
                    continue;
                }
                if p.is_symlink() { continue; }
                if p.is_dir() {
                    if skip_dir(&name) {
                        continue;
                    }
                    walk(&p, depth + 1, out);
                } else if SUPPORTED.contains(&ext_of(&p.to_string_lossy()).as_str()) {
                    out.push((p.to_string_lossy().to_string(), None));
                }
            }
        }
        for p in paths {
            let pb = PathBuf::from(p);
            if pb.is_dir() {
                walk(&pb, 0, &mut out);
            } else if pb.is_file() {
                out.push((p.clone(), None));
            }
        }
        out
    }

}

/// Папки, в которых не бывает заданий и работ: лекции, тесты, справочные материалы,
/// а также отмеченные преподавателем как неиспользуемые.
fn skip_dir(name: &str) -> bool {
    let l = name.to_lowercase().replace('ё', "е");
    // «-ПР4…» — так преподаватель помечает отключённую работу
    l.starts_with('-')
        || ["банк информации", "лекци", "тестирован", "литератур", "не использует", "архив", "старое"].iter().any(|k| l.contains(k))
        || l == "old"
}

/// Для программ и ячеек ноутбука отступы, пустые строки и разметка являются частью работы.
pub(super) fn work_text(path: &str, bytes: &[u8], ex: &docx::Extracted) -> String {
    let ext = ext_of(path);
    if matches!(ext.as_str(), "html" | "htm") {
        // Preserve the rendered task text and make submitted HTML markup inspectable as data.
        let raw = text::decode_bytes(bytes);
        format!("{}\n\nИсходный HTML (код не выполнялся):\n{}", ex.visible(), raw)
    } else if super::source::supported(&ext) { ex.marked.clone() } else { ex.visible() }
}

fn work_has_partial_visuals(w: &Work) -> bool {
    super::legacy::work_has_legacy(w) || std::iter::once(&w.path).chain(w.sources.iter()).any(|p| matches!(ext_of(p).as_str(), "ods" | "odp" | "odt" | "rtf" | "svg" | "odg" | "vsdx" | "xmind" | "ipynb"))
}

/// Разбор одного файла; паника в разборщике не роняет загрузку остальных.
pub fn extract_safe(p: &str, bytes: &[u8]) -> Result<docx::Extracted, String> {
    #[cfg(test)]
    let result = extract_document(p, bytes);
    #[cfg(not(test))]
    let result = super::parser_worker::extract(p, bytes);
    if result.is_err() { super::diagnostics::parser_error(); } else {let _=super::meta::prime(p,bytes);}
    result
}

pub(super) fn extract_document(p: &str, bytes: &[u8]) -> Result<docx::Extracted, String> {
    if super::raster_import::is_tiff(p) {
        let pages = super::raster_import::tiff_dimensions(bytes)?.len();
        return Ok(docx::Extracted { images:pages, needs_images:true, ..Default::default() });
    }
    if super::raster_import::is_avif(p) { super::raster_import::avif_dimensions(bytes)?; }
    std::panic::catch_unwind(|| {
        let ext = ext_of(p);
        if matches!(ext.as_str(), "html" | "htm") { return Ok(docx::from_html(&super::source::checked_text(bytes)?)); }
        if super::source::supported(&ext) { return super::source::extract(&ext, bytes); }
        match ext.as_str() {
            "drawio" => super::drawio::extract(bytes),
            "svg" | "odg" | "vsdx" | "xmind" => super::drawio::external_extract(p, bytes),
            "rtf" => super::rtf::extract(bytes),
            "csv" | "tsv" => super::docview::csv_extract(p, bytes),
            t @ ("ods" | "odp") => super::open_formats::extract(t, bytes),
            "doc" | "xls" | "ppt" => super::legacy::extract(p, bytes),
            _ => Ok(docx::extract(p, bytes)),
        }
    }).map_err(|e| {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        format!("{}: не удалось прочитать файл{}", file_name(p), if msg.is_empty() { String::new() } else { format!(" ({})", msg) })
    })?
}

/// Направление, если оно есть в пути к файлу: «…\СПО-9\Задания\…» → «СПО-9».
pub fn program_in_path(path: &str, programs: &[String]) -> Option<String> {
    let comps: Vec<String> = Path::new(path).components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    programs.iter().find(|p| {
        let pl = p.to_lowercase();
        !pl.is_empty() && comps.iter().any(|c| c == &pl || c.starts_with(&format!("{} ", pl)) || c.starts_with(&format!("{}_", pl)))
    }).cloned()
}

/// Метаданные файла задания при восстановлении сессии: (вид, для кого, код, семестр).
pub type TaskMeta = HashMap<String, (String, String, String, String)>;

impl Core {

    // -------------------------------------------------------------- сессия


    // -------------------------------------------------------------- снимки для интерфейса

    pub fn work_json(&self, ws: &Workspace, w: &Work, with_text: bool) -> Json {
        self.work_json_indexed(ws, w, with_text, None)
    }

    fn work_json_indexed(&self, ws: &Workspace, w: &Work, with_text: bool, posted: Option<&journal::PostedColumns>) -> Json {
        let set = self.set_for_work(ws, w);
        let scan = self.scan(ws, w);
        let outcome = ws.outcomes.get(&w.id);
        let want_period = crate::engine::edition::FULL && matches!(w.semester.as_str(), "1 семестр" | "2 семестр")
            && outcome.is_some_and(|o| o.journal_grade().is_some())
            && self.app_mode() == crate::engine::app_mode::Mode::Full;
        let (period, deadline) = self.work_period_and_deadline(w, set, want_period, posted);
        let mut o = Json::obj()
            .with("id", w.id.as_str())
            .with("name", w.name.as_str())
            .with("path", w.path.as_str())
            .with("group", w.group.as_str())
            .with("semester", w.semester.as_str())
            .with("free_check", w.free_check())
            .with("free_rubric", self.free_rubric(w))
            .with("free_note", w.free_note.clone())
            .with("review_tags", w.review_tags.clone())
            .with("assignment", if w.free_check() { Some(FREE_LABEL.to_string()) } else { set.map(|s| s.code.clone()) })
            .with("assignment_id", set.map(|s| s.id.clone()))
            .with("assignment_scope", set.map(|s| s.scope.clone()))
            .with("assignment_has_key", set.map(|s| s.has_key()).unwrap_or(false))
            .with("program", self.program_of(&w.group))
            .with("assignment_foreign", set.map(|s| w.assignment.is_none() && !self.set_fits(s, &w.group, &self.program_of(&w.group))).unwrap_or(false))
            .with("assignment_manual", w.assignment.clone())
            .with("confirmed_student", w.confirmed_student)
            .with("deadline", w.deadline)
            .with("deadline_plan", if w.deadline == 0 { deadline } else { 0 })
            .with("submitted_at", w.submitted_at(&self.data_dir))
            .with("late", { let mut w2 = w.clone(); w2.deadline = deadline; w2.late(&self.data_dir).is_some() })
            .with("variant", scan.variant_shown())
            .with("variant_checked", scan.variant_used.clone())
            .with("variant_source", scan.variant_source.as_str())
            .with("variant_notes", scan.variant_notes.clone())
            .with("variant_in_text", scan.variant_in_text.clone())
            .with("variant_in_name", scan.variant_in_name.clone())
            .with("words", scan.word_count)
            .with("images", w.images)
            .with("hidden_count", w.hidden.len())
            .with("notes", w.notes.clone())
            .with("needs_pdf", w.needs_pdf && w.unavailable.is_empty())
            .with("pages", w.pages.len())
            .with("links", w.all_urls())
            .with("transcribed", w.transcribed)
            .with("pdf_scan", w.pages.iter().any(|p| p.src == w.path && ext_of(&p.src) == "pdf"))
            .with("doc_photos", w.pages.iter().any(|p| p.src == w.path && !docx::is_image(&p.src) && ext_of(&p.src) != "pdf"))
            .with("prep", Json::Arr(w.pages.iter().enumerate().filter(|(_, p)| !p.ready).map(|(i, p)| Json::obj().with("i", i).with("name", file_name(&p.src).as_str())).collect()))
            .with("sources", Json::Arr(w.sources.iter().map(|x| Json::from(file_name(x))).collect()))
            .with("source_paths", w.sources.clone())
            .with("shared_files", ws.shared_files.contains(&w.id))
            // когда сохранён каждый файл работы (для Moodle — время из архива): видно, какой из одноимённых новее
            .with(
                "file_times",
                Json::Arr(
                    std::iter::once(&w.path)
                        .chain(w.sources.iter())
                        .map(|p| {
                            let m = std::fs::metadata(p).ok();
                            let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
                            Json::obj().with("path", p.as_str()).with("mtime", t).with("size", m.map(|m| m.len() as i64).unwrap_or(0))
                        })
                        .collect(),
                ),
            )
            .with("missing_files", scan.missing_files.clone())
            .with("required_files", scan.required_files.clone())
            .with("excel_findings", scan.excel_findings.clone())
            .with("excel_ok", scan.excel_ok.clone())
            .with("file_meta", scan.file_meta.clone())
            .with("pdf_sources", Json::Arr(w.pending_pdf.iter().enumerate().map(|(i, x)| Json::obj().with("i", i).with("name", file_name(x).as_str())).collect()))
            .with("strong", scan.strong_count())
            .with("evidence_count", scan.evidence.len())
            .with("ai_observations", scan.evidence.iter().filter(|e| matches!(e.kind.as_str(), "marker" | "style" | "style_jump" | "placeholder" | "prompt_leak")).count())
            .with("assignment_text_observations", scan.evidence.iter().filter(|e| matches!(e.kind.as_str(), "leak" | "hidden_copy")).count())
            .with("size", w.size);
        if with_text {
            o.set("text", w.visible.as_str());
            o.set("photo_revision",&w.revision);
            o.set("page_list", Json::Arr(w.pages.iter().enumerate().map(|(i, p)| Json::obj().with("i", i).with("name", file_name(&p.src).as_str()).with("src", p.src.as_str()).with("ext", ext_of(&p.file).as_str()).with("editable",super::photo_edit::editable(p)).with("prepared",super::photo_edit::reference(p).is_some()).with("page_key",format!("{:016x}",p.hash))).collect()));
            o.set("hidden", w.hidden.clone());
            o.set("scan", scan.to_json());
            o.set(
                "plag",
                Json::Arr(
                    ws.plag
                        .iter()
                        .filter_map(|(a, b, s)| {
                            let other = if a == &w.id { b } else if b == &w.id { a } else { return None };
                            let x = ws.works.iter().find(|x| &x.id == other)?;
                            Some(Json::obj().with("id", x.id.as_str()).with("exact",w.same_files_as(x)).with("name", format!("{}{}", if x.group.is_empty() { String::new() } else { format!("{}/", x.group) }, x.name)).with("score", (s * 100.0).round()))
                        })
                        .collect(),
                ),
            );
        }
        let (authors, in_roster) = self.authors(ws, w);
        o.set("student", authors.join(" и "));
        o.set("authors", authors.clone());
        o.set("student_in_roster", in_roster);
        let twin: Vec<String> = ws
            .team_dups
            .iter()
            .filter_map(|(a, b)| if a == &w.id { Some(b) } else if b == &w.id { Some(a) } else { None })
            .filter_map(|id| ws.works.iter().find(|x| &x.id == id).map(|x| x.name.clone()))
            .collect();
        o.set("team_twin", twin);
        o.set(
            "archive_hits",
            Json::Arr(ws.archive_hits.get(&w.id).map(|v| v.iter().map(|(l, sc)| Json::obj().with("who", l.as_str()).with("score", *sc)).collect()).unwrap_or_default()),
        );
        if let Some(term) = period { o.set("journal_semester", term); }
        let finished = match ws.run_originals.get(&w.id) {
            Some(original) => original.as_ref(),
            None => outcome,
        };
        let mut data = finished.cloned().unwrap_or_default().to_json(&w.id, &w.path);
        if let Some(result) = finished {
            data.set("review", result.review_reasons());
        }
        if let Some(live) = outcome.filter(|_| ws.run_originals.contains_key(&w.id)) {
            data.set("status", live.status.as_str());
            data.set("phase", live.phase.as_str());
            data.set("message", live.message.as_str());
            data.set("log", live.log.clone());
            data.set("tokens_in", live.tokens_in);
            data.set("tokens_out", live.tokens_out);
        }
        o.set("stale_grade", !w.past_grades.is_empty() && data.get("final_grade").is_null());
        o.set("source_unavailable", !w.unavailable.is_empty());
        o.set("review_passport_count",w.passports.len());
        o.set("prior_grades", Json::Arr(w.past_grades.iter().map(|g| g.get("grade").clone()).collect()));
        o.set("outcome", data);
        o
    }

    #[cfg(feature = "journal-only")]
    pub fn state_json(&self) -> Json {
        let (read_error, save_error, semesters) = {
            let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
            let names = j.sem_periods.iter().map(|p| &p.name)
                .chain(j.topics.values().flat_map(|m| m.values().map(|t| &t.semester)))
                .filter(|s| !s.is_empty()).cloned().collect::<std::collections::BTreeSet<_>>();
            (j.read_error.clone(), j.save_error.clone(), names.into_iter().collect::<Vec<_>>())
        };
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        Json::obj().with("semesters", semesters)
            .with("journal_read_error", read_error).with("journal_save_error", save_error)
            .with("vault_locked", super::vault::is_locked_in(&self.data_dir))
            .with("vault_pw", super::vault::has_password()).with("vault_shown", super::vault::recovery_shown())
            .with("tasks", Json::arr()).with("sets", Json::arr()).with("works", Json::arr())
            .with("plag", Json::arr()).with("paused", Json::arr()).with("running", false)
            .with("settings", self.public_settings()).with("groups", self.groups_json(&ws))
            .with("data_dir", self.data_dir.to_string_lossy().to_string())
    }

    #[cfg(not(feature = "journal-only"))]
    pub fn state_json(&self) -> Json {
        let queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let mut tasks = Json::arr();
        for t in &ws.tasks {
            tasks.push(
                Json::obj()
                    .with("id", t.id.as_str())
                    .with("name", t.name.as_str())
                    .with("path", t.path.as_str())
                    .with("kind", t.kind.as_str())
                    .with("code", t.code.as_str())
                    .with("needs_pdf", t.needs_pdf && t.marked.trim().is_empty())
                    .with("semester", t.semester.as_str())
                    .with("scope", t.scope.as_str())
                    .with("hidden_count", docx::hidden_of(&t.marked).len())
                    .with("chars", t.marked.chars().count()),
            );
        }
        let sets = Json::Arr(ws.sets.iter().map(|s| s.to_json(false)).collect());
        let posted = (crate::engine::edition::FULL && ws.works.iter().any(|w| matches!(w.semester.as_str(), "1 семестр" | "2 семестр"))
            && self.app_mode() == crate::engine::app_mode::Mode::Full)
            .then(|| Self::posted_columns(&self.journal.lock().unwrap_or_else(|e| e.into_inner())));
        let works = Json::Arr(ws.works.iter().map(|w| self.work_json_indexed(&ws, w, false, posted.as_ref())).collect());
        let plag = Json::Arr(
            ws.plag
                .iter()
                .map(|(a, b, s)| Json::obj().with("a", a.as_str()).with("b", b.as_str()).with("score", (s * 100.0).round()))
                .collect(),
        );
        let (read_error, save_error, semesters) = {
            let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
            let names = j.sem_periods.iter().map(|p| &p.name)
                .chain(j.topics.values().flat_map(|m| m.values().map(|t| &t.semester)))
                .filter(|s| !s.is_empty()).cloned().collect::<std::collections::BTreeSet<_>>();
            (j.read_error.clone(), j.save_error.clone(), names.into_iter().collect::<Vec<_>>())
        };
        let settings = self.public_settings();
        Json::obj()
            .with("semesters", semesters)
            .with("free_templates", super::free_rubric::catalog())
            .with("journal_read_error", read_error)
            .with("journal_save_error", save_error)
            .with("tasks", tasks)
            .with("sets", sets)
            .with("works", works)
            .with("review_presets", if settings.get("blind_review").bool_or(false) { Vec::new() } else { ws.review_presets.clone() })
            .with("vault_locked", super::vault::is_locked_in(&self.data_dir))
            .with("session_recovery_failed", self.restoring.load(Ordering::SeqCst) && !super::vault::is_locked_in(&self.data_dir))
            .with("vault_pw", super::vault::has_password())
            .with("vault_shown", super::vault::recovery_shown())
            .with("plag", plag)
            .with("running", self.running.load(Ordering::SeqCst))
            .with("run_id", self.run_id.load(Ordering::SeqCst))
            .with("run_seq", self.event_seq.load(Ordering::SeqCst))
            .with("run_done", queue.done)
            .with("run_total", queue.total)
            .with("run_batch", queue.batch).with("run_pass", queue.pass.clone())
            .with("run_tokens_in", self.run_tokens_in.load(Ordering::SeqCst))
            .with("run_tokens_out", self.run_tokens_out.load(Ordering::SeqCst))
            .with("pausing", self.pause.load(Ordering::SeqCst) && self.running.load(Ordering::SeqCst))
            .with("stopping", self.cancel.load(Ordering::SeqCst) && self.running.load(Ordering::SeqCst))
            .with("paused", if self.running.load(Ordering::SeqCst) { Vec::<String>::new() } else { ws.paused.clone() })
            .with("checkpoint", if self.running.load(Ordering::SeqCst) { Json::Null } else { ws.checkpoint.summary() })
            .with("settings", settings)
            .with("groups", self.groups_json(&ws))
            .with("data_dir", self.data_dir.to_string_lossy().to_string())
    }
}

/// Естественная сортировка: «Вариант 2» раньше «Вариант 10».
pub fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((1, 0, std::mem::take(&mut txt)));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((0, num.parse().unwrap_or(0), String::new()));
                num.clear();
            }
            txt.push(c);
        }
    }
    if !num.is_empty() {
        out.push((0, num.parse().unwrap_or(0), String::new()));
    }
    if !txt.is_empty() {
        out.push((1, 0, txt));
    }
    out
}

// ------------------------------------------------------------------ двойная проверка, журнал, отзывы

impl Core {
    /// Поводы для преподавателя взглянуть на работу самому.
    pub fn review_flags(&self, scan: &Scan, llm: &Json, violation: &str) -> Vec<String> {
        let mut r = Vec::new();
        let thr = self.settings().get("penalties").get("ai_confidence").f64_or(0.7);
        let conf = {
            let c = llm.get("ai_confidence").f64_or(0.0);
            if c > 1.0 {
                c / 100.0
            } else {
                c
            }
        };
        if violation.is_empty() {
            let medium = scan.evidence.iter().filter(|e| e.weight == "medium").count();
            if llm.get("ai_detected").bool_or(false) && conf < thr && !llm.get("ai_evidence").str_list().is_empty() {
                r.push(format!("Нейросеть подозревает ИИ, но не уверена ({} %) — стоит спросить устно", (conf * 100.0).round()));
            } else if medium > 0 && !llm.get("ai_detected").bool_or(false) {
                r.push(format!("Найдены средние признаки ИИ ({}), но нейросеть их не подтвердила", medium));
            }
        }
        r
    }

    /// Мнение ещё одной модели: копится в `llm.opinions` (первое — также в
    /// `second_opinion`). При расхождении работа помечается «нужен ваш взгляд»,
    /// по настройке итоговая оценка считается по всем моделям.
    pub fn attach_second_opinion(&self, wid: &str, j: &Json, model: &str) {
        let st = self.settings();
        let dc = st.get("double_check").clone();
        let max_diff = dc.get("max_diff").f64_or(2.0).max(0.5);
        let thr = st.get("penalties").get("ai_confidence").f64_or(0.7);
        let half = st.get("half_grades").bool_or(true);
        let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = ws.works.iter().find(|w| w.id == wid).cloned() else { return };
        if super::grading_gate::grade(j).is_none() {
            if let Some(o) = ws.outcomes.get_mut(wid) {
                o.review_confirmation.clear();
                o.review.push(format!("Модель {model}: вместо оценки нужно число от 2 до 5. Повторите проверку."));
            }
            return;
        }
        let rub = self.rubric_for(&ws, &w);
        let mut input = j.clone();
        if rub.items.is_empty() { input.remove("rubric"); }
        let mut checked = super::evidence::prepare(&w.visible, &input, half);
        if w.free_check() { checked.set("free_rubric", self.free_rubric(&w)); }
        rub.apply(&mut checked, half);
        let j = &checked;
        let Some(o) = ws.outcomes.get_mut(wid) else { return };
        let g1 = o.llm.get("grade").f64_or(0.0);
        o.review_confirmation.clear();
        let Some(g2) = super::grading_gate::grade(j) else { return };
        let conf = {
            let c = j.get("ai_confidence").f64_or(0.0);
            if c > 1.0 { c / 100.0 } else { c }
        };
        // довод модели об ИИ проверяем по тексту работы
        let (j_ok, _) = Core::verify_model_evidence(&w, j);
        let j_ai = j.get("ai_detected").bool_or(false) && conf >= thr && !j_ok.is_empty();
        let op = checked
            .with("model", model)
            .with("grade", g2)
            .with("grade_text", fmt_grade(g2))
            .with("ai_verified", j_ai);
        let mut ops: Vec<Json> = o.llm.get("opinions").as_arr().to_vec();
        if ops.is_empty() && !o.llm.get("second_opinion").is_null() {
            ops.push(o.llm.get("second_opinion").clone());
        }
        ops.retain(|x| x.get("model").str_or("") != model);
        ops.push(op);
        o.llm.set("second_opinion", ops[0].clone());
        o.llm.set("opinions", Json::Arr(ops.clone()));

        o.review.retain(|r| !r.starts_with("Не подтверждено цитат"));
        let (count, bad) = super::evidence::counts(&o.llm);
        if bad > 0 {
            o.review.push(format!("Не подтверждено цитат: {} из {}. Спорные доводы исключены, проверьте оценку.", bad, count));
        }

        // расхождения — пересобираем пометки целиком
        o.review.retain(|r| !r.starts_with("Модели разошлись") && !r.starts_with("Модели расходятся во мнении об ИИ"));
        let mut grades: Vec<f64> = if g1 > 0.0 { vec![g1] } else { Vec::new() };
        grades.extend(ops.iter().map(|x| x.get("grade").f64_or(0.0)).filter(|x| *x > 0.0));
        let lo = grades.iter().cloned().fold(f64::MAX, f64::min);
        let hi = grades.iter().cloned().fold(f64::MIN, f64::max);
        if grades.len() > 1 && hi - lo >= max_diff - 0.01 {
            o.review.push(format!(
                "Модели разошлись: основная — «{}», {}",
                fmt_grade(g1),
                ops.iter().map(|x| format!("{} — «{}»", x.get("model").str_or(""), x.get("grade_text").str_or(""))).collect::<Vec<_>>().join(", ")
            ));
        }
        let o_ai = !o.ai_suspect.is_null() || o.violation == "ai";
        let ai_yes = ops.iter().filter(|x| x.get("ai_detected").bool_or(false)).count();
        if (o_ai && ai_yes < ops.len()) || (!o_ai && ai_yes > 0) {
            o.review.push(format!(
                "Модели расходятся во мнении об ИИ: основная — {}, из остальных {} из {} видят признаки ИИ",
                if o_ai { "да" } else { "нет" },
                ai_yes,
                ops.len()
            ));
        }
        drop(ws);
        let _ = self.refinalize(wid);
    }

    /// Кто автор работы (по списку группы, имени файла или варианту).
    /// Резкий скачок стиля по сравнению с прошлыми работами того же студента (из журнала).
    fn style_check(&self, ws: &Workspace, w: &Work, sc: &mut Scan) {
        if !self.settings().get("penalties").get("style_jump").bool_or(true) || (!w.confirmed_student && w.approved_authors.len()!=1) {
            return;
        }
        let cur = detect::style_features(&w.visible);
        if cur.is_empty() {
            return;
        }
        let code = self.set_for_work(ws, w).map(AssignmentSet::topic).unwrap_or_default();
        let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        // без вызова scan: ФИО — из Moodle или по фамилии в имени файла / варианту
        let student = if let Some(author) = w.approved_authors.first() {
            j.author_name(&w.group, author)
        } else if !w.student.is_empty() {
            j.find_student(&w.group, &w.student).unwrap_or_else(|| w.student.clone())
        } else {
            let v = sc.variant_in_name.clone().or(sc.variant_in_text.clone());
            match j.student_for(&w.group, &w.name, v.as_deref()) {
                (s, true) => s,
                _ => return,
            }
        };
        let prev: Vec<Vec<f64>> = j.entries.iter().filter(|e| e.group == w.group && e.student == student && e.code != code && !e.style.is_empty() && e.violation.is_empty()).map(|e| e.style.clone()).collect();
        drop(j);
        if let Some((dist, what)) = detect::style_jump(&cur, &prev) {
            if dist >= 2.3 && !what.is_empty() {
                sc.evidence.push(detect::Evidence {
                    kind: "style_jump".into(),
                    weight: if dist >= 3.2 { "medium".into() } else { "weak".into() },
                    what: format!("Стиль резко отличается от прошлых работ студента ({} шт.): {}", prev.len(), what.join("; ")),
                    snippet: String::new(),
                });
            }
        }
    }


    /// Отзыв студенту по результатам проверки (без нейросети).
    pub fn feedback_template(&self, wid: &str) -> Option<String> {
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let w = ws.works.iter().find(|w| w.id == wid)?;
        let o = ws.outcomes.get(wid)?;
        let (student, in_roster) = self.student_of(&ws, w);
        let code = self.set_for_work(&ws, w).map(|s| format!("{} «{}»", s.code, s.title)).unwrap_or_else(|| if w.free_check() { FREE_LABEL.into() } else { "практическая работа".into() });
        let variant = self.scan(&ws, w).variant_shown().unwrap_or_default();
        let mut t = String::new();
        if in_roster || !student.starts_with("Вариант") {
            let first = student.split_whitespace().nth(1).unwrap_or(&student);
            t.push_str(&format!("{}, здравствуйте!\n\n", first));
        } else {
            t.push_str("Здравствуйте!\n\n");
        }
        t.push_str(&format!("Работа: {}{}.\n", code, if variant.is_empty() { String::new() } else { format!(", вариант {}", variant) }));
        match o.final_grade() {
            Some(g) => t.push_str(&format!("Оценка: «{}».\n\n", fmt_grade(g))),
            None => t.push_str("Работа ещё не оценена.\n\n"),
        }
        match o.violation.as_str() {
            "ai" => {
                t.push_str("В работе обнаружены признаки выполнения с помощью нейросети");
                let ev: Vec<String> = o.ai_evidence.iter().take(3).cloned().collect();
                if !ev.is_empty() {
                    t.push_str(&format!(" ({})", ev.join("; ")));
                }
                t.push_str(". Поэтому работа оценена на «2». Если вы выполняли её самостоятельно, подойдите на устную защиту: объясните свои ответы, и оценка будет пересмотрена.\n\n");
            }
            "plagiarism" => {
                let who: Vec<String> = o.plag.iter().map(|(n, _)| n.clone()).collect();
                t.push_str(&format!("Текст работы почти совпадает с другой работой{}. Поэтому работа оценена на «2». Если работа выполнена самостоятельно, подойдите на устную защиту.\n\n", if who.is_empty() { String::new() } else { format!(" ({})", who.join(", ")) }));
            }
            _ => {}
        }
        // баллы по критериям рубрики
        let rub = o.llm.get("rubric").as_arr().to_vec();
        if !rub.is_empty() && !o.llm.get("rubric_total").is_null() {
            t.push_str(&format!("Баллы по критериям ({} из {}):\n", fmt_grade(o.llm.get("rubric_total").f64_or(0.0)), fmt_grade(o.llm.get("rubric_max").f64_or(0.0))));
            for c in &rub {
                let cm = if super::evidence::rejected(c) { String::new() } else { c.get("comment").str_or("") };
                t.push_str(&format!("• {} — {} из {}{}\n", c.get("name").str_or(""), fmt_grade(c.get("points").f64_or(0.0)), fmt_grade(c.get("max").f64_or(0.0)), if cm.is_empty() { String::new() } else { format!(": {}", cm) }));
            }
            t.push('\n');
        }
        let tasks = super::evidence::trusted_tasks(&o.llm);
        let good: Vec<String> = tasks.iter().filter(|x| x.get("status").str_or("") == "верно").map(|x| x.get("n").str_or("")).collect();
        let bad: Vec<&Json> = tasks.iter().filter(|x| x.get("status").str_or("") != "верно").collect();
        if o.violation.is_empty() {
            if !good.is_empty() {
                t.push_str(&format!("Что получилось хорошо: задания {} выполнены верно.\n\n", good.join(", ")));
            }
            if !bad.is_empty() {
                t.push_str("Над чем поработать:\n");
                for x in bad {
                    t.push_str(&format!("• Задание {} ({}): {}\n", x.get("n").str_or(""), x.get("status").str_or(""), x.get("comment").str_or("")));
                }
                t.push('\n');
            }
            let errs = o.llm.get("errors").str_list();
            if !errs.is_empty() {
                t.push_str("Ошибки, на которые стоит обратить внимание:\n");
                for e in errs.iter().take(6) {
                    t.push_str(&format!("• {}\n", e));
                }
                t.push('\n');
            }
        }
        let caps: Vec<&String> = o.reasons.iter().filter(|r| r.contains("максимум") || r.contains("менее трети")).collect();
        if !caps.is_empty() && o.violation.is_empty() {
            t.push_str("Почему оценка ограничена: ");
            t.push_str(&caps.iter().map(|s| s.trim_end_matches('.').to_string()).collect::<Vec<_>>().join("; "));
            t.push_str(".\n\n");
        }
        let summary = o.llm.get("summary").str_or("");
        if !summary.is_empty() && o.violation.is_empty() {
            t.push_str(&format!("Общий вывод: {}\n", summary));
        }
        Some(t.trim().to_string())
    }
}

impl Core {
    /// Все известные группы: зарегистрированные, из списков студентов, из папок работ и из «для кого» заданий.
    pub fn groups_json(&self, ws: &Workspace) -> Json {
        let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = j.groups.iter().map(|g| g.name.clone()).collect();
        let add = |n: &str, names: &mut Vec<String>| {
            if !n.trim().is_empty() && !names.iter().any(|x| x == n) {
                names.push(n.to_string());
            }
        };
        for g in j.rosters.keys().chain(j.topics.keys()) {
            add(g, &mut names);
        }
        for e in &j.entries {
            add(&e.group, &mut names);
        }
        for w in &ws.works {
            add(&w.group, &mut names);
        }
        let programs = self.programs();
        for t in &ws.tasks {
            if !t.scope.is_empty() && !programs.contains(&t.scope) {
                add(&t.scope, &mut names);
            }
        }
        names.sort_by_key(|n| natural_key(n));
        Json::Arr(
            names
                .iter()
                .map(|n| {
                    let info = j.groups.iter().find(|g| &g.name == n);
                    Json::obj()
                        .with("name", n.as_str())
                        .with("program", info.map(|g| g.program.clone()).unwrap_or_default())
                        .with("note", info.map(|g| g.note.clone()).unwrap_or_default())
                        .with("registered", info.is_some())
                        .with("roster", j.rosters.get(n).map(|r| r.len()).unwrap_or(0))
                        .with("works", ws.works.iter().filter(|w| &w.group == n).count())
                        .with("grades", j.entries.iter().filter(|e| &e.group == n).count())
                })
                .collect(),
        )
    }

    /// Направления обучения (настраиваемый список).
    pub fn programs(&self) -> Vec<String> {
        let mut p = self.settings().get("programs").str_list();
        if p.is_empty() {
            p = vec!["СПО-9".into(), "СПО-11".into(), "Специалитет".into(), "Бакалавриат".into(), "Магистратура".into()];
        }
        p
    }
}

#[cfg(test)]
mod data_dir_tests {

    #[test]
    fn failed_restore_preserves_session_and_managed_files() {
        let dir = std::env::temp_dir().join(format!("pv-restore-{}-{}", std::process::id(), super::now_s()));
        let works = dir.join("imported");
        let work = works.join("Работа.txt");
        let session = dir.join("session.json");
        std::fs::create_dir_all(&works).unwrap();
        std::fs::write(&work, "Вымышленная работа").unwrap();
        let core = super::Core::new(dir.clone(), std::sync::Arc::new(super::super::http::StdHttp), std::sync::Arc::new(|_, _| {}));
        assert!(core.restoring.load(std::sync::atomic::Ordering::SeqCst));
        core.save_session();
        assert!(!session.exists());
        assert!(work.is_file());

        for broken in ["{", "null", r#"{"tasks":[],"works":[{}]}"#] {
            std::fs::write(&session, broken).unwrap();
            core.reload_from_disk();
            core.cleanup_files();
            core.save_session();
            assert_eq!(std::fs::read_to_string(&session).unwrap(), broken);
            assert!(work.is_file());
        }

        let saved = super::Json::obj().with("tasks", super::Json::arr()).with("works",
            super::Json::Arr(vec![super::Json::obj().with("path", work.to_string_lossy().as_ref())]));
        std::fs::write(&session, saved.to_string()).unwrap();
        core.reload_from_disk();
        assert!(!core.restoring.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(core.ws.lock().unwrap().works.len(), 1);
        core.cleanup_files();
        assert!(work.is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    use super::*;
    #[test]
    fn rebrand_reuses_legacy_json_sqlite_vault_and_redirect_without_copying() {
        let root = tempfile::tempdir().unwrap();
        let candidates = profile_candidates(root.path(), None);
        let fresh = root.path().join("evalvium");
        let old = root.path().join("proverka");
        let ancient = root.path().join("ru.pspu.proverka");
        assert_eq!(choose_standard_profile(&candidates), fresh);
        std::fs::create_dir(&fresh).unwrap();
        std::fs::write(fresh.join("journal-storage.lock"), b"").unwrap();
        std::fs::create_dir(&ancient).unwrap();
        std::fs::write(ancient.join("session.json"), b"legacy JSON session").unwrap();
        assert_eq!(choose_standard_profile(&candidates), ancient);
        std::fs::create_dir(&old).unwrap();
        for (marker, bytes) in [("journal.json", b"PV-JOURNAL-SQLITE:1\n".as_slice()), ("journal-storage.sqlite3-wal", b"synthetic WAL".as_slice()), ("vault.json", b"protected".as_slice()), ("moved_to.txt", root.path().join("custom").to_str().unwrap().as_bytes())] {
            let f = old.join(marker);
            std::fs::write(&f, bytes).unwrap();
            assert_eq!(choose_standard_profile(&candidates), old);
            assert_eq!(std::fs::read(&f).unwrap(), bytes);
            assert!(!selected_installer_dir(&fresh, &old, &candidates));
            assert!(selected_installer_dir(&root.path().join("explicit-custom"), &old, &candidates));
            std::fs::remove_file(f).unwrap();
        }
        let custom = root.path().join("custom");
        std::fs::create_dir(&custom).unwrap();
        std::fs::write(old.join("moved_to.txt"), custom.to_str().unwrap()).unwrap();
        assert_eq!(moved_dir(&choose_standard_profile(&candidates)), Some(custom.clone()));
        std::fs::remove_dir(&custom).unwrap();
        assert_eq!(moved_dir(&choose_standard_profile(&candidates)), None);
        assert!(!custom.exists() && old.join("moved_to.txt").is_file());
        assert_eq!(std::fs::read(ancient.join("session.json")).unwrap(), b"legacy JSON session");
        std::fs::write(fresh.join("settings.json"), b"new independent profile").unwrap();
        assert_eq!(choose_standard_profile(&candidates), fresh);
        assert!(old.join("moved_to.txt").is_file());
    }

    #[test]
    fn mac_native_and_legacy_locations_are_selected_without_moving() {
        let root = tempfile::tempdir().unwrap();
        let native = root.path().join("Library/Application Support");
        let alternate = root.path().join(".config");
        let candidates = profile_candidates(&native, Some(&alternate));
        assert_eq!(choose_standard_profile(&candidates), native.join("evalvium"));
        let old = alternate.join("proverka");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("journal.json"), b"synthetic").unwrap();
        assert_eq!(choose_standard_profile(&candidates), old);
        assert!(!native.exists());
    }

    #[test]
    fn portable_exclusion_and_cleanup_plan_cover_all_old_new_and_custom_roots() {
        let d = tempfile::tempdir().unwrap();
        let candidates = profile_candidates(d.path(), None);
        for p in &candidates { std::fs::create_dir(p).unwrap(); }
        let old = d.path().join("proverka");
        let fresh = d.path().join("evalvium");
        let ancient = d.path().join("ru.pspu.proverka");
        let custom = d.path().join("shared-with-unrelated-file");
        let installer = d.path().join("user-installed");
        for p in [&custom, &installer] { std::fs::create_dir(p).unwrap(); }
        for p in [&old, &fresh, &installer, &custom] { std::fs::write(p.join("settings.json"), b"fixture").unwrap(); }
        std::fs::write(old.join("moved_to.txt"), custom.to_str().unwrap()).unwrap();
        std::fs::write(custom.join("unrelated.txt"), b"not app data").unwrap();
        std::fs::write(ancient.join("unrelated.txt"), b"not a profile").unwrap();
        let excluded = profile_exclusion_paths(candidates.clone(), Some(installer.clone()));
        for p in [&old,&fresh,&ancient,&custom,&installer] { assert!(excluded.contains(p)); }
        let cleanup = profile_cleanup_dirs(&candidates, Some(installer.clone()));
        assert!(cleanup.contains(&(old, true)) && cleanup.contains(&(fresh, true)));
        assert!(cleanup.contains(&(custom.clone(), false)) && cleanup.contains(&(installer, false)));
        assert!(!cleanup.contains(&(ancient.clone(), true)));
        assert_eq!(std::fs::read(custom.join("unrelated.txt")).unwrap(), b"not app data");
        assert_eq!(std::fs::read(ancient.join("unrelated.txt")).unwrap(), b"not a profile");
    }

    #[cfg(windows)]
    #[test]
    fn extended_windows_path_keeps_the_native_profile_boundary() {
        for (root, path) in [
            (r"C:\Данные", r"\\?\C:\Данные\архив\ПР1.txt"),
            (r"\\?\C:\Данные", r"C:\Данные\архив\ПР1.txt"),
            (r"\\сервер\ресурс\Данные", r"\\?\UNC\сервер\ресурс\Данные\архив\ПР1.txt"),
        ] {
            assert_eq!(profile_tail(Path::new(path), Path::new(root)), Some(Path::new(r"архив\ПР1.txt")));
        }
        assert!(profile_tail(Path::new(r"\\?\C:\Данные-архив\ПР1.txt"), Path::new(r"C:\Данные")).is_none());
    }

    #[cfg(not(feature = "journal-only"))]
    #[test]
    fn opening_moved_profile_keeps_neighbor_files_and_verbatim_notes() {
        let home = tempfile::tempdir().unwrap();
        let old = home.path().join("Данные");
        let new = home.path().join("Перенесено");
        let neighbor = home.path().join("Данные-архив");
        let inside = old.join("imported").join("Основная.txt");
        let external = neighbor.join("Внешняя.txt");
        let note = format!("Не изменять пример пути: {}", inside.display());
        std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&neighbor).unwrap();
        std::fs::write(&inside, "Синтетическая работа").unwrap();
        std::fs::write(&external, "Синтетическое приложение").unwrap();
        let attachment = old.join("imported").join("Дополнение.txt");
        std::fs::write(&attachment, "Синтетическое вложение").unwrap();
        let works = vec![
            Json::obj().with("path", inside.to_str().unwrap()).with("free_note", &note)
                .with("sources", vec![attachment.to_str().unwrap().to_owned()]),
            Json::obj().with("path", external.to_str().unwrap()).with("free_note", &note),
        ];
        std::fs::write(old.join("session.json"), Json::obj().with("tasks", Json::arr())
            .with("works", Json::Arr(works)).to_string()).unwrap();
        // Не запускаем внешние программы. Проверяем известные пути в настройках
        // и произвольный текст критерия при старте и повторном сохранении.
        std::fs::write(old.join("settings.json"), Json::obj().with("criteria", &note)
            .with("llama", Json::obj().with("bin_dir", old.join("bin").to_str().unwrap())
                .with("models_dir", neighbor.to_str().unwrap())).to_string()).unwrap();
        std::fs::write(old.join("data_dir.txt"), old.to_str().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();
        for _ in 0..2 {
            let core = Core::new(new.clone(), Arc::new(super::super::http::StdHttp), Arc::new(|_, _| {}));
            let ws = core.ws.lock().unwrap();
            assert_eq!(ws.works.len(), 2);
            assert!(ws.works.iter().any(|w| Path::new(&w.path) == external && w.unavailable.is_empty()));
            let internal = ws.works.iter().find(|w| Path::new(&w.path) == new.join("imported/Основная.txt")).unwrap();
            assert!(internal.unavailable.is_empty());
            let expected_attachment = new.join("imported").join("Дополнение.txt");
            assert_eq!(internal.sources, vec![expected_attachment.to_str().unwrap()]);
            assert_eq!(std::fs::read_to_string(&expected_attachment).unwrap(), "Синтетическое вложение");
            assert!(ws.works.iter().all(|w| w.free_note.as_deref() == Some(note.as_str())));
            drop(ws);
            let st = core.settings();
            assert_eq!(st.get("criteria").as_str(), Some(note.as_str()));
            assert_eq!(st.get("llama").get("bin_dir").as_str(), new.join("bin").to_str());
            assert_eq!(st.get("llama").get("models_dir").as_str(), neighbor.to_str());
        }
    }

    #[test]
    fn resolves_paths_in_a_profile_moved_by_an_older_release() {
        let base = std::env::temp_dir().join(format!("proverka-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let old = base.join("ru.pspu.proverka");
        std::fs::create_dir_all(old.join("moodle")).unwrap();
        let p = old.join("moodle").join("a.docx").to_string_lossy().to_string();
        std::fs::write(&p, b"synthetic legacy source").unwrap();
        std::fs::write(old.join("session.json"), Json::obj().with("works", Json::Arr(vec![Json::obj().with("path", p.as_str())])).to_string()).unwrap();
        let new = base.join("proverka");
        std::fs::rename(&old, &new).unwrap(); // fixture simulates an already completed legacy migration
        assert!(new.join("session.json").exists() && !old.exists());
        let doc = profile_document(&super::super::vault::read_to_string(new.join("session.json")).unwrap(), &new).unwrap();
        let expected = new.join("moodle").join("a.docx");
        assert_eq!(doc.get("works").idx(0).get("path").as_str(), expected.to_str());
        assert_eq!(std::fs::read(expected).unwrap(), b"synthetic legacy source");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod ymd_tests {
    #[test]
    fn dates() {
        assert_eq!(super::ymd(0), "1970-01-01");
        assert_eq!(super::ymd(1795424700), "2026-11-23");
        assert_eq!(super::ymd(951782400), "2000-02-29");
    }
}

// ------------------------------------------------------------------ рубрика

/// Критерий рубрики: «Оформление — до 1 балла».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crit {
    pub name: String,
    pub max: f64,
    pub desc: String,
    pub competencies: Vec<String>,
}

/// Рубрика набора заданий: критерии и пороги оценок в процентах от максимума.
#[derive(Clone, Debug, Default)]
pub struct Rubric {
    pub items: Vec<Crit>,
    /// пороги: «5» от p5 %, «4» от p4 %, «3» от p3 %, ниже — «2»
    pub p5: f64,
    pub p4: f64,
    pub p3: f64,
}

impl Rubric {
    pub fn from_json(j: &Json) -> Rubric {
        if j.get("enabled").as_bool()==Some(false){return Self::from_json(&Json::Null)}
        let items: Vec<Crit> = j
            .get("items")
            .as_arr()
            .iter()
            .map(|c| Crit { name: c.get("name").str_or("").trim().to_string(), max: c.get("max").f64_or(0.0).max(0.0), desc: c.get("desc").str_or("").trim().to_string(), competencies: super::pedagogy::codes(c.get("competencies")) })
            .filter(|c| !c.name.is_empty() && c.max > 0.0)
            .collect();
        let sc = j.get("scale");
        Rubric { items, p5: sc.get("5").f64_or(85.0), p4: sc.get("4").f64_or(70.0), p3: sc.get("3").f64_or(50.0) }
    }

    pub fn total_max(&self) -> f64 {
        self.items.iter().map(|c| c.max).sum()
    }

    /// Оценка по проценту набранных баллов.
    pub fn grade_of(&self, total: f64, half: bool) -> f64 {
        let max = self.total_max();
        if max <= 0.0 {
            return 2.0;
        }
        let pct = total / max * 100.0;
        let g = if pct >= self.p5 {
            5.0
        } else if pct >= self.p4 {
            4.0
        } else if pct >= self.p3 {
            3.0
        } else {
            2.0
        };
        // с половинками: между порогами — «с половиной», если набрано больше середины промежутка
        if half && g < 5.0 {
            let (lo, hi) = match g as i64 {
                4 => (self.p4, self.p5),
                3 => (self.p3, self.p4),
                _ => (0.0, self.p3),
            };
            if g >= 3.0 && hi > lo && pct >= lo + (hi - lo) * 0.5 {
                return g + 0.5;
            }
        }
        g
    }

    /// Текст для нейросети: критерии и формат ответа.
    pub fn prompt(&self) -> String {
        let mut s = format!("РУБРИКА ПРЕПОДАВАТЕЛЯ (оценивай строго по ней, максимум {} баллов):\n", fmt_grade(self.total_max()));
        for (i, c) in self.items.iter().enumerate() {
            s.push_str(&format!("{}) {} — до {} балл.{}\n", i + 1, c.name, fmt_grade(c.max), if c.desc.is_empty() { String::new() } else { format!(" {}", c.desc) }));
        }
        s.push_str("Поставь баллы по каждому критерию (можно дробные, не больше максимума критерия) и добавь в ответ поле \"rubric\": [{\"name\": \"название критерия\", \"points\": число, \"comment\": \"почему столько, коротко\", \"quote\": \"короткая точная цитата из работы без изменений, если опоры в тексте нет — пустая строка\", \"confidence\": уверенность в балле от 0.0 до 1.0}] — по всем критериям в том же порядке. Итоговую оценку приложение посчитает по сумме баллов.");
        s
    }

    /// Баллы модели → нормализованная рубрика в ответе (`rubric`, `rubric_total`, `rubric_max`)
    /// и оценка по сумме (`grade`; прежняя оценка модели — в `model_grade`). Нет рубрики — false.
    pub fn apply(&self, llm: &mut Json, half: bool) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let given = llm.get("rubric").as_arr().to_vec();
        let low = |s: &str| s.trim().to_lowercase().replace('ё', "е");
        // По позиции сопоставляем только полный ответ без названий. Иначе пропуск
        // одного критерия сдвинет баллы или один ответ будет использован дважды.
        let names: Vec<_> = given.iter().map(|x| low(&x.get("name").str_or(""))).collect();
        let positional = given.len() == self.items.len() && names.iter().all(String::is_empty);
        let mut out: Vec<Json> = Vec::new();
        let mut total = 0.0;
        let mut answered = 0;
        for (i, c) in self.items.iter().enumerate() {
            let key = low(&c.name);
            let g = if positional {
                given.get(i)
            } else if self.items.iter().filter(|x| low(&x.name) == key).count() == 1 && names.iter().filter(|n| **n == key).count() == 1 {
                names.iter().position(|n| n == &key).map(|pos| &given[pos])
            } else {
                None
            };
            let pts = g.and_then(|x| {
                let value = if x.get("raw_points").is_null() { x.get("points") } else { x.get("raw_points") };
                super::grading_gate::number(value, 0., c.max)
            });
            let pts = if llm.get("free_rubric").is_null() { pts } else {
                pts.and_then(|n| super::free_rubric::normalize(n, c.max))
            };
            let mut row = g.cloned().unwrap_or_else(Json::obj);
            row.set("name", c.name.as_str());
            row.set("max", c.max);
            row.set("competencies", c.competencies.clone());
            if row.get("comment").is_null() { row.set("comment", ""); }
            // Всегда начинаем с исходного балла: при смене порогов возврат не удваивается.
            let points = pts.and_then(|v| {
                let original = row.get("raw_points").f64_or(v);
                row.set("raw_points", original);
                let value = super::evidence::criterion_points(llm, &mut row, original, c.max);
                // Возврат за неподтверждённую цитату не должен порождать
                // произвольную часть штрафа. Неясная разбивка требует сверки.
                let value = if llm.get("free_rubric").is_null() { value } else {
                    super::free_rubric::normalize(value, c.max)?
                };
                answered += 1;
                total += value;
                Some((value * 100.0).round() / 100.0)
            });
            row.set("points", points);
            out.push(row);
        }
        if given.len() > self.items.len() { llm.set("extra_rubric_rows", true); }
        let incomplete = answered != self.items.len() || llm.get("extra_rubric_rows").bool_or(false)
            || super::evidence::unallocated(llm, &out);
        llm.set("rubric_incomplete", incomplete);
        if incomplete {
            // Не подменяем оценку модели суммой части баллов, в том числе при пересчёте.
            if llm.get("merged_grade").is_null() {
                if let Some(grade) = llm.get("model_grade").as_f64() {
                    llm.set("grade", grade);
                }
            }
            llm.set("rubric", Json::Arr(out));
            llm.set("rubric_total", Json::Null);
            llm.set("rubric_max", self.total_max());
            llm.set("rubric_grade", Json::Null);
            return true;
        }
        let grade = self.grade_of(total, half);
        if llm.get("model_grade").is_null() {
            let mg = llm.get("grade").clone();
            llm.set("model_grade", mg);
        }
        llm.set("rubric", Json::Arr(out));
        llm.set("rubric_total", (total * 100.0).round() / 100.0);
        llm.set("rubric_max", self.total_max());
        llm.set("rubric_grade", grade);
        llm.set("grade", grade);
        true
    }
}

#[cfg(test)]
mod rubric_tests {
    use super::*;

    #[test]
    fn rubric_missing_duplicate_and_reordered() {
        let r = Rubric::from_json(&json::parse(r#"{"items":[{"name":"А","max":5},{"name":"Б","max":5}]}"#).unwrap());
        for rows in [
            r#"[]"#, r#"[{"name":"Б","points":5}]"#, r#"[{"name":"А","points":0}]"#,
            r#"[{"name":"А","points":5},{"name":"А","points":1},{"name":"Б","points":3}]"#,
            r#"[{"name":"А","points":3},{"name":"В","points":5}]"#, r#"[{"points":4}]"#,
        ] {
            let mut answer = Json::obj().with("grade", 4).with("rubric", json::parse(rows).unwrap());
            for _ in 0..2 {
                r.apply(&mut answer, true);
                assert!(answer.get("rubric_incomplete").bool_or(false));
                assert!(answer.get("rubric_total").is_null());
                assert_eq!(answer.get("grade").as_f64(), Some(4.0));
            }
        }
        let mut answer = json::parse(r#"{"grade":5,"rubric":[{"name":"Б","points":5},{"name":"А","points":0}]}"#).unwrap();
        r.apply(&mut answer, true);
        assert_eq!(answer.get("rubric_total").as_f64(), Some(5.0));
        assert_eq!(answer.get("rubric").as_arr()[0].get("points").as_f64(), Some(0.0));
        assert!(!answer.get("rubric_incomplete").bool_or(true));
    }

    #[test]
    fn rubric_grade() {
        let r = Rubric::from_json(&json::parse(r#"{"items":[{"name":"Расчёты","max":3},{"name":"Оформление","max":1},{"name":"Выводы","max":1}],"scale":{"5":85,"4":70,"3":50}}"#).unwrap());
        assert_eq!(r.total_max(), 5.0);
        assert_eq!(r.grade_of(5.0, true), 5.0);
        assert_eq!(r.grade_of(3.5, false), 4.0); // 70 %
        assert_eq!(r.grade_of(4.0, true), 4.5); // 80 % — выше середины между 70 и 85
        assert_eq!(r.grade_of(2.0, true), 2.0);
        let mut llm = json::parse(r#"{"grade":5,"rubric":[{"name":"Расчёты","points":2,"comment":"ошибка в маске"},{"name":"оформление","points":1},{"name":"Выводы","points":7}]}"#).unwrap();
        assert!(r.apply(&mut llm, true));
        assert!(llm.get("rubric_incomplete").bool_or(false)); // 7 из 1 — не балл.
        assert!(llm.get("rubric_total").is_null());
        let mut llm = json::parse(r#"{"grade":5,"rubric":[{"name":"Расчёты","points":2,"comment":"ошибка в маске"},{"name":"оформление","points":1},{"name":"Выводы","points":1}]}"#).unwrap();
        assert!(r.apply(&mut llm, true));
        assert_eq!(llm.get("rubric_total").as_f64(), Some(4.0));
        assert_eq!(llm.get("grade").as_f64(), Some(4.5));
        assert_eq!(llm.get("model_grade").as_f64(), Some(5.0));
        assert!(!Rubric::default().apply(&mut llm, true));
    }
}

#[cfg(test)]
mod ai_evidence_tests {
    use super::*;

    #[test]
    fn ai_multi_counts_independent_detectors_and_checks_model_quotes() {
        let dir = std::env::temp_dir().join(format!("pv-ai-evidence-{}-{}", std::process::id(), now_s()));
        let core = Core::new(dir.clone(), Arc::new(super::super::http::StdHttp), Arc::new(|_, _| {}));
        let path = dir.join("Вариант 1.txt");
        std::fs::write(&path, "Вариант 1. В примере приведён проверяемый фрагмент ответа.").unwrap();
        core.add_works(&[path.to_string_lossy().into_owned()], None, "");
        let work = core.ws.lock().unwrap().works[0].clone();
        let mut penalties = core.settings().get("penalties").clone();
        penalties.set("decide", "auto");
        penalties.set("ai_markers", false);
        penalties.set("ai_model", true);
        core.settings.lock().unwrap().set("penalties", penalties.clone());
        let evidence = |kind: &str, what: &str| detect::Evidence {
            kind: kind.into(), weight: "medium".into(), what: what.into(), snippet: String::new(),
        };
        let mut scan = Scan::default();
        scan.variant_in_name = Some("1".into());
        scan.evidence = vec![evidence("marker", "маркер"), evidence("leak", "та же ловушка")];
        let mut llm = Json::obj().with("grade", 5).with("completeness", 100)
            .with("ai_detected", true).with("ai_confidence", 0.99)
            .with("ai_evidence", vec!["«неподтверждённая цитата»".to_string()]);
        let verdict = core.finalize(&work, &scan, &llm, &PlagInfo::default(), "");
        assert!(verdict.violation.is_empty());
        assert!(verdict.review.iter().any(|r| r.contains("не найдены")));

        llm.set("ai_evidence", vec!["«проверяемый фрагмент» и «выдуманная фраза»".to_string()]);
        assert!(Core::verify_model_evidence(&work, &llm).0.is_empty());
        llm.set("ai_evidence", vec!["«проверяемый фрагмент»".to_string()]);
        let flagged=core.finalize(&work,&scan,&llm,&PlagInfo::default(),"");
        assert!(flagged.violation.is_empty() && !flagged.suspect.is_null());
        assert_eq!(flagged.grade,5.0);
        assert_eq!(core.finalize(&work,&scan,&llm,&PlagInfo::default(),"two").violation,"ai");

        penalties.set("ai_model", false);
        core.settings.lock().unwrap().set("penalties", penalties);
        assert!(core.finalize(&work, &scan, &llm, &PlagInfo::default(), "").violation.is_empty());
        scan.evidence.push(evidence("placeholder", "отдельная заготовка"));
        let neutral=core.finalize(&work,&scan,&llm,&PlagInfo::default(),"");
        assert!(neutral.violation.is_empty() && neutral.suspect.is_null());
        assert_eq!(neutral.grade,5.0);
        assert!(neutral.review.iter().any(|r|r.contains("заготовка")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ordinary_document_generator_does_not_count_as_ai_evidence() {
        let meta = super::super::meta::FileMeta {
            application: "Pandoc".to_string(), file: "Вариант 1.docx".to_string(), ..Default::default()
        };
        let mut scan = Scan::default();
        detect::meta_evidence(&[meta], 200, "", &[], &mut scan);
        assert_eq!(scan.evidence.len(), 1);
        assert_eq!(scan.evidence[0].weight, "weak");
    }
}

impl Core {
    /// Один снимок сессии на всю выборку. Выделение относится только к
    /// текущему списку, физические файлы преподавателя не удаляются.
    pub fn filter_ids(&self, ws: &Workspace, filter: &Json) -> Result<Vec<String>, String> {
        let group = filter.get("group").as_str();
        let task = filter.get("task").as_str();
        let status = filter.get("status").str_or("");
        let selected = filter
            .get("selected")
            .str_list()
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        if group.is_none() && task.is_none() && status.is_empty() && selected.is_empty() {
            return Err("Выберите хотя бы один фильтр".into());
        }
        let mut ids = vec![];
        for w in &ws.works {
            if group.is_some_and(|g| g != w.group)
                || task.is_some_and(|id| self.set_for_work(ws, w).map(|s| s.id.as_str()) != Some(id))
                || (!selected.is_empty() && !selected.contains(&w.id))
            {
                continue;
            }
            let o = ws.outcomes.get(&w.id);
            let matches = match status.as_str() {
                "" => true,
                "unchecked" => o.and_then(|x| x.final_grade()).is_none(),
                "late" => {
                    let mut tmp = w.clone();
                    tmp.deadline = self.deadline_of(ws, w);
                    tmp.late(&self.data_dir).is_some()
                }
                "read" => {
                    w.visible.trim().is_empty() && !w.needs_pdf && w.pages.is_empty() && !w.notes.is_empty()
                        || o.is_some_and(|x| {
                            x.status == "error"
                                && [
                                    "текста для проверки",
                                    "прочита",
                                    "чтени",
                                    "не удалось открыть",
                                    "access",
                                    "распозна",
                                    "файл пуст",
                                ]
                                .iter()
                                .any(|s| x.message.to_lowercase().contains(s))
                        })
                }
                _ => return Err("Неизвестный статус".into()),
            };
            if matches {
                ids.push(w.id.clone())
            }
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod legacy_evidence_tests {
    use super::*;

    #[test]
    fn legacy_visual_limits_require_review_not_an_automatic_penalty() {
        let dir = std::env::temp_dir().join(format!("pv-legacy-limit-{}-{}", std::process::id(), now_s()));
        let core = Core::new(dir.clone(), Arc::new(super::super::http::StdHttp), Arc::new(|_, _| {}));
        let mut rules = core.settings().get("rules").clone();
        rules.set("screenshots", Json::obj().with("enabled", true).with("max", 3));
        core.settings.lock().unwrap().set("rules", rules);
        let mut work = Work { path: "test.xls".to_owned(), name: "test.xls".to_owned(), visible: "A1: 100".to_owned(), free_note: Some(String::new()), ..Default::default() };
        let mut scan = Scan { task_needs_images: true, ..Default::default() };
        core.excel_checks(&work, "Постройте круговую диаграмму долей", &mut scan);
        assert!(scan.excel_findings.is_empty());
        assert_eq!(scan.format_review.len(), 1);
        let verdict = core.finalize(&work, &scan, &Json::obj().with("grade", 5).with("completeness", 100), &PlagInfo::default(), "");
        assert_eq!(verdict.grade, 5.0);
        assert!(verdict.review.iter().any(|r| r.contains("диаграмма")));
        assert!(verdict.review.iter().any(|r| r.contains("Скриншоты")));
        for ext in ["ods", "odp", "odt", "rtf", "svg", "odg", "vsdx", "xmind", "ipynb"] {
            work.path = format!("test.{ext}");
            let mut partial = Scan { task_needs_images: true, ..Default::default() };
            core.excel_checks(&work, "Постройте круговую диаграмму долей", &mut partial);
            assert!(partial.excel_findings.is_empty(), "{ext}");
            assert_eq!(partial.format_review.len(), 1, "{ext}");
        }
        work.path = "test.xlsx".to_owned();
        let mut modern = Scan::default();
        core.excel_checks(&work, "Постройте круговую диаграмму долей", &mut modern);
        assert_eq!(modern.excel_findings.len(), 1);
        assert!(modern.format_review.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
