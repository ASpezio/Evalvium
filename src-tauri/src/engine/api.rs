//! Команды интерфейса: `dispatch(method, payload_json) -> json`.

use super::core::{natural_key, Core};
#[cfg(not(feature = "journal-only"))]
use super::core::Outcome;
#[cfg(not(feature = "journal-only"))]
use super::extras;
#[cfg(not(feature = "checking-only"))]
use super::journal::Entry;
use super::report::Block;
#[cfg(not(feature = "journal-only"))]
use super::grader;
use super::json::{self, Json};
#[cfg(not(feature = "journal-only"))]
use super::llm::{self, Provider};
#[cfg(not(feature = "journal-only"))]
use super::mcp::{self, McpClient};
use super::report;
use super::settings;
use super::ipc::{self, Command};
use std::sync::atomic::Ordering;
use std::sync::Arc;

mod exports;
mod imports;
mod journal;
mod journal_view;
#[cfg(not(feature = "journal-only"))]
mod review;
mod settings_api;
pub use journal_view::{excused_mode,rule_norm};
#[cfg(not(feature="checking-only"))]
pub use journal_view::journal_view;
#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
use journal_view::SYSTEM_COMMENTS;
#[cfg(not(feature="checking-only"))]
use journal_view::{sched_json,sched_of,journal_topic_dates,journal_subject_catalog};

fn request_run_id(p: &Json) -> Option<u64> {
    p.get("run_id").as_f64().map(|n| n as u64)
}

// В Проверке нужны список группы и назначенные варианты, но не отметки,
// расчёты, аттестация или выгрузка журнала.
#[cfg(feature = "checking-only")]
pub fn journal_view(core: &Arc<Core>, _: &Json) -> Json {
    let groups = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        core.groups_json(&ws)
    };
    let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows = Json::arr();
    for group in groups.as_arr() {
        let name = group.get("name").str_or("");
        let roster = j.rosters.get(&name).cloned().unwrap_or_default();
        let map = |data: &std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>| {
            let mut obj = Json::obj();
            if let Some(group) = data.get(&name) {
                for (student, value) in group { obj.set(student, value); }
            }
            obj
        };
        let students = Json::Arr(roster.iter().map(|n| Json::obj().with("name", n).with("in_roster", true)).collect());
        rows.push(Json::obj().with("name", name.as_str()).with("program", j.program_of(&name))
            .with("roster", roster).with("students", students)
            .with("variants", map(&j.assigned)).with("teams", map(&j.teams)).with("aliases", map(&j.aliases)));
    }
    Json::obj().with("groups", rows).with("variant_is_number", j.variant_is_number)
}

pub fn dispatch(core: &Arc<Core>, method: &str, payload: &str) -> Result<String, String> {
    #[cfg(not(feature = "journal-only"))]
    if method.starts_with("chat_") { return super::chat::dispatch(core,method,payload).inspect_err(|e|super::friendly_errors::record(core,method,e)); }
    let p = if payload.trim().is_empty() { Json::obj() } else { json::parse(payload)? };
    // These capabilities do not come from user settings or imported archives.
    if method=="enterprise_status" { return Ok(super::enterprise::status().to_string()); }
    if method=="enterprise_audit_clear" { return super::enterprise::audit_control(&core.data_dir,&p).map(|j|j.to_string()); }
    super::enterprise::authorize(&core.data_dir,method,&p)?;
    if super::enterprise::portable() && method=="autostart" {return Ok(Json::obj().with("supported", false).with("enabled",false).with("minimized",false).to_string());}
    // часовой пояс компьютера (для дат в ведомости) — интерфейс присылает с каждым вызовом
    if let Some(tz) = p.get("tz").as_f64() {
        report::TZ_MIN.store(tz as i64, Ordering::Relaxed);
    }
    // паника внутри метода не должна ронять приложение и блокировать данные
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(core, method, &p))).map_err(|e| {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        core.log(&format!("Внутренняя ошибка в «{}»: {}", method, msg));
        format!("Внутренняя ошибка ({}). Подробности — в журнале MCP на шаге «Проверка».", msg)
    }).and_then(|v|v).inspect_err(|e|super::friendly_errors::record(core,method,e));
    super::enterprise::note_operation(&core.data_dir,method,r.is_ok());
    super::diagnostics::note_update(method,&r);
    let r=r?;
    // Imports can report individual read failures in a successful response.
    if matches!(method,"add_paths"|"operation_apply"|"moodle_import"|"moodle_ws_fetch") {
        for error in r.get("errors").as_arr().iter().filter_map(|x|x.as_str()) {
            super::friendly_errors::record(core,method,error);
        }
    }
    Ok(r.to_string())
}

/// Команды, которые меняют то, что сейчас проверяется. Во время проверки они запрещены.
const LOCKED_WHILE_RUNNING: &[&str] = &[
    "journal_storage_switch",
    "journal_sqlite_rehearsal",
    "journal_retry",
    "backup_now",
    "export_all",
    "save_task_text",
    "set_text",
    "set_deadline",
    "set_subject",
    "roster_import",
    "journal_workbench_roster_apply",
    "journal_workbench_template_apply",
    "journal_workbench_undo",
    "journal_workbench_redo",
    "programs_save",
    "journal_clear",
    "journal_topic",
    "journal_topics_clear",
    "journal_topics_move",
    "journal_semesters",
    "journal_semester_periods",
    "schedule_apply",
    "journal_import_xlsx",
    "moodle_ws_fetch",
    "moodle_import_grades",
    "moodle_ws_grades",
    "moodle_ws_dates",
    "moodle_ics_dates",
    "archive_add_paths",
    "archive_delete",
    "llama_stop",
    "local_start",
    "app_restart",

    "operation_apply",
    "operation_restore",
    "operation_preview",
    "add_paths",
    "doc_save",
    "doc_restore",
    "remove",
    "clear",
    "set_doc_kind",
    "set_work_assignment",
    "set_work_group",
    "set_task_scope",
    "set_task_semester",
    "set_pdf_text",
    "set_pages",
    "set_pdf_images",
    "set_source_text",
    "set_page_image",
    "edit_photo_page",
    "merge_works",
    "reset_settings",
    "set_app_mode",
    "group_save",
    "moodle_import",
    "llama_start",
    "ai_decide",
    "group_delete",
    "journal_roster",
    "journal_assign_subject",
    "journal_variants",
    "lmstudio_reload",
    "add_photo_work",
    "journal_student",
    "undo",
    "backup_restore",
    "version_history_restore",
    "local_stop",
    "local_use",
    // Во время прогона ws содержит промежуточные разборы, а исходники
    // могут смениться до заключительной сверки. Их нельзя публиковать.
    "journal_add",
    "report_preview",
    "export",
    "export_research",
    "export_oral",
    "defense_plan",
    "export_feedback",
    "moodle_ws_push",
    "canvas_import",
    "canvas_apply",
    "moodle_export_gradebook",
    "moodle_grades",
    "learning_export",
    "stats_export",
    "feedback_packet",
    "review_teacher_export",
    "feedback_pdf",
    "import_all",
    "update_apply",
    "data_dir_move",
    "portable_enable",
    "rubric_set",
    "subject_save",
    "mcp_local_save",
    "mcp_probe",
    "learning_save",
    "trap_apply",
    "subject_install",
    "subject_execution_policy",
    "pause_discard",
    "finish_checkpoint",
    "vault_unlock",
];

pub const LOCK_MESSAGE: &str = "Нейросеть сейчас проверяет работы — это действие может изменить ход проверки или её результаты. Дождитесь окончания или нажмите «Остановить».";

// Экспорт списка вариантов доступен и в редакции проверки.
fn write_journal_export(core: &Core, path: &str, bytes: &[u8]) -> Result<(), String> {
    let dest = std::path::Path::new(path);
    #[cfg(not(feature = "journal-only"))]
    if core.running.load(Ordering::SeqCst) || grader::TRIAL.load(Ordering::SeqCst) {
        use std::{fs, io::Write};
        // create_new cannot truncate any existing source or a hardlink/symlink to one.
        let parent = dest.parent().filter(|p| !p.as_os_str().is_empty())
            .ok_or("Выберите отдельную папку для выгрузки журнала.")?;
        let directory = parent.canonicalize().map_err(|e| format!("Папка выгрузки недоступна: {e}"))?;
        let profile = core.data_dir.canonicalize().map_err(|e| format!("Папка данных недоступна: {e}"))?;
        // canonicalize resolves aliases; Windows paths are case-insensitive.
        let in_profile = directory.starts_with(&profile)
            || (cfg!(windows) && {
                let d=directory.to_string_lossy().to_lowercase();
                let p=profile.to_string_lossy().to_lowercase();
                d==p || d.starts_with(&(p+"\\"))
            });
        if in_profile {
            return Err("Во время проверки сохраните новый файл вне служебной папки приложения.".into());
        }
        let target = directory.join(dest.file_name().ok_or("Укажите имя нового файла.")?);
        // Даже удалённый или ещё недоступный загруженный источник нельзя заменить выгрузкой.
        let same_target = |name:&str| {
            let source=std::path::Path::new(name);
            let resolved=source.canonicalize().ok().or_else(|| {
                Some(source.parent()?.canonicalize().ok()?.join(source.file_name()?))
            });
            resolved.is_some_and(|s| s==target || (cfg!(windows) &&
                s.to_string_lossy().to_lowercase()==target.to_string_lossy().to_lowercase()))
        };
        {
            let ws=core.ws.lock().unwrap_or_else(|e|e.into_inner());
            if ws.tasks.iter().any(|t|same_target(&t.path)) ||
                ws.works.iter().any(|w|same_target(&w.path)||w.sources.iter().any(|p|same_target(p))) {
                return Err("Выбран исходный файл задания или работы. Сохраните журнал под новым именем.".into());
            }
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&target)
            .map_err(|e| if e.kind()==std::io::ErrorKind::AlreadyExists {
                "Во время проверки нельзя заменять существующие файлы: сохраните журнал под новым именем.".to_owned()
            } else { format!("Не удалось создать файл выгрузки: {e}") })?;
        // If a write fails, remove the newly created incomplete output, never a pre-existing file.
        let result = file.write_all(bytes).and_then(|_|file.sync_all());
        drop(file);
        if let Err(e)=result { let _=fs::remove_file(target);return Err(e.to_string()); }
        return Ok(());
    }
    #[cfg(feature = "journal-only")]
    let _=core;
    std::fs::write(dest,bytes).map_err(|e| format!("Не удалось сохранить: {e}"))
}

fn handle(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    let _transition = (method.starts_with("journal_") || (method.starts_with("course_assist_") && method!="course_assist_ai") || method.starts_with("review_draft_") || method.starts_with("validation_") || LOCKED_WHILE_RUNNING.contains(&method) || matches!(method,
        "state" | "work" | "journal" | "intake_plan" | "operation_history" | "version_history_health" | "version_history_list" | "version_history_preview" | "version_history_create" | "version_history_read" | "version_history_export" | "version_history_restore" | "set_override" | "set_deadline" | "moodle_import_grades" | "moodle_ws_grades" | "moodle_ws_fetch" |
        "set_work_tag" | "review_preset" | "start_check" | "check_privacy" | "resume_check" | "trial_start" | "enqueue" | "journal_retry" | "set_settings" |
        "vault_lock" | "vault_presence" | "vault_disable" | "vault_password" | "vault_enable"
    )).then(|| core.run_transition.lock().unwrap_or_else(|e| e.into_inner()));
    // До снимка отмены, в том числе для обёрнутых массовых команд.
    let (target, args) = if matches!(method, "operation_preview" | "operation_apply") {
        (p.get("target").as_str().unwrap_or(""), p.get("params"))
    } else { (method, p) };
    core.app_mode().check(target, args)?;
    #[cfg(not(feature="journal-only"))]
    if matches!(method,"start_check"|"resume_check"|"trial_start"|"enqueue"|"validation_start"|"set_app_mode") && super::semantic_compare::busy(core){
        return Err(super::semantic_compare::language(core,"Дождитесь окончания локального сравнения текстов.","Wait for the local text comparison to finish."));
    }
    #[cfg(not(feature="journal-only"))]
    if matches!(method,"start_check"|"resume_check"|"trial_start"|"enqueue") && super::chat::busy(core){
        return Err("Модель занята чатом. Завершите диалог или остановите запрос и дождитесь завершения транспорта.".into());
    }

    #[cfg(not(feature = "journal-only"))]
    if matches!(method, "trial_start" | "start_check" | "resume_check" | "set_app_mode") && super::validation::busy(core) {
        return Err("Идёт научная валидация. Дождитесь окончания или остановите её.".into());
    }
    #[cfg(not(feature = "journal-only"))]
    let in_run = core.running.load(Ordering::SeqCst) || grader::TRIAL.load(Ordering::SeqCst);
    #[cfg(not(feature = "journal-only"))]
    if in_run {
        let settings_lock = method == "set_settings" && {
            // во время проверки можно менять только то, что не влияет на неё: оформление, звук, трей
            let s = p.get("settings");
            s.as_obj().iter().any(|(k, _)| !matches!(k.as_str(), "ui_language" | "theme" | "look_style" | "font_ui" | "font_head" | "font_size" | "sound" | "sound_volume" | "sound_pack" | "sound_scheme" | "sound_bindings" | "sound_library" | "animations" | "tray" | "notify" | "updates" | "ui" | "chat_layout" | "custom_themes" | "custom_styles" | "custom_fonts" | "teacher" | "sound_events" | "journal_opts" | "attestation_rules" | "csv_encoding" | "csv_sep" | "subjects" | "reminders" | "backup" | "perf"))
        };
        let append = match method {
            "operation_preview" | "operation_apply" => super::operations::journal_only(target, args),
            // These are inspect-only; an omitted dry flag means preview as in the actual handlers.
            "journal_import_xlsx" | "moodle_ws_dates" | "moodle_ics_dates" => p.get("dry").bool_or(true),
            "add_paths" => p.get("kind").str_or("works") == "works",
            "set_pdf_text" | "set_pages" | "set_pdf_images" | "set_source_text" | "set_page_image" =>
                core.queue.lock().unwrap_or_else(|e| e.into_inner()).preparing.contains(&p.get("id").str_or("")),
            _ => false,
        };
        if settings_lock {
            return Err("Во время проверки нельзя изменить настройки модели, критериев, приватности, состава очереди или автозаписи. Оформление и параметры журнала доступны.".into());
        }
        if LOCKED_WHILE_RUNNING.contains(&method) && !append {
            if matches!(method, "operation_preview" | "operation_apply") {
                return Err("Эта массовая операция затрагивает сессию проверки. Расчётные столбцы и правила сохранённого журнала доступны; импорт, распределение и изменение состава — после проверки.".into());
            }
            return Err(LOCK_MESSAGE.into());
        }
    }
    if (method.starts_with("journal") && !matches!(method, "journal_retry" | "journal_storage_status" | "journal_storage_switch")) || matches!(method, "group_save" | "group_delete" | "moodle_ws_push") {
        core.journal.lock().unwrap_or_else(|e| e.into_inner()).ensure_readable()?;
    }
    // Снимки для интерфейса не хешируют все работы на каждом обновлении.
    // Действия с оценкой проверяют содержимое, не только время и длину файлов.
    #[cfg(not(feature = "journal-only"))]
    if !core.running.load(Ordering::SeqCst) && !grader::TRIAL.load(Ordering::SeqCst) {
        match method {
            "state" => { core.refresh_revisions(false, |_| true); }
            "work" | "feedback" | "set_override" | "ai_decide" => {
                let id = p.get("id").as_str().unwrap_or("");
                let ids = p.get("ids").str_list();
                let n = core.refresh_revisions(true, |w| w.id == id || ids.contains(&w.id));
                if n > 0 && matches!(method, "set_override" | "ai_decide") {
                    return Err("Файлы изменились. Откройте карточку заново.".into());
                }
            }
            "feedback_packet" | "feedback_pdf" | "review_teacher_export" | "export_feedback" | "start_check" | "trial_start" | "merge_works" => {
                let ids = p.get("ids").str_list();
                core.refresh_revisions(true, |w| ids.is_empty() || ids.contains(&w.id));
            }
            "resume_check" | "finish_checkpoint" | "journal" | "journal_teacher_export" | "journal_add" | "journal_preview"
            | "journal_export" | "report_preview" | "export" | "moodle_ws_push" | "moodle_export_gradebook"
            | "journal_student_report" | "export_research" | "export_oral" | "stats_export"
            | "moodle_import" | "moodle_grades" | "operation_restore" | "operation_apply" | "learning" | "learning_export" => {
                core.refresh_revisions(true, |_| true);
            }
            _ => {}
        }
    }
    #[cfg(not(feature = "journal-only"))]
    if method == "remove" && p.get("kind").as_str() == Some("set") {
        let id = p.get("id").str_or("");
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        if id.is_empty() || !p.get("filter").is_null() || !ws.sets.iter().any(|s| s.id == id) {
            return Err("Набор не найден. Обновите список заданий".into());
        }
    }
    #[cfg(not(feature = "journal-only"))]
    if method=="remove" && !p.get("filter").is_null(){
        // Устаревший предпросмотр не должен затереть снимок прошлого удаления.
        let ws=core.ws.lock().unwrap_or_else(|e|e.into_inner());
        let ids=core.filter_ids(&ws,p.get("filter"))?;
        if ids.is_empty() || ids!=p.get("ids").str_list(){return Err("Список работ изменился. Повторите выбор.".into())}
    }
    // перед удалением запоминаем состояние — его вернёт «Отменить»
    let undoable = match method {
        "remove" => Some("удаление"),
        "clear" => Some(if p.get("kind").str_or("") == "tasks" { "очистка заданий" } else { "очистка работ" }),
        "merge_works" => Some("объединение работ"),
        "group_delete" => Some("удаление группы"),
        "journal_clear" => Some("очистка оценок группы"),
        "journal_student" => Some(if p.get("action").str_or("") == "delete" { "удаление студента" } else { "переименование студента" }),
        "journal_roster" if p.get("names").as_arr().is_empty() => Some("удаление списка группы"),
        "journal_topic" if p.get("action").str_or("") == "delete" => Some("удаление темы"),
        "journal_topic" if p.get("action").as_str() == Some("rename") && p.get("merge_existing").bool_or(false) => Some("объединение тем"),
        "journal_topics_clear" => Some("удаление тем группы"),
        "journal_semesters" => Some("семестры тем"),
        "journal_semester_periods" => Some("календарь семестров"),
        "journal_calcs" => Some("расчётные столбцы"),
        "schedule_apply" => Some("даты по графику занятий"),
        "journal_lesson" if p.get("remove").bool_or(false) => Some("удаление занятия"),
        "journal_lessons_add" => Some("занятия"),
        "journal_marks" => Some("отметки посещаемости"),
        "journal_set" => Some("оценка или комментарий журнала"),
        "journal_import_xlsx" if !p.get("dry").bool_or(true) => Some("загрузка журнала из Excel"),
        "journal_topics_move" if p.get("move").bool_or(false) => Some("перенос тем в другую группу"),
        "moodle_ws_dates" | "moodle_ics_dates" if !p.get("dry").bool_or(true) => Some("сроки из Moodle"),
        "journal_fill" => Some("«2» несдавшим"),
        "journal_variants" if !p.get("merge").bool_or(true) || p.get("variants").as_obj().len() > 1 => Some("раздача вариантов"),
        _ => None,
    };
    let journal_undo = matches!(method,
        "journal_set" | "journal_marks" | "journal_lessons_add" | "journal_lesson" | "journal_attendance_clear" |
        "journal_group_rule" | "journal_group_grade" | "journal_semester_credit" |
        "journal_attestation_fix" | "journal_fill" | "journal_calcs");
    #[cfg(not(feature="checking-only"))]
    super::journal_versions::before(core,method,p)?;
    #[cfg(not(feature="journal-only"))]
    super::workspace_preflight::before(core,method,p)?;
    let undo_token = journal_undo.then(|| core.journal_undo_token()).flatten();
    if let Some(what) = undoable {
        if journal_undo { core.snapshot_journal(what)?; }
        else { core.snapshot(what)?; }
    }
    let res = handle_inner(core, method, p);
    #[cfg(not(feature="journal-only"))]
    if res.is_ok() && matches!(method,"remove"|"clear"|"merge_works"|"operation_apply"|"group_delete"){
        super::review_drafts::prune(core);
    }
    if journal_undo && res.is_ok() {
        // Отмена не должна восстановить сессию или затереть оценки, записанные позже.
        if let Err(e) = core.finish_journal_undo(undo_token.as_deref()) {
            core.log(&format!("Не удалось подтвердить снимок журнала для отмены: {e}"));
        }
    }
    // удалили работы — распакованные из архивов Moodle файлы больше не нужны
    if res.is_ok() && matches!(method, "remove" | "clear" | "merge_works" | "undo" | "backup_restore") {
        core.cleanup_moodle();
    }
    res
}

pub(super) fn handle_inner(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    #[cfg(feature = "checking-only")]
    { dispatch_inner(core, method, p) }
    #[cfg(not(feature = "checking-only"))]
    { handle_with_attestation(core, method, p) }
}

#[cfg(not(feature = "checking-only"))]
fn handle_with_attestation(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    let mut result = dispatch_inner(core, method, p)?;
    let affects_marks = match method {
        "journal_import_xlsx" => !p.get("dry").bool_or(true),
        "journal_set" | "journal_add" | "journal_topic" | "journal_fill" | "journal_semesters" | "journal_assign_subject"
        | "moodle_import_grades" | "journal_retry" => !p.get("dry").bool_or(false),
        "journal_group_rule" => true,
        "set_settings" => !p.get("settings").get("attestation_rules").is_null(),
        _ => false,
    };
    if affects_marks && core.app_mode() != super::app_mode::Mode::Checking && (!core.settings().get("attestation_rules").as_obj().is_empty() || !core.journal.lock().unwrap_or_else(|e|e.into_inner()).unassigned_rules.is_empty()) {
        let view = journal_view(core, &Json::obj());
        if super::attestation::remember(core, &view, None)? && !result.get("groups").is_null() && !result.get("filter").is_null() {
            result.set("groups", journal_view(core, p).get("groups").clone());
        }
    }
    Ok(result)
}

fn dispatch_inner(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    #[cfg(not(feature="checking-only"))]
    if method.starts_with("journal_workbench_"){return super::journal_workbench::handle(core,method,p);}
    match method {
        "state" => Ok(core.state_json()),
        "pdf_native_status" => Ok(super::parser_worker::pdf_status()),
        "pdf_native_notices"=>super::parser_worker::pdf_notices(),
        "pdf_native_text" | "pdf_native_page" => {
            let raw=p.get("b64").as_str().ok_or("Нет данных PDF")?;
            if raw.len()>(64usize<<20).div_ceil(3)*4 {return Err("PDF превышает 64 МиБ".into())}
            let b=b64_decode(raw);if b.len()>64<<20||!b.starts_with(b"%PDF-"){return Err("Неверный формат PDF".into())}
            if method=="pdf_native_text" {super::parser_worker::pdf_text(&b)} else {
                let page=p.get("page").as_f64().filter(|v|v.fract()==0.&&*v>=1.&&*v<=600.).ok_or("Неверный номер страницы")?;
                super::parser_worker::pdf_render(&b,page as i32)
            }
        },

        "set_app_mode" => settings_api::set_app_mode(core, p),
        "operation_preview" | "operation_apply" | "operation_history" | "operation_restore" | "intake_plan" => super::operations::handle(core,method,p),
        #[cfg(not(feature = "journal-only"))]
        name if name.starts_with("validation_") => super::validation::handle(core, name, p),

        "undo" => {
            let what = core.undo()?;
            Ok(core.state_json().with("undone", what))
        }

        #[cfg(not(feature = "checking-only"))]
        "journal_storage_status" => super::journal_store::status(core),
        #[cfg(not(feature = "checking-only"))]
        "journal_storage_switch" => super::journal_store::switch(core, p.get("target").as_str().unwrap_or(""),p.get("confirmed").bool_or(false)),
        #[cfg(not(feature = "checking-only"))]
        "journal_sqlite_rehearsal" => super::journal_sqlite::run(core, p.get("confirmed").bool_or(false)),

        #[cfg(not(feature="checking-only"))]
        "version_history_health" | "version_history_list" | "version_history_create" | "version_history_preview" | "version_history_restore" | "version_history_read" | "version_history_export" =>
            super::journal_versions::handle(core,method,p),

        #[cfg(not(feature="journal-only"))]
        "workspace_backup_list" => super::workspace_preflight::list(core),

        "backups" => {
            core.ensure_backup_scope()?;
            Ok(Json::obj().with("list", core.backups()).with("dir", core.data_dir.join("backups").to_string_lossy().to_string()))
        }

        "backup_restore" => {
            core.restore_backup(&p.get("name").str_or(""))?;
            Ok(core.state_json())
        }

        "backup_now" => {
            core.backup_local(true)?;
            // и в свою папку — заново, даже если сегодня копия уже была
            let ext = core.backup_external(true);
            Ok(Json::obj().with("list", core.backups()).with("dir", core.data_dir.join("backups").to_string_lossy().to_string()).with("external", match &ext { Ok(Some(p)) => Json::from(p.as_str()), _ => Json::Null }).with("external_error", match &ext { Err(e) => Json::from(e.as_str()), _ => Json::Null }))
        }

        #[cfg(not(feature = "journal-only"))]
        "add_paths" => imports::add_paths(core, p),

        #[cfg(not(feature = "journal-only"))]
        "ctt" => Ok(super::ctt::analyze(core,p)),
        #[cfg(not(feature="journal-only"))]
        "review_passports" => {
            if core.settings().get("blind_review").bool_or(false){return Err("Паспорта недоступны в обезличенном режиме.".into());}
            let ws=core.ws.lock().unwrap_or_else(|e|e.into_inner());
            let w=ws.works.iter().find(|w|Some(w.id.as_str())==p.get("id").as_str()).ok_or("Работа не найдена")?;
            Ok(Json::from(w.passports.iter().filter(|v|v.get("schema").as_f64()==Some(1.)).cloned().collect::<Vec<_>>()))
        },
        #[cfg(not(feature = "journal-only"))]
        "set_work_tag" => super::review::set_tag(core, p),
        #[cfg(not(feature = "journal-only"))]
        "review_preset" => super::review::edit_preset(core, p),
        #[cfg(not(feature = "journal-only"))]
        "filter_works" => review::filter_works(core, p),
        #[cfg(not(feature = "journal-only"))]
        "remove" => {
            let id = p.get("id").str_or("");
            let removed;
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let prior_works=ws.works.iter().map(|w|w.submission_id.clone()).collect::<std::collections::BTreeSet<_>>();
                let prior_sets=ws.sets.iter().map(|s|s.id.clone()).collect::<std::collections::BTreeSet<_>>();
                if !p.get("filter").is_null(){
                    let ids=core.filter_ids(&ws,p.get("filter"))?;
                    if ids.is_empty() || ids!=p.get("ids").str_list(){return Err("Список работ изменился. Повторите выбор.".into())}
                    let ids=ids.into_iter().collect::<std::collections::HashSet<_>>();
                    ws.works.retain(|w|!ids.contains(&w.id));
                    ws.outcomes.retain(|id,_|!ids.contains(id));
                } else if p.get("kind").as_str() == Some("set") {
                    core.remove_set(&mut ws, &id)?;
                } else if p.get("kind").str_or("") == "tasks" {
                    core.project_set_instructions(&ws, true, |d| (d.id != id).then(|| d.set_id()))?;
                    ws.tasks.retain(|t| t.id != id);
                    let mut w2 = std::mem::take(&mut *ws);
                    core.rebuild_sets(&mut w2);
                    *ws = w2;
                } else {
                    ws.works.retain(|w| w.id != id);
                    ws.outcomes.remove(&id);
                }
                removed=(prior_works.into_iter().filter(|id|!ws.works.iter().any(|w|&w.submission_id==id)).collect::<Vec<_>>(),prior_sets.into_iter().filter(|id|!ws.sets.iter().any(|s|&s.id==id)).collect::<Vec<_>>());
            }
            core.compute_plagiarism();
            core.try_save_session()?;
            if !removed.0.is_empty()||!removed.1.is_empty(){
                super::chat::invalidate(core);
                super::chat::store::delete_owners(core,&removed.0,&removed.1)?;
            }
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "clear" => {
            let removed;
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let prior_works=ws.works.iter().map(|w|w.submission_id.clone()).collect::<std::collections::BTreeSet<_>>();
                let prior_sets=ws.sets.iter().map(|s|s.id.clone()).collect::<std::collections::BTreeSet<_>>();
                match p.get("kind").str_or("").as_str() {
                    "tasks" => {
                        core.project_set_instructions(&ws, true, |_| None)?;
                        ws.tasks.clear();
                        core.rebuild_sets(&mut ws);
                    }
                    "results" => {
                        for o in ws.outcomes.values_mut() {
                            *o = Outcome { status: "pending".into(), ..Default::default() };
                        }
                    }
                    _ => {
                        ws.works.clear();
                        ws.outcomes.clear();
                        ws.plag.clear();
                        ws.comparison_ignored.clear();
                    }
                }
                removed=(prior_works.into_iter().filter(|id|!ws.works.iter().any(|w|&w.submission_id==id)).collect::<Vec<_>>(),prior_sets.into_iter().filter(|id|!ws.sets.iter().any(|s|&s.id==id)).collect::<Vec<_>>());
            }
            core.try_save_session()?;
            if !removed.0.is_empty()||!removed.1.is_empty(){
                super::chat::invalidate(core);
                super::chat::store::delete_owners(core,&removed.0,&removed.1)?;
            }
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "set_doc_kind" => {
            let id = p.get("id").str_or("");
            let kind = super::assign::DocKind::from_code(&p.get("kind").str_or("task"));
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(code) = p.get("code").as_str() {
                    core.project_set_instructions(&ws, true, |t| Some(if t.id == id {
                        super::assign::set_key(code, &t.scope, &t.semester)
                    } else { t.set_id() }))?;
                }
                if let Some(t) = ws.tasks.iter_mut().find(|t| t.id == id) {
                    t.kind = kind;
                }
                if let Some(code) = p.get("code").as_str() {
                    if let Some(t) = ws.tasks.iter_mut().find(|t| t.id == id) {
                        t.code = code.to_string();
                    }
                }
                let mut w2 = std::mem::take(&mut *ws);
                core.rebuild_sets(&mut w2);
                *ws = w2;
            }
            core.save_session();
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "set_work_assignment" | "set_work_group" => {
            let id = p.get("id").str_or("");
            let assign = method == "set_work_assignment";
            let group = p.get(if assign { "new_group" } else { "group" }).str_or("").trim().to_owned();
            if !assign && group.is_empty() { return Err("Укажите группу".into()); }
            let count = {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let ids = p.get("ids").str_list();
                let selected = |w: &super::core::Work| (assign && (w.id == id || id == "*")) || ids.contains(&w.id);
                let mut reset = std::collections::HashSet::new();
                let mut transferable = std::collections::HashMap::new();
                let mut count = 0usize;
                // Сначала проверяем всю выборку. Смена группы тоже способна
                // поменять автоматически выбранную ПР или её эталон.
                for w in ws.works.iter().filter(|w| selected(w)) {
                    if assign { Core::check_work_selection(&ws, p, &w.semester)?; }
                    let moving = !group.is_empty() && w.group != group;
                    let old = ws.outcomes.get(&w.id);
                    let reviewed = old.is_some_and(Outcome::has_review_data);
                    if !moving && !reviewed && !old.is_some_and(|o| o.status == "error") { continue; }
                    // Авторежим и явный выбор той же ПР равнозначны. Номер ПР
                    // сам по себе недостаточен: у групп могут быть разные наборы.
                    let mut next = w.clone();
                    if assign { next.select_assignment(p); }
                    if moving { next.group = group.clone(); }
                    let prior = core.set_for_work(&ws, w).map(|s| &s.id);
                    // None (авто) и Some("") (свободная без пожелания) различаются,
                    // даже когда ни у одного режима нет подходящего набора.
                    if w.semester != next.semester || w.free_note != next.free_note
                        || prior != core.set_for_work(&ws, &next).map(|s| &s.id) {
                        reset.insert(w.id.clone());
                        if reviewed { count += 1; }
                    } else if moving && super::edition::FULL && core.app_mode() != super::app_mode::Mode::Checking {
                        let key = prior.cloned().unwrap_or_else(|| if w.free_check() { "__free".into() } else { "__none".into() });
                        transferable.insert(w.id.clone(), key);
                    }
                }
                if count > 0 && !p.get("reset_results").bool_or(false) {
                    if p.get("confirm_if_needed").bool_or(false) {
                        return Ok(Json::obj().with("needs_reset", count));
                    }
                    return Err("После смены задания, семестра или пожелания работу нужно проверить заново. Подтвердите сброс результата.".into());
                }
                // Только после разрешения заданий: set_for_work сам читает журнал.
                let journal = if group.is_empty() { None } else {
                    let mut journal = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                    journal.ensure_readable()?;
                    let mut j = journal.clone();
                    let mut changed = false;
                    for w in ws.works.iter().filter(|w| transferable.contains_key(&w.id)) {
                        // Совпадения имени файла недостаточно: нет связи со сдачей —
                        // оставляем историческую оценку на прежнем месте.
                        let source = if w.group.is_empty() { "Без группы" } else { &w.group };
                        let targets: Vec<_> = j.entries.iter().enumerate()
                            .filter(|(_,e)| e.group == source && e.origin.as_ref().is_some_and(|o|
                                o.submission_id == w.submission_id && o.semester == w.semester
                                && o.assignment_id == transferable[&w.id]))
                            .map(|(i,e)| (i, e.code.clone(), e.student.clone())).collect();
                        for (i, code, name) in targets {
                            let mut topic = j.topic(source, &code);
                            let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
                            let term = j.topic_dates(source, &code, &topic, tz).1;
                            let label = super::journal::topic_label(&code);
                            let key = j.topic_key_in(&group, label, &topic.subject, &term, "")
                                .unwrap_or_else(|| j.fresh_topic_key(&group, label, &topic.subject, &term));
                            if j.entries.iter().any(|e| e.group == group && e.code == key && e.student == name) {
                                return Err(format!("В группе «{group}» уже занята ячейка «{label}» для {name}."));
                            }
                            let student_id = j.author(&group, &name).id;
                            j.entries[i].group = group.clone();
                            j.entries[i].code = key.clone();
                            if let Some(origin) = &mut j.entries[i].origin { origin.student_id = student_id; }
                            if j.topic(&group, &key).is_empty() {
                                topic.semester = term;
                                j.set_topic(&group, &key, topic);
                            }
                            changed = true;
                        }
                    }
                    if changed {
                        j.save()?;
                        *journal = j;
                    }
                    Some(journal)
                };
                let super::core::Workspace { works, outcomes, .. } = &mut *ws;
                for w in works.iter_mut().filter(|w| selected(w)) {
                    if assign { w.select_assignment(p); }
                    if let Some(j) = journal.as_ref().filter(|_| w.group != group) {
                        for author in &mut w.approved_authors {
                            *author = j.author(&group, &j.author_name(&w.group, author));
                        }
                        if let Some(primary) = w.approved_authors.first() { w.student = primary.name.clone(); }
                        w.group = group.clone();
                    }
                    if reset.contains(&w.id) {
                        if let Some(o) = outcomes.get_mut(&w.id) { w.retire(o); }
                    }
                }
                count
            };
            if !group.is_empty() || p.get("semester").as_str().is_some() {
                core.compute_plagiarism();
            }
            core.save_session();
            Ok(core.state_json().with("reset_count", count))
        }

        #[cfg(not(feature = "journal-only"))]
        "set_task_semester" => {
            let set = p.get("set").str_or("");
            let semester = p.get("semester").as_str().ok_or("Укажите семестр")?.trim();
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                core.move_set_semester(&mut ws, &set, semester)?;
            }
            core.compute_plagiarism();
            core.save_session();
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "set_task_scope" => {
            // для кого задания: по id набора (все его файлы) или по id файлов
            let scope = p.get("scope").str_or("").trim().to_string();
            let set_id = p.get("set").str_or("");
            let ids = p.get("ids").str_list();
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                core.project_set_instructions(&ws, true, |t| Some(if ids.contains(&t.id) || (!set_id.is_empty() && t.set_id() == set_id) {
                    super::assign::set_key(&t.code, &scope, &t.semester)
                } else { t.set_id() }))?;
                for t in ws.tasks.iter_mut() {
                    if ids.contains(&t.id) || (!set_id.is_empty() && t.set_id() == set_id) {
                        t.scope = scope.clone();
                    }
                }
                let mut w2 = std::mem::take(&mut *ws);
                core.rebuild_sets(&mut w2);
                *ws = w2;
            }
            core.save_session();
            Ok(core.state_json())
        }

        "group_save" => {
            let name = p.get("name").str_or("").trim().to_string();
            let old = p.get("old_name").str_or("").trim().to_string();
            if name.is_empty() {
                return Err("Укажите название группы".into());
            }
            #[cfg(not(feature = "journal-only"))]
            let proposed_scope = |t: &super::assign::TaskDoc| Some(if t.scope == old {
                super::assign::set_key(&t.code, &name, &t.semester)
            } else { t.set_id() });
            #[cfg(not(feature = "journal-only"))]
            if !old.is_empty() && old != name {
                core.project_set_instructions(&core.ws.lock().unwrap_or_else(|e| e.into_inner()), false, proposed_scope)?;
            }
            {
                let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                if !old.is_empty() && old != name {
                    #[cfg(feature="checking-only")]
                    if super::edition::has_private_roster(&j.path,&old)? {return Err(super::edition::NEED_FULL.into());}
                    if cfg!(feature = "checking-only") && (j.entries.iter().any(|e| e.group == old)
                        || j.topics.contains_key(&old) || j.lessons.contains_key(&old) || j.attend.contains_key(&old)
                        || j.averages.contains_key(&old) || j.calcs.contains_key(&old) || j.attestation_history.contains_key(&old)
                        || j.unassigned_rules.contains_key(&old) || j.assigned_subjects.contains_key(&old)
                        || j.sem_periods.iter().any(|period| period.groups.contains(&old))) {
                        return Err("У этой группы есть данные журнала. Переименуйте её в полной версии.".into());
                    }
                    if cfg!(feature = "journal-only") {
                        let path = core.data_dir.join("session.json");
                        if path.try_exists().map_err(|e| e.to_string())? {
                            let saved = super::vault::read_to_string(path).map_err(|e| e.to_string())?;
                            let session = json::parse(&saved)?;
                            if session.get("works").as_arr().iter().any(|w| w.get("group").str_or("") == old)
                                || session.get("tasks").as_arr().iter().any(|t| t.get("scope").str_or("") == old) {
                                return Err("У этой группы есть работы или задания. Переименуйте её в полной версии.".into());
                            }
                        }
                    }
                    if j.has_group(&name) {
                        return Err(format!("Группа «{}» уже есть", name));
                    }
                    j.rename_group(&old, &name);
                }
                // «Новая группа» с названием существующей: не затираем её список студентов
                if old.is_empty() && !p.get("roster").is_null() && (j.rosters.contains_key(&name) || j.entries.iter().any(|e| e.group == name)) {
                    return Err(format!("Группа «{}» уже есть — откройте её из списка, чтобы изменить", name));
                }
                let program = p.get("program").str_or("").trim().to_string();
                let note = p.get("note").str_or("");
                match j.groups.iter_mut().find(|g| g.name == name) {
                    Some(g) => {
                        g.program = program;
                        g.note = note;
                    }
                    None => j.groups.push(super::journal::GroupInfo { name: name.clone(), program, note }),
                }
                if !p.get("roster").is_null() {
                    let names: Vec<String> = p
                        .get("roster")
                        .str_list()
                        .into_iter()
                        .map(|n| n.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')' || c == ' ' || c == '\t').trim().to_string())
                        .filter(|n| !n.is_empty())
                        .collect();
                    if names.is_empty() {
                        j.rosters.remove(&name);
                        j.assigned.remove(&name);
                        j.teams.remove(&name);
                    } else {
                        if let Some(m) = j.assigned.get_mut(&name) {
                            m.retain(|k, _| names.contains(k));
                        }
                        if let Some(m) = j.teams.get_mut(&name) {
                            m.retain(|k, _| names.contains(k));
                        }
                        j.rosters.insert(name.clone(), names);
                    }
                }
                j.save()?;
            }
            #[cfg(not(feature = "journal-only"))]
            if !old.is_empty() && old != name {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                core.project_set_instructions(&ws, true, proposed_scope)?;
                for w in ws.works.iter_mut() {
                    if w.group == old {
                        w.group = name.clone();
                    }
                }
                for t in ws.tasks.iter_mut() {
                    if t.scope == old {
                        t.scope = name.clone();
                    }
                }
                core.rebuild_sets_preserving_results(&mut ws);
            }
            core.save_session();
            Ok(core.state_json())
        }

        "group_delete" => {
            // с entries=true — вместе с оценками журнала, темами и календарём
            let name = p.get("name").str_or("");
            {
                let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                j.delete_group(&name, p.get("entries").bool_or(false));
                j.save()?;
            }
            // работы этой группы в текущей проверке — иначе группа тут же вернётся в списки
            #[cfg(not(feature = "journal-only"))]
            if p.get("works").bool_or(false) {
                {
                    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                    let ids: Vec<String> = ws.works.iter().filter(|w| w.group == name).map(|w| w.id.clone()).collect();
                    ws.works.retain(|w| w.group != name);
                    for id in &ids {
                        ws.outcomes.remove(id);
                    }
                }
                core.compute_plagiarism();
                core.save_session();
                core.cleanup_moodle();
            }
            Ok(core.state_json().with("journal", journal_view(core, &p)))
        }

        "programs_save" => {
            let list = p.get("programs").str_list();
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                st.set("programs", list);
            }
            core.save_settings();
            Ok(core.state_json())
        }

        #[cfg(not(feature="journal-only"))]
        "pdf_native_prepare" => super::parser_worker::prepare_pdf(core,p),
        #[cfg(not(feature="journal-only"))]
        "set_pdf_text"|"set_pages"|"set_pdf_images"|"set_source_text"=>Err("Устаревший путь подготовки PDF отключён. Используйте изолированный ридер Evalvium.".into()),

        #[cfg(not(feature="journal-only"))]
        "edit_photo_page" => super::photo_edit::apply(core,p),
        #[cfg(not(feature="journal-only"))]
        "edit_photo_source" => super::photo_edit::source(core,p),
        #[cfg(not(feature="journal-only"))]
        "save_annotated_png" => super::photo_edit::export_annotation(core,p),

        // уменьшенное интерфейсом большое фото (или failed — отправим как есть)
        #[cfg(not(feature = "journal-only"))]
        "set_page_image" => review::set_page_image(core, p),

        // несколько файлов (страницы-фото, второй документ) — одна работа
        #[cfg(not(feature = "journal-only"))]
        "merge_works" => imports::merge_works(core, p),

        #[cfg(not(feature = "journal-only"))]
        ipc::ImageCmd::NAME => ipc::ImageCmd::call(p, |args| review::work_image(core, args)),

        #[cfg(not(feature = "journal-only"))]
        "read_file_b64" => {
            let id = p.get("id").str_or("");
            let page = p.get("page").as_f64().map(|x| x as i64);
            if let Some(si) = p.get("source").as_f64() {
                let path = {
                    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                    ws.works.iter().find(|w| w.id == id).and_then(|w| w.pending_pdf.get(si.max(0.0) as usize).cloned())
                }
                .ok_or("файл не найден")?;
                let data = super::vault::read_document(&path).map_err(|e| e.to_string())?;
                return Ok(Json::obj().with("b64", b64(&data)).with("name", super::core::file_name(&path).as_str()));
            }
            let path = {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                match page {
                    Some(i) => ws.works.iter().find(|w| w.id == id).and_then(|w| w.pages.get(i.max(0) as usize)).map(|pg| if !pg.ready && super::raster_import::is_avif(&pg.src) {pg.original.clone().unwrap_or_else(|| pg.src.clone())} else {pg.file.clone()}),
                    None => ws.works.iter().find(|w| w.id == id).map(|w| w.path.clone()).or_else(|| ws.tasks.iter().find(|t| t.id == id).map(|t| t.path.clone())),
                }
            }
            .ok_or("файл не найден")?;
            let b = super::vault::read_document(&path).map_err(|e| e.to_string())?;
            Ok(Json::obj().with("b64", b64(&b)))
        }

        #[cfg(not(feature = "journal-only"))]
        "review_draft_get" | "review_draft_set" | "review_draft_clear" => super::review_drafts::handle(core,method,p),

        #[cfg(not(feature = "journal-only"))]
        "work" => review::work(core, p),

        #[cfg(not(feature = "journal-only"))]
        "assignment" => {
            let code = p.get("code").str_or("");
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let s = ws.sets.iter().find(|s| s.id == code)
                .or_else(|| ws.sets.iter().find(|s| s.code == code && s.semester.is_empty())).ok_or("набор не найден")?;
            Ok(s.to_json(true).with("general_key", &s.general_key))
        }

        #[cfg(not(feature = "journal-only"))]
        "sound_generate" | "sound_store" | "sound_read" => super::sounds::handle(core, method, p),
        "set_settings" => settings_api::set_settings(core, p),

        "reset_settings" => settings_api::reset_settings(core),

        #[cfg(not(feature = "journal-only"))]
        "list_models" => settings_api::list_models(core, p),

        #[cfg(not(feature = "journal-only"))]
        "provider_info" => settings_api::provider_info(core, p),

        #[cfg(not(feature = "journal-only"))]
        "lmstudio_reload" => {
            let prov = request_provider(core, p.get("provider"));
            let ctx = p.get("ctx").i64_or(16384).clamp(1024, 1_048_576);
            if prov.model.is_empty() {
                return Err("Сначала выберите модель".into());
            }
            let out = grader::lmstudio_reload(&prov.model, ctx)?;
            let now = grader::detect_context(core, &prov);
            Ok(Json::obj().with("output", out.chars().rev().take(400).collect::<String>().chars().rev().collect::<String>()).with("current_ctx", now))
        }

        #[cfg(not(feature = "journal-only"))]
        "test_provider" => settings_api::test_provider(core, p),

        #[cfg(not(feature = "journal-only"))]
        "detect_local" => {
            let mut out = Json::arr();
            for (kind, url) in [("lmstudio", "http://localhost:1234/v1"), ("ollama", "http://localhost:11434"), ("llamacpp", "http://localhost:8080/v1")] {
                let prov = Provider::from_json(&Json::obj().with("kind", kind).with("base_url", url));
                let r = llm::list_models(core.http.as_ref(), &prov);
                let info = if kind == "lmstudio" && r.is_ok() { ctx_info_json(core, &prov) } else { Json::arr() };
                out.push(
                    Json::obj()
                        .with("kind", kind)
                        .with("url", url)
                        .with("online", r.is_ok())
                        .with("models", r.clone().unwrap_or_default())
                        .with("ctx", info)
                        .with("error", r.err()),
                );
            }
            Ok(out)
        }

        #[cfg(not(feature = "journal-only"))]
        "check_privacy" => review::check_privacy(core, p),
        #[cfg(not(feature = "journal-only"))]
        "start_check" => review::start_check(core, method, p),

        #[cfg(not(feature = "journal-only"))]
        "dequeue" => grader::dequeue(core, &p.get("ids").str_list(), request_run_id(&p)),
        #[cfg(not(feature = "journal-only"))]
        "enqueue" => grader::enqueue(core, super::privacy::verify(core, method, p)?, request_run_id(&p)),
        #[cfg(not(feature = "journal-only"))]
        "cancel_check" => grader::stop(core, request_run_id(&p), false),

        // пробный прогон: 3–5 уже оценённых работ заново текущей моделью, без сохранения
        #[cfg(not(feature = "journal-only"))]
        "trial_start" => review::trial_start(core, method, p),

        #[cfg(not(feature = "journal-only"))]
        "trial_stop" => review::trial_stop(core),

        #[cfg(not(feature = "journal-only"))]
        "pause_check" => grader::stop(core, request_run_id(&p), true),

        // видеопамять и обычная скорость модели (для карточки скорости)
        #[cfg(not(feature = "journal-only"))]
        "perf_info" => {
            let mut o = Json::obj();
            if let Some(g) = super::perf::gpu() {
                o.set("gpu", Json::obj().with("name", g.name.as_str()).with("used_mb", g.used_mb).with("total_mb", g.total_mb));
            }
            if let Some(p) = grader::active_provider(core) {
                if let Some(u) = super::perf::usual_speed(core, &p.model) {
                    o.set("usual_tps", (u * 10.0).round() / 10.0);
                }
                o.set("model", p.model.as_str());
            }
            Ok(o)
        }

        #[cfg(not(feature = "journal-only"))]
        "resume_check" => review::resume_check(core, method, p),

        // Если приложение закрылось между сохранением последней оценки и
        // автозаписью, завершаем только запись в журнал, без повторного запуска.
        #[cfg(not(feature = "journal-only"))]
        "finish_checkpoint" | "pause_discard" => {
            if request_run_id(p).is_some_and(|id| id != core.run_id.load(Ordering::SeqCst)) {
                return Err("Очередь на паузе уже изменилась".into());
            }
            #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
            if method == "finish_checkpoint" {
                let ids = {
                    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                    if !ws.paused.is_empty() || ws.checkpoint.completed.is_empty() || !super::recovery::journal_auto_pending(core) {
                        return Err("Нет отложенной записи в журнал.".into());
                    }
                    super::recovery::validate(core, &ws, None)?;
                    ws.checkpoint.completed.clone()
                };
                core.journal_add_selected("", "", Some(&ids))?;
            }
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let saved = (ws.paused.clone(), ws.paused_fresh, ws.checkpoint.clone());
                super::recovery::discard(&mut ws);
                if let Err(e) = core.write_session_locked(&ws) {
                    (ws.paused, ws.paused_fresh, ws.checkpoint) = saved;
                    return Err(e);
                }
                for o in ws.outcomes.values_mut() {
                    if o.phase == "paused" {
                        o.phase.clear();
                        o.message.clear();
                    }
                }
            }
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "set_override" => review::set_override(core, p),

        // чему проверка научилась у преподавателя: сводка, очистка
        #[cfg(not(feature = "journal-only"))]
        "lessons" => {
            if p.get("action").str_or("") == "clear" {
                let n = super::lessons::lessons_clear(&core.data_dir, &p.get("code").str_or(""));
                return Ok(Json::obj().with("removed", n).with("summary", super::lessons::lessons_summary(&core.data_dir)));
            }
            Ok(super::lessons::lessons_summary(&core.data_dir))
        }

        // банк замечаний: list (code, all), add, delete
        "remarks" => {
            let dir = &core.data_dir;
            match p.get("action").str_or("list").as_str() {
                "add" => super::lessons::remark_add(dir, &p.get("text").str_or(""))?,
                "delete" => super::lessons::remark_delete(dir, &p.get("text").str_or("")),
                _ => {}
            }
            #[cfg(feature = "journal-only")]
            let code = p.get("code").str_or("");
            #[cfg(not(feature = "journal-only"))]
            let code = match p.get("id").as_str() {
                Some(id) => {
                    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                    ws.works.iter().find(|w| w.id == id).and_then(|w| core.set_for_work(&ws, w)).map(|s| s.topic()).unwrap_or_default()
                }
                None => p.get("code").str_or(""),
            };
            let all = p.get("all").bool_or(false);
            let list = super::lessons::remarks_list(dir, &code, if all { 400 } else { 14 }, all);
            Ok(Json::obj().with("remarks", Json::Arr(list.iter().map(super::lessons::remark_json).collect())))
        }

        #[cfg(not(feature = "journal-only"))]
        "ai_decide" => review::ai_decide(core, p),

        #[cfg(not(feature = "journal-only"))]
        "export_research" => super::research::export(core, p),

        #[cfg(not(feature = "journal-only"))]
        "report_preview" => review::report_preview(core, p),

        #[cfg(not(feature = "journal-only"))]
        "export" => exports::export(core, p),

        #[cfg(not(feature = "journal-only"))]
        "mcp_info" => {
            let client = McpClient::new(core.clone(), "инспектор");
            let init = client.initialize()?;
            let tools = client.list_tools()?;
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "Evalvium.exe".into());
            Ok(Json::obj()
                .with("server", init.get("serverInfo").clone())
                .with("protocol", init.get("protocolVersion").clone())
                .with("tools", Json::Arr(tools))
                .with("exe", exe.as_str())
                .with("config", mcp::client_config(&exe)))
        }

        #[cfg(not(feature = "journal-only"))]
        "mcp_call" => {
            let client = McpClient::new(core.clone(), "инспектор");
            client.raw(&p.get("method").str_or("tools/list"), p.get("params").clone())
        }

        #[cfg(not(feature = "journal-only"))]
        "prompt_preview" => review::prompt_preview(core, p),

        // ---------------------------------------------------------- защита и отзывы
        #[cfg(not(feature = "journal-only"))]
        "oral" => review::oral(core, p),

        #[cfg(not(feature = "journal-only"))]
        "feedback" => super::feedback::edit(core, p),

        #[cfg(not(windows))]
        "autostart" => Ok(Json::obj().with("supported", false).with("enabled", false).with("minimized", false)),
        #[cfg(windows)]
        "autostart" => settings_api::autostart(p),

        "friendly_errors_list" | "friendly_errors_clear" =>
            super::friendly_errors::handle(core,method,p),
        "diagnostic_status" | "diagnostic_system" | "diagnostic_set" | "diagnostic_preview" | "diagnostic_save" =>
            super::diagnostics::handle(core, method, p),

        ipc::InfoCmd::NAME => ipc::InfoCmd::call(p, |_| Ok(ipc::AppInfo{
            edition_marker: super::edition::MARKER.into(), version: env!("CARGO_PKG_VERSION").into(),
            build: crate::native_build().unwrap_or("").into(), data_dir: core.data_dir.to_string_lossy().into_owned(),
            exe: std::env::current_exe().map(|p|p.to_string_lossy().into_owned()).unwrap_or_default(), guide_path:None,
        })),

        #[cfg(not(feature = "journal-only"))]
        "llama_status" => {
            let mut s = super::llamacpp::status(core);
            if p.get("devices").bool_or(false) {
                s.set("devices", super::llamacpp::devices(core));
            }
            Ok(s)
        }

        #[cfg(not(feature = "journal-only"))]
        "subject_excel" => {
            let r = super::subject::run(core, &p.get("id").str_or(""), false);
            if r.get("excel").is_null() {
                return Err(r.get("warning").str_or("Для варианта этой работы нет контрольных подстановок"));
            }
            Ok(Json::obj().with("excel", r.get("excel").clone()))
        }
        #[cfg(not(feature = "journal-only"))]
        "subject_status" => Ok(super::subject_runtime::status(core)),
        #[cfg(not(feature = "journal-only"))]
        "subject_install" => super::subject_runtime::install(core),
        #[cfg(not(feature = "journal-only"))]
        "subject_execution_policy" => super::subject_runtime::set_execution_policy(core, p),
        #[cfg(not(feature = "journal-only"))]
        "subject_read_tests" => super::subject::read_tests(p),
        #[cfg(not(feature = "journal-only"))]
        "subject_save" => super::subject::save(core, p),
        #[cfg(not(feature = "journal-only"))]
        "llama_install" => {
            let v = p.get("variant").str_or("cuda");
            let bin = super::llamacpp::install(core, &v)?;
            let mut s = super::llamacpp::status(core);
            s.set("installed", bin);
            s.set("devices", super::llamacpp::devices(core));
            Ok(s)
        }

        #[cfg(not(feature = "journal-only"))]
        "llama_set_bin" => {
            let dir = p.get("dir").str_or("");
            let exe = std::path::Path::new(&dir).join(super::llamacpp::EXE);
            if !super::os_paths::executable(&exe) {
                return Err(format!("В папке нет исполняемого {} — выберите каталог установленного сервера", super::llamacpp::EXE));
            }
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut l = st.get("llama").clone();
                if l.is_null() {
                    l = Json::obj();
                }
                l.set("bin_dir", dir.as_str());
                st.set("llama", l);
            }
            core.save_settings();
            let mut s = super::llamacpp::status(core);
            s.set("devices", super::llamacpp::devices(core));
            Ok(s)
        }

        #[cfg(not(feature = "journal-only"))]
        "llama_scan" => {
            let dir = p.get("dir").str_or("");
            if !std::path::Path::new(&dir).is_dir() {
                return Err("Папка не найдена".into());
            }
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut l = st.get("llama").clone();
                if l.is_null() {
                    l = Json::obj();
                }
                l.set("models_dir", dir.as_str());
                st.set("llama", l);
            }
            core.save_settings();
            Ok(Json::obj().with("models", Json::Arr(super::llamacpp::scan_models(&dir))))
        }

        #[cfg(not(feature = "journal-only"))]
        "llama_start" => {
            let models = p.get("models").str_list();
            let opts = super::llamacpp::StartOpts {
                ctx: p.get("ctx").i64_or(16384).clamp(2048, 1_048_576),
                gpu: p.get("gpu").str_or("gpu"),
                kv_q8: p.get("kv_q8").bool_or(true),
                extra: p.get("extra").str_or(""),
            };
            // запоминаем выбор
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut l = st.get("llama").clone();
                if l.is_null() {
                    l = Json::obj();
                }
                l.set("selected", models.clone());
                l.set("ctx", opts.ctx);
                l.set("gpu", opts.gpu.as_str());
                l.set("kv_q8", opts.kv_q8);
                l.set("extra", opts.extra.as_str());
                st.set("llama", l);
            }
            core.save_settings();
            core.llama_cancel.store(false, Ordering::SeqCst);
            let started = super::llamacpp::start(core, &models, &opts)?;
            super::llamacpp::register(core, &started, opts.ctx);
            core.log(&format!("llama.cpp: запущено моделей — {}", started.len()));
            let mut st = core.state_json();
            st.set("llama", super::llamacpp::status(core));
            Ok(st)
        }

        // LM Studio и Ollama в один клик
        #[cfg(not(feature = "journal-only"))]
        "local_hardware" => Ok(super::ollama_hardware::report()),
        #[cfg(not(feature = "journal-only"))]
        "local_status" => Ok(super::localsrv::status(core)),
        #[cfg(not(feature = "journal-only"))]
        "local_install" => {
            let kind = p.get("kind").str_or("");
            let msg = super::localsrv::install(core, &kind)?;
            Ok(super::localsrv::status(core).with("message", msg))
        }
        #[cfg(not(feature = "journal-only"))]
        "local_start" => {
            let kind = p.get("kind").str_or("");
            let msg = super::localsrv::start(core, &kind)?;
            super::localsrv::ensure_provider(core, &kind, None, false)?;
            Ok(super::localsrv::status(core).with("message", msg))
        }
        #[cfg(not(feature = "journal-only"))]
        "local_stop" => {
            let kind = p.get("kind").str_or("");
            let msg = super::localsrv::stop(core, &kind)?;
            Ok(super::localsrv::status(core).with("message", msg))
        }
        #[cfg(not(feature = "journal-only"))]
        "local_pull" => {
            let kind = p.get("kind").str_or("");
            let model = p.get("model").str_or("");
            let owner = p.get("request_id").str_or("");
            if !owner.is_empty() && (kind != "ollama" || !p.get("confirmed").bool_or(false) || !super::ollama_hardware::allowed(&model) || owner.len()>80 || !owner.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-')) {
                return Err("Не подтверждена загрузка рекомендованной модели / Recommended download not confirmed".into());
            }
            let msg = super::localsrv::pull(core, &kind, &model,&owner)?;
            Ok(super::localsrv::status(core).with("message", msg))
        }
        #[cfg(not(feature = "journal-only"))]
        "local_cancel" => Ok(Json::obj().with("cancelled", super::localsrv::cancel(&p.get("request_id").str_or("")))),
        #[cfg(not(feature = "journal-only"))]
        "local_use" => {
            // выбрать модель сервера основной нейросетью
            let kind = p.get("kind").str_or("");
            let model = p.get("model").str_or("");
            let id = super::localsrv::ensure_provider(core, &kind, if model.is_empty() { None } else { Some(model.as_str()) }, p.get("activate").bool_or(true))?;
            Ok(Json::obj().with("id", id).with("settings", core.public_settings()))
        }

        #[cfg(not(feature = "journal-only"))]
        "llama_stop" => {
            core.llama_cancel.store(true, Ordering::SeqCst);
            let n = super::llamacpp::stop_all();
            Ok(Json::obj().with("stopped", n))
        }

        #[cfg(not(feature = "journal-only"))]
        "moodle_import" => imports::moodle_import(core, p),

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "moodle_import_grades" => imports::moodle_import_grades(core, p),

        #[cfg(not(any(feature="checking-only",feature="journal-only")))]
        "canvas_local_rows" | "canvas_courses" | "canvas_assignments" | "canvas_submissions" | "canvas_preview" | "canvas_apply" | "canvas_import" => super::canvas::handle(core,method,p),

        // ------------------------------------------------ Moodle напрямую (веб-службы)
        #[cfg(not(feature = "journal-only"))]
        "moodle_ws_connect" => {
            // адрес + ключ, или адрес + логин/пароль (ключ службы мобильного приложения)
            let url = super::moodle_ws::normalize_base(&p.get("url").str_or(""));
            if url.len() < 12 {
                return Err("Укажите адрес сайта Moodle, например https://moodle.college.ru".into());
            }
            let mut token = p.get("token").str_or("").trim().to_string();
            if token.is_empty() {
                let user = p.get("username").str_or("");
                let pass = p.get("password").str_or("");
                if user.trim().is_empty() || pass.is_empty() {
                    return Err("Укажите ключ доступа или логин и пароль от Moodle".into());
                }
                token = super::moodle_ws::get_token(&*core.http, &url, user.trim(), &pass, &p.get("service").str_or(""))?;
            }
            let ws = super::moodle_ws::Ws::new(&url, &token);
            let info = ws.site_info(&*core.http)?;
            let conf = Json::obj()
                .with("url", url.as_str())
                .with("token", token.as_str())
                .with("site", info.get("sitename").str_or("").as_str())
                .with("user", info.get("fullname").str_or("").as_str())
                .with("userid", info.get("userid").f64_or(0.0));
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut next = st.clone();
                next.set("moodle_ws", conf);
                core.write_settings_file(&next)?;
                *st = next;
            }
            core.log(&format!("Moodle: подключено к «{}» как {}", info.get("sitename").str_or(""), info.get("fullname").str_or("")));
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "moodle_ws_disconnect" => {
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let url = st.get("moodle_ws").get("url").clone();
                let mut next = st.clone();
                next.set("moodle_ws", Json::obj().with("url", url).with("token", "").with("site", "").with("user", "").with("userid", 0));
                core.write_settings_file(&next)?;
                *st = next;
            }
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "moodle_ws_courses" => {
            let (ws, uid) = moodle_ws_of(core)?;
            let list = ws.courses(&*core.http, uid)?;
            let courses: Vec<Json> = list.iter().map(|c| Json::obj().with("id", c.get("id").f64_or(0.0)).with("name", c.get("fullname").str_or("").as_str()).with("short", c.get("shortname").str_or("").as_str())).collect();
            Ok(Json::obj().with("courses", Json::Arr(courses)))
        }

        #[cfg(not(feature = "journal-only"))]
        "moodle_ws_course" => {
            // задания и группы курса
            let (ws, _) = moodle_ws_of(core)?;
            let cid = p.get("course").f64_or(0.0) as i64;
            let assigns: Vec<Json> = ws
                .assignments(&*core.http, cid)?
                .iter()
                .map(|a| Json::obj().with("id", a.get("id").f64_or(0.0)).with("name", a.get("name").str_or("").as_str()).with("duedate", a.get("duedate").f64_or(0.0)).with("grade", a.get("grade").f64_or(0.0)))
                .collect();
            let groups: Vec<Json> = ws.groups(&*core.http, cid).unwrap_or_default().iter().map(|g| Json::obj().with("id", g.get("id").f64_or(0.0)).with("name", g.get("name").str_or("").as_str())).collect();
            Ok(Json::obj().with("assignments", Json::Arr(assigns)).with("groups", Json::Arr(groups)))
        }

        #[cfg(not(feature = "journal-only"))]
        "moodle_ws_fetch" => {
            // ответы задания → папка как у архива «Скачать все ответы» → обычная загрузка из Moodle
            let (ws, _) = moodle_ws_of(core)?;
            let cid = p.get("course").f64_or(0.0) as i64;
            let aid = p.get("assign").f64_or(0.0) as i64;
            let mgroup = p.get("mgroup").f64_or(0.0) as i64;
            let users = ws.users(&*core.http, cid)?;
            let in_group = |u: &Json| mgroup == 0 || u.get("groups").as_arr().iter().any(|g| g.get("id").f64_or(0.0) as i64 == mgroup);
            let subs = ws.submissions(&*core.http, aid)?;
            let aname = p.get("assign_name").str_or("задание");
            let dest = core.data_dir.join("moodle").join(format!("{}-{}", super::moodle_ws::safe_name(&aname).chars().take(50).collect::<String>(), super::core::now_s()));
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            let (mut students, mut files, mut errors) = (0usize, 0usize, Vec::<String>::new());
            for s in subs.iter().filter(|s| s.status == "submitted" || !s.files.is_empty() || !s.text.trim().is_empty()) {
                let Some(u) = users.iter().find(|u| u.get("id").f64_or(0.0) as i64 == s.userid) else { continue };
                if !in_group(u) {
                    continue;
                }
                let full = u.get("fullname").str_or("");
                let base = format!("{}_{}_assignsubmission_file_", super::moodle_ws::safe_name(&full), s.userid);
                let mut any = false;
                for f in &s.files {
                    let dir = dest.join(&base);
                    let _ = std::fs::create_dir_all(&dir);
                    match ws.download(&*core.http, &f.url) {
                        Ok(b) => {
                            let fp = dir.join(super::moodle_ws::safe_name(&f.name));
                            if super::vault::write(&fp, &b).is_ok() {
                                // время сдачи — как в Moodle (по нему считается опоздание)
                                let t = if f.mtime > 0 { f.mtime } else { s.modified };
                                if t > 0 {
                                    if let Ok(fh) = std::fs::File::options().write(true).open(&fp) {
                                        let _ = fh.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(t));
                                    }
                                }
                                files += 1;
                                any = true;
                            }
                        }
                        Err(e) => errors.push(format!("{} — {}: {}", full, f.name, e)),
                    }
                }
                if !s.text.trim().is_empty() {
                    let fp = dest.join(format!("{}_{}_assignsubmission_onlinetext_onlinetext.html", super::moodle_ws::safe_name(&full), s.userid));
                    if super::vault::write(&fp, format!("<html><body>{}</body></html>", s.text)).is_ok() {
                        files += 1;
                        any = true;
                    }
                }
                if any {
                    students += 1;
                }
            }
            if students == 0 {
                let _ = std::fs::remove_dir_all(&dest);
                return Err(if errors.is_empty() { "В этом задании пока нет ответов студентов (с учётом выбранной группы)".into() } else { format!("Не удалось скачать ответы: {}", errors.join("; ")) });
            }
            core.log(&format!("Moodle: скачано ответов {} (файлов {}) из «{}»", students, files, aname));
            let mut p2 = p.clone();
            p2.set("path", dest.to_string_lossy().to_string());
            let mut st = handle_inner(core, "moodle_import", &p2)?;
            st.set("fetched", Json::obj().with("students", students).with("files", files).with("errors", errors));
            Ok(st)
        }

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "moodle_ws_grades" => {
            // оценки и отзывы курса из Moodle → тот же разбор, что у файла экспорта
            let (ws, _) = moodle_ws_of(core)?;
            let cid = p.get("course").f64_or(0.0) as i64;
            let mgroup = p.get("mgroup").f64_or(0.0) as i64;
            let only: Option<Vec<i64>> = if mgroup > 0 {
                Some(ws.users(&*core.http, cid)?.iter().filter(|u| u.get("groups").as_arr().iter().any(|g| g.get("id").f64_or(0.0) as i64 == mgroup)).map(|u| u.get("id").f64_or(0.0) as i64).collect())
            } else {
                None
            };
            let (rows, scales) = ws.grade_rows(&*core.http, cid, only.as_deref())?;
            if rows.len() < 2 {
                return Err("В курсе нет студентов с оценками (или у ключа нет доступа к журналу оценок)".into());
            }
            let mut p2 = p.clone();
            p2.set("rows", Json::Arr(rows.into_iter().map(|r| Json::Arr(r.into_iter().map(Json::from).collect())).collect()));
            p2.set("prefer", "value");
            let mut sc = Json::obj();
            for (h, m) in scales {
                sc.set(&h, m);
            }
            p2.set("scales", sc);
            handle_inner(core, "moodle_import_grades", &p2)
        }

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "moodle_ws_dates" | "moodle_ics_dates" => {
            // даты открытия и сроки сдачи заданий и тестов курса → темы журнала групп.
            // moodle_ics_dates — то же из экспорта календаря Moodle (.ics), без ключа веб-служб
            let ics = method == "moodle_ics_dates";
            let cid = p.get("course").f64_or(0.0) as i64;
            let groups = { let g = p.get("groups").str_list(); if g.is_empty() { vec![p.get("group").str_or("")] } else { g } };
            let groups: Vec<String> = groups.into_iter().filter(|g| !g.is_empty()).collect();
            if groups.is_empty() {
                return Err("Выберите группу журнала".into());
            }
            let dry = p.get("dry").bool_or(true);
            let overwrite = p.get("overwrite").bool_or(true);
            let create = p.get("create").bool_or(false);
            let tz = super::report::TZ_MIN.load(Ordering::Relaxed) * 60;
            let local = |t: f64| -> String {
                if t <= 0.0 { return String::new(); }
                let s = t as i64 + tz;
                let day = super::core::ymd(s);
                let sec = s.rem_euclid(86400);
                format!("{}T{:02}:{:02}", day, sec / 3600, (sec % 3600) / 60)
            };
            // элементы курса: (название, вид, выдано, срок)
            let mut items: Vec<(String, &str, String, String)> = Vec::new();
            let mut quiz_err = String::new();
            let mut courses: Vec<String> = Vec::new();
            if ics {
                let path = p.get("path").str_or("");
                let bytes = std::fs::read(&path).map_err(|e| format!("Не удалось прочитать «{}»: {}", path, e))?;
                let text = String::from_utf8_lossy(&bytes).to_string();
                if !text.contains("BEGIN:VCALENDAR") {
                    return Err("Это не файл календаря (.ics). В Moodle: «Календарь» → «Экспорт календаря» → «Экспорт».".into());
                }
                let only = p.get("ics_course").str_or("");
                for it in super::moodle::ics_items(&text, tz) {
                    if !it.course.is_empty() && !courses.contains(&it.course) {
                        courses.push(it.course.clone());
                    }
                    if !only.is_empty() && it.course != only {
                        continue;
                    }
                    items.push((it.name, it.kind, local(it.opens as f64).get(..10).unwrap_or("").to_string(), local(it.due as f64)));
                }
            } else {
            let (ws, _) = moodle_ws_of(core)?;
            for a in ws.assignments(&*core.http, cid)? {
                let due = if a.get("duedate").f64_or(0.0) > 0.0 { a.get("duedate").f64_or(0.0) } else { a.get("cutoffdate").f64_or(0.0) };
                items.push((a.get("name").str_or(""), "work", local(a.get("allowsubmissionsfromdate").f64_or(0.0)).get(..10).unwrap_or("").to_string(), local(due)));
            }
            if p.get("quizzes").bool_or(true) {
                match ws.quizzes(&*core.http, cid) {
                    Ok(list) => {
                        for q in list {
                            items.push((q.get("name").str_or(""), "test", local(q.get("timeopen").f64_or(0.0)).get(..10).unwrap_or("").to_string(), local(q.get("timeclose").f64_or(0.0))));
                        }
                    }
                    Err(e) => quiz_err = e,
                }
            }
            }
            let norm = |s: &str| s.to_lowercase().replace('ё', "е").split_whitespace().collect::<Vec<_>>().join(" ");
            let mut out = Vec::new();
            let (mut upd, mut created) = (0usize, 0usize);
            {
                let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                for g in &groups {
                    for (name, kind, issued, due) in &items {
                        if issued.is_empty() && due.is_empty() {
                            continue;
                        }
                        let guess = super::text::find_work_code(name).map(|c| super::moodle::sub_code(&c, name)).map(|c| if c == *name { super::text::find_work_code(name).unwrap_or_default() } else { c }).unwrap_or_default();
                        let mut keys = super::schedule::keys_of(name, "", kind);
                        // «Тестирование по разделу 1» ↔ «Тест 1» — после точных совпадений
                        if let Some(r) = keys.iter().find(|x| x.starts_with("тест:р") || x.starts_with("тест:м")).cloned() {
                            keys.push(format!("тест:{}", &r["тест:р".len()..]));
                        }
                        // Точный заголовок Moodle, затем название/шифр, затем ключ.
                        // Не меняем первый из нескольких столбцов с одинаковым шифром.
                        let term = j.semester_for(g, if issued.is_empty() { due.get(..10).unwrap_or("") } else { issued });
                        let subject = p.get("f_subject").str_or("");
                        let codes = j.codes_of(g);
                        let exact: Vec<_> = codes.iter().filter(|c| {
                            let t = j.topic(g, c);
                            let mname = t.moodle.split_once(':').map(|(_, m)| m.trim()).unwrap_or("");
                            !mname.is_empty() && norm(mname) == norm(name) && (subject.is_empty() || subject == t.subject)
                        }).collect();
                        let matches: Vec<_> = codes.iter().filter(|c| {
                            let t = j.topic(g, c);
                            if !subject.is_empty() && subject != t.subject { return false; }
                            let label = super::journal::topic_label(c);
                            if !exact.is_empty() { return exact.contains(c); }
                            (!t.title.is_empty() && norm(&t.title) == norm(name)) || norm(label) == norm(name)
                                || (!guess.is_empty() && label == guess)
                                || {
                                    let ks = super::schedule::keys_of(label, &t.title, &j.kind_of(g, c));
                                    keys.iter().filter(|k| !k.starts_with("txt:")).any(|k| ks.contains(k))
                                }
                        }).collect();
                        let (found, ambiguous) = match matches.as_slice() {
                            [] => (None, false),
                            [code] => (Some((*code).clone()), false),
                            _ => {
                                let in_term: Vec<_> = matches.iter().filter(|c| {
                                    let t = j.topic(g, c);
                                    !term.is_empty() && j.topic_dates(g, c, &t, tz).1 == term
                                }).collect();
                                match in_term.as_slice() { [c] => (Some((***c).clone()), false), _ => (None, true) }
                            }
                        };
                        let label = if guess.is_empty() { name.chars().take(60).collect::<String>() } else { guess.clone() };
                        let code = found.clone().unwrap_or_else(|| j.fresh_topic_key(g, &label, &subject, &term));
                        let old = j.topic(g, &code);
                        let new_issued = if !issued.is_empty() && (overwrite || old.issued.is_empty()) { issued.clone() } else { old.issued.clone() };
                        let new_due = if !due.is_empty() && (overwrite || old.deadline.is_empty()) { due.clone() } else { old.deadline.clone() };
                        let action = if ambiguous { "skip" } else if found.is_some() { if new_issued != old.issued || new_due != old.deadline { "update" } else { "same" } } else if create { "create" } else { "skip" };
                        out.push(Json::obj().with("group", g.as_str()).with("moodle", name.as_str()).with("kind", *kind).with("code", code.as_str()).with("code_label", super::journal::topic_label(&code)).with("ambiguous", ambiguous).with("exists", found.is_some()).with("old_issued", old.issued.as_str()).with("old_deadline", old.deadline.as_str()).with("issued", new_issued.as_str()).with("deadline", new_due.as_str()).with("action", action));
                        if dry || action == "skip" || action == "same" {
                            continue;
                        }
                        let mut t = old.clone();
                        t.issued = new_issued;
                        t.deadline = new_due;
                        if found.is_none() {
                            t.subject = subject;
                            t.semester = term;
                            if *kind != super::journal::auto_kind(&label, name) {
                                t.kind = kind.to_string();
                            }
                            if name != &label {
                                t.title = name.clone();
                            }
                            t.moodle = format!("{}:{}", if *kind == "test" { "Тест" } else { "Задание" }, name);
                            t.short = super::journal::auto_short(&code, name);
                            created += 1;
                        } else {
                            upd += 1;
                        }
                        j.set_topic(g, &code, t);
                    }
                }
                if !dry {
                    j.save()?;
                }
            }
            let mut r = if dry { Json::obj() } else { journal_view(core, &p) };
            r.set("plan", Json::Arr(out));
            r.set("updated", upd);
            r.set("created", created);
            r.set("quiz_error", quiz_err);
            r.set("courses", courses);
            Ok(r)
        }

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "moodle_ws_push" => {
            // оценки и отзывы журнала группы → задания Moodle. dry — план: что стоит в Moodle сейчас,
            // что отправится (по каждому студенту); иначе — отправка и проверка, что оценки встали
            let (ws, _) = moodle_ws_of(core)?;
            let cid = p.get("course").f64_or(0.0) as i64;
            let group = p.get("group").str_or("");
            let with_fb = p.get("feedback").bool_or(false);
            let fb_add = p.get("feedback_add").str_or("").trim().to_string();
            let release = p.get("release").bool_or(true);
            let only_changed = p.get("only_changed").bool_or(true);
            let dry = p.get("dry").bool_or(true);
            if !dry && (!p.get("confirmed").bool_or(false) || p.get("ticket").as_str().is_none_or(str::is_empty) || p.get("codes").as_arr().is_empty() || p.get("codes").str_list().iter().any(|k|p.get("only").get(k).as_arr().is_empty() || p.get("map").get(k).i64_or(0)<=0)){
                return Err("Сначала выберите получателей и подтвердите предпросмотр Moodle.".into());
            }
            let assigns = ws.assignments(&*core.http, cid)?;
            let users = ws.users(&*core.http, cid)?;
            // что сейчас в журнале оценок Moodle: (задание, студент) → (балл, отзыв); число пунктов шкалы задания
            let book = ws.call(&*core.http, "gradereport_user_get_grade_items", &[("courseid".into(), cid.to_string())]).ok();
            let mut now_grade: std::collections::HashMap<(i64, i64), (Option<f64>, String)> = std::collections::HashMap::new();
            let mut scale_n: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
            if let Some(bk) = &book {
                for u in bk.get("usergrades").as_arr() {
                    let uid = u.get("userid").f64_or(0.0) as i64;
                    for it in u.get("gradeitems").as_arr() {
                        if it.get("itemmodule").str_or("") != "assign" {
                            continue;
                        }
                        // задание: по iteminstance, иначе по названию
                        let inst = it.get("iteminstance").f64_or(0.0) as i64;
                        let aid = if inst > 0 { inst } else { assigns.iter().find(|a| a.get("name").str_or("") == it.get("itemname").str_or("")).map(|a| a.get("id").f64_or(0.0) as i64).unwrap_or(0) };
                        if aid == 0 {
                            continue;
                        }
                        now_grade.insert((aid, uid), (it.get("graderaw").as_f64(), super::moodle::strip_tags(&it.get("feedback").str_or("")).trim().to_string()));
                        scale_n.insert(aid, it.get("grademax").f64_or(0.0));
                    }
                }
            }
            let j = core.journal.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if book.is_none(){return Err("Нет доступа к существующим оценкам в Moodle. Отправка без сверки отключена.".into())}
            // Hash only grading fields and identities. Server-generated URLs/timestamps do not invalidate a preview.
            let keep=|v:&Json,ks:&[&str]|{let mut o=Json::obj();for k in ks{o.set(k,v.get(k).clone())}o};
            let mut asgs=assigns.iter().map(|x|keep(x,&["id","name","grade","markingworkflow"]).to_string()).collect::<Vec<_>>();asgs.sort();
            let mut people=users.iter().map(|x|keep(x,&["id","fullname","firstname","lastname","email"]).to_string()).collect::<Vec<_>>();people.sort();
            let mut marks=now_grade.iter().map(|((aid,uid),(v,fb))|Json::Arr(vec![(*aid).into(),(*uid).into(),(*v).into(),fb.into()]).to_string()).collect::<Vec<_>>();marks.sort();
            let mut scales=scale_n.iter().map(|(aid,v)|format!("{aid}/{v}")).collect::<Vec<_>>();scales.sort();
            let local=j.entries.iter().filter(|e|e.group==group).map(|e|Json::Arr(vec![e.student.as_str().into(),e.code.as_str().into(),e.grade.into(),e.comment.as_str().into(),e.violation.as_str().into()])).collect::<Vec<_>>();
            let fingerprint=super::crypto::to_code(&super::crypto::sha256(Json::Arr(vec!["moodle".into(),core.data_dir.to_string_lossy().as_ref().into(),ws.base.as_str().into(),ws.token.as_str().into(),cid.into(),group.as_str().into(),asgs.into(),people.into(),marks.into(),scales.into(),local.into(),j.emails.get(&group).map(|m|m.iter().map(|(k,v)|Json::Arr(vec![k.into(),v.into()])).collect::<Vec<_>>()).into()]).to_string().as_bytes()));
            let mut selection=Json::obj(); for k in ["codes","map","only","comments","feedback","feedback_add","release","only_changed","save_comments"] {selection.set(k,p.get(k).clone())}
            let fp=super::crypto::to_code(&super::crypto::sha256(Json::Arr(vec![fingerprint.into(),selection]).to_string().as_bytes()));
            let ticket=if !dry {super::canvas::moodle_ticket(fp,p.get("ticket").as_str())?}
                else if p.get("final_preview").bool_or(false){super::canvas::moodle_ticket(fp,None)?}else{String::new()};
            let mut codes = p.get("codes").str_list();
            if codes.is_empty() {
                codes = j.codes_of(&group).into_iter().filter(|c| matches!(j.kind_of(&group, c).as_str(), "work" | "exam")).collect();
            }
            let norm = |s: &str| s.to_lowercase().replace('ё', "е").split_whitespace().collect::<Vec<_>>().join(" ");
            let emails = j.emails.get(&group).cloned().unwrap_or_default();
            let find_user = |student: &str| -> Option<&Json> {
                let mail = emails.get(student).cloned().unwrap_or_default().to_lowercase();
                let mut candidates=users.iter().filter(|u|if !mail.is_empty(){u.get("email").str_or("").to_lowercase()==mail}else{
                    norm(&u.get("fullname").str_or(""))==norm(student) || norm(&format!("{} {}",u.get("lastname").str_or(""),u.get("firstname").str_or("")))==norm(student)
                });
                let first=candidates.next()?;candidates.next().is_none().then_some(first)
            };
            // отзыв в Moodle — HTML: абзацы склеиваются без пробелов, поэтому сравнение без пробелов
            let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            let mut plan: Vec<Json> = Vec::new();
            let (mut sent, mut checked, mut failed, mut no_user, mut skipped_same) = (0usize, 0usize, Vec::<String>::new(), Vec::<String>::new(), 0usize);
            let mut sent_list: Vec<(i64, i64, f64)> = Vec::new();
            let mut recipients=std::collections::HashSet::new();
            for c in &codes {
                let t = j.topic(&group, c);
                let mname = t.moodle.splitn(2, ':').nth(1).map(|x| x.trim().to_string()).unwrap_or_default();
                let label = super::journal::topic_label(c);
                let manual = p.get("map").get(c).f64_or(0.0) as i64;
                let a = assigns.iter().find(|a| manual > 0 && a.get("id").f64_or(0.0) as i64 == manual).or_else(|| {
                    if manual != 0 || j.topic_keys_named(&group, label).len() > 1 {
                        return None;
                    }
                    let mut matches=assigns.iter().filter(|a| {
                        let n = norm(&a.get("name").str_or(""));
                        (!mname.is_empty() && n == norm(&mname)) || (!t.title.is_empty() && n == norm(&t.title)) || n == norm(label) || super::text::find_work_code(&a.get("name").str_or("")).map(|x| x == label).unwrap_or(false)
                    }); let first=matches.next()?; matches.next().is_none().then_some(first)
                });
                let Some(a) = a else {
                    plan.push(Json::obj().with("code", c.as_str()).with("code_label", label).with("subject", t.subject.as_str()).with("semester", t.semester.as_str()).with("assign", Json::Null).with("n", 0).with("rows", Json::arr()));
                    continue;
                };
                let aid = a.get("id").f64_or(0.0) as i64;
                let max = a.get("grade").f64_or(0.0);
                // шкала (grade < 0): сколько в ней пунктов — из журнала оценок Moodle
                let items = if max < 0.0 { scale_n.get(&aid).copied().unwrap_or(0.0).round() as i64 } else { 0 };
                let workflow = a.get("markingworkflow").f64_or(0.0) > 0.0;
                let to_moodle = |g: f64| -> Option<f64> {
                    if max > 0.0 {
                        Some(if (max - 5.0).abs() < 1e-9 { g } else { (g / 5.0 * max * 100.0).round() / 100.0 })
                    } else if items >= 2 {
                        // номер пункта шкалы: 4 пункта «2–5», 5 пунктов «1–5», 2 пункта — зачёт
                        let k = match items {
                            2 => if g >= 3.0 { 2 } else { 1 },
                            4 => (g.round() as i64 - 1).clamp(1, 4),
                            5 => (g.round() as i64).clamp(1, 5),
                            n => (1 + ((g - 2.0) / 3.0 * (n - 1) as f64).round() as i64).clamp(1, n),
                        };
                        Some(k as f64)
                    } else {
                        None
                    }
                };
                let comments = p.get("comments").get(c);
                let picked = p.get("only").get(c);
                let mut rows = Vec::new();
                let entries: Vec<&super::journal::Entry> = j.entries.iter().filter(|e| e.group == group && &e.code == c && j.moodle_grade(e).is_some()).collect();
                for e in &entries {
                    let g = e.grade.unwrap_or(0.0);
                    let comment = if comments.get(&e.student).is_null() { e.comment.trim().to_string() } else { comments.get(&e.student).str_or("").trim().to_string() };
                    let fb_text = [comment.clone(), fb_add.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
                    let u = find_user(&e.student);
                    let val = to_moodle(g);
                    let (cur, cur_fb) = u.and_then(|u| now_grade.get(&(aid, u.get("id").f64_or(0.0) as i64)).cloned()).unwrap_or((None, String::new()));
                    let same = match (cur, val) {
                        (Some(x), Some(v)) => (x - v).abs() < 0.01 && (!with_fb || fb_text.is_empty() || squash(&cur_fb) == squash(&fb_text)),
                        _ => false,
                    };
                    let status = if u.is_none() { "no_user" } else if val.is_none() { "scale" } else if same { "same" } else if cur.is_some() { "change" } else { "new" };
                    rows.push(
                        Json::obj()
                            .with("student", e.student.as_str()).with("recipient",u.map(|x|x.get("fullname").str_or(""))).with("remote_id",u.map(|x|x.get("id").clone()))
                            .with("grade", g)
                            .with("value", val.map(Json::Num).unwrap_or(Json::Null))
                            .with("moodle_now", cur.map(Json::Num).unwrap_or(Json::Null))
                            .with("moodle_fb", cur_fb.as_str())
                            .with("comment", comment.as_str())
                            .with("violation", e.violation.as_str())
                            .with("status", status),
                    );
                    if p.get("final_preview").bool_or(false) && picked.str_list().contains(&e.student) {
                        let uid=u.and_then(|v|v.get("id").as_f64()).ok_or("Получатель Moodle не найден однозначно.")? as i64;
                        if uid<=0 || val.is_none() || !recipients.insert((aid,uid)){return Err("Проверьте шкалу и сопоставления: оценку Moodle нельзя отправить дважды одному получателю.".into())}
                    }
                    if dry { continue; }
                    if !picked.is_null() && !picked.str_list().contains(&e.student) {
                        continue;
                    }
                    let Some(u) = u else {
                        if !no_user.contains(&e.student) {
                            no_user.push(e.student.clone());
                        }
                        continue;
                    };
                    let Some(v) = val else { continue };
                    if same && only_changed {
                        skipped_same += 1;
                        continue;
                    }
                    let uid = u.get("id").f64_or(0.0) as i64;
                    let fb = if with_fb && !fb_text.is_empty() { Some(fb_text.as_str()) } else { None };
                    match ws.save_grade(&*core.http, aid, uid, v, fb, if workflow && release { "released" } else { "" }) {
                        Ok(()) => {
                            sent += 1;
                            sent_list.push((aid, uid, v));
                        }
                        Err(er) => failed.push(format!("{} ({}): {}", e.student, c, er)),
                    }
                }
                let scale_note = if max < 0.0 && items < 2 { "оценивается шкалой Moodle, а сколько в ней пунктов, прочитать не удалось — поставьте в задании «Тип: Балл» или дайте ключу право на журнал оценок" } else if max < 0.0 { "шкала Moodle" } else { "" };
                plan.push(
                    Json::obj()
                        .with("code", c.as_str())
                        .with("code_label", label)
                        .with("subject", t.subject.as_str())
                        .with("semester", t.semester.as_str())
                        .with("assign", a.get("name").str_or("").as_str())
                        .with("assign_id", aid)
                        .with("n", entries.len())
                        .with("max", max)
                        .with("scale_items", items)
                        .with("scale", max < 0.0 && items < 2)
                        .with("scale_note", scale_note)
                        .with("workflow", workflow)
                        .with("rows", Json::Arr(rows)),
                );
            }
            // правленные в окне отзывы — обратно в журнал (по просьбе)
            let mut comments_saved = 0usize;
            if !dry && p.get("save_comments").bool_or(false) {
                let mut jm = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                for c in &codes {
                    let cm = p.get("comments").get(c);
                    for e in jm.entries.iter_mut().filter(|e| e.group == group && &e.code == c) {
                        if let Some(t) = cm.get(&e.student).as_str() {
                            if t.trim() != e.comment.trim() {
                                e.comment = t.trim().to_string();
                                e.flag = super::journal::comment_flags(&e.comment);
                                comments_saved += 1;
                            }
                        }
                    }
                }
                if comments_saved > 0 {
                    jm.save()?;
                }
            }
            // проверка: перечитать журнал оценок Moodle и сверить отправленное
            let mut not_landed: Vec<String> = Vec::new();
            if !dry && !sent_list.is_empty() {
                if let Ok(bk) = ws.call(&*core.http, "gradereport_user_get_grade_items", &[("courseid".into(), cid.to_string())]) {
                    for (aid, uid, v) in &sent_list {
                        let got = bk.get("usergrades").as_arr().iter().find(|u| u.get("userid").f64_or(0.0) as i64 == *uid).and_then(|u| {
                            u.get("gradeitems").as_arr().iter().find(|it| it.get("itemmodule").str_or("") == "assign" && { let inst = it.get("iteminstance").f64_or(0.0) as i64; inst == *aid || (inst == 0 && assigns.iter().any(|a| a.get("id").f64_or(0.0) as i64 == *aid && a.get("name").str_or("") == it.get("itemname").str_or(""))) }).and_then(|it| it.get("graderaw").as_f64())
                        });
                        match got {
                            Some(x) if (x - v).abs() < 0.01 => checked += 1,
                            _ => {
                                let who = users.iter().find(|u| u.get("id").f64_or(0.0) as i64 == *uid).map(|u| u.get("fullname").str_or("")).unwrap_or_default();
                                not_landed.push(who);
                            }
                        }
                    }
                }
            }
            if !dry {
                core.log(&format!("Moodle: отправлено оценок {}, подтверждено {}, ошибок {}", sent, checked, failed.len()));
            }
            Ok(Json::obj()
                .with("plan", Json::Arr(plan)).with("ticket",ticket)
                .with("sent", sent)
                .with("checked", checked)
                .with("not_landed", not_landed)
                .with("same", skipped_same)
                .with("comments_saved", comments_saved)
                .with("failed", failed)
                .with("no_user", no_user)
                .with("book", book.is_some())
                .with("assignments", Json::Arr(assigns.iter().map(|a| Json::obj().with("id", a.get("id").f64_or(0.0)).with("name", a.get("name").str_or("").as_str())).collect())))
        }

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "moodle_export_gradebook" => exports::moodle_export_gradebook(core, p),

        #[cfg(not(feature = "journal-only"))]
        "moodle_grades" => {
            // заполнить таблицу оценок Moodle: «Оценка» и «Отзыв в виде комментария»
            let path = p.get("path").str_or("");
            let text = super::vault::read(&path).map(|b| super::text::decode_bytes(&b)).map_err(|e| format!("не удалось открыть таблицу: {}", e))?;
            let (mut rows, sep) = super::moodle::parse_csv(&text);
            if rows.len() < 2 {
                return Err("Таблица пустая: скачайте её в Moodle — «Просмотр всех ответов» → «Действия с оценками» → «Скачать таблицу оценок»".into());
            }
            let head = rows[0].clone();
            let c_name = super::moodle::col(&head, &["полное имя", "full name", "фамилия и имя"]).ok_or("В таблице нет столбца «Полное имя»")?;
            let c_grade = super::moodle::col(&head, &["оценка", "grade"]).ok_or("В таблице нет столбца «Оценка»")?;
            let c_max = super::moodle::col(&head, &["максимальная оценка", "maximum grade"]);
            let c_fb = super::moodle::col(&head, &["отзыв в виде комментария", "feedback comments"]);
            let with_fb = p.get("feedback").bool_or(true);
            let only = p.get("group").str_or("");
            let only_set = p.get("set").str_or("");
            // оценки по студентам: из текущей проверки или из журнала группы (по коду работы)
            let mut graded: Vec<(String, f64, String)> = Vec::new();
            if p.get("source").str_or("") == "journal" {
                #[cfg(feature = "checking-only")]
                return Err(super::edition::NEED_FULL.into());
                #[cfg(not(feature = "checking-only"))]
                {
                let code = p.get("code").str_or("");
                let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                for e in j.entries.iter().filter(|e| (only.is_empty() || e.group == only) && e.code == code) {
                    if let Some(g) = j.moodle_grade(e) {
                        graded.push((e.student.clone(), g, e.comment.clone()));
                    }
                }
                }
            } else {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                for w in &ws.works {
                    if !only.is_empty() && w.group != only && core.program_of(&w.group) != only {
                        continue;
                    }
                    let Some(o) = ws.outcomes.get(&w.id) else { continue };
                    if !report::set_matches(core, &ws, w, &only_set) { continue; }
                    let Some(g) = o.final_grade() else { continue };
                    // работа в паре — оценка каждому напарнику
                    for student in core.authors(&ws, w).0 {
                        graded.push((student, g, o.feedback.clone()));
                    }
                }
            }
            let (mut hit, mut miss) = (0usize, Vec::new());
            let mut used = vec![false; graded.len()];
            for r in rows.iter_mut().skip(1) {
                while r.len() < head.len() {
                    r.push(String::new());
                }
                let name = r[c_name].clone();
                let Some(k) = graded.iter().enumerate().position(|(i, (s, _, _))| !used[i] && super::moodle::same_person(s, &name)) else { continue };
                used[k] = true;
                let (_, g, fb) = &graded[k];
                let max = c_max.and_then(|c| r[c].replace(',', ".").trim().parse::<f64>().ok()).filter(|m| *m > 0.0).unwrap_or(5.0);
                // шкала Moodle может быть не пятибалльной: переводим пропорционально
                let v = if (max - 5.0).abs() < 0.01 { *g } else { (*g / 5.0 * max * 100.0).round() / 100.0 };
                r[c_grade] = if (v - v.round()).abs() < 0.001 { format!("{}", v.round() as i64) } else { format!("{}", v) };
                if let (Some(c), true) = (c_fb, with_fb) {
                    if !fb.trim().is_empty() {
                        r[c] = fb.trim().to_string();
                    }
                }
                hit += 1;
            }
            for (i, (s, _, _)) in graded.iter().enumerate() {
                if !used[i] {
                    miss.push(s.clone());
                }
            }
            let src = std::path::Path::new(&path);
            let out = src.with_file_name(format!("{}_оценки.csv", src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Оценки".into())));
            std::fs::write(&out, super::moodle::encode_csv(&super::moodle::write_csv(&rows, sep), &p.get("encoding").str_or("utf8bom"))).map_err(|e| format!("не удалось сохранить: {}", e))?;
            Ok(Json::obj().with("path", out.to_string_lossy().to_string()).with("filled", hit).with("not_found", miss))
        }

        #[cfg(not(feature = "journal-only"))]
        "feedback_packet" => super::feedback::packet(core, p),
        #[cfg(not(feature = "journal-only"))]
        "feedback_pdf" => super::feedback::save(core, p),
        #[cfg(not(feature = "journal-only"))]
        "export_feedback" => exports::export_feedback(core, p),

        #[cfg(not(feature = "journal-only"))]
        "export_oral" => exports::export_oral(core, p),

        // ---------------------------------------------------------- журнал группы
        "journal" => Ok(journal_view(core, &p)),
        #[cfg(not(feature="checking-only"))]
        "journal_teacher_export" => exports::journal_teacher_export(core, p),
        #[cfg(not(feature="journal-only"))]
        "review_teacher_export" => {
            super::teacher_exports::guard(core,"reviews")?;
            let en=core.settings().get("ui_language").as_str()==Some("en");
            let rows=super::teacher_exports::from_reviews(core,p,en)?;
            super::teacher_exports::export(core,p,rows,"reviews",en)
        }

        "learning" | "learning_export" => {
            let matrix = if p.get("ids").is_null() {
                #[cfg(feature = "checking-only")]
                return Err(super::edition::NEED_FULL.into());
                #[cfg(not(feature = "checking-only"))]
                {
                core.journal.lock().unwrap_or_else(|e| e.into_inner()).ensure_readable()?;
                let filters = Json::obj().with("learning", true).with("f_semester", p.get("f_semester").clone()).with("f_subject", p.get("f_subject").clone());
                super::pedagogy::from_journal(&journal_view(core, &filters), &p)?
                }
            } else {
                #[cfg(feature = "journal-only")]
                return Err(super::edition::NEED_FULL.into());
                #[cfg(not(feature = "journal-only"))]
                super::pedagogy::from_works(core, &p)
            };
            if method == "learning_export" {
                super::pedagogy::export(&matrix, &p)
            } else { Ok(matrix) }
        }
        "journal_retry" => journal::journal_retry(core),

        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "journal_add" => journal::journal_add(core, p),

        "journal_roster" => journal::journal_roster(core, p),

        // варианты студентов группы, не трогая сам список: {ФИО: вариант} (пусто — убрать).
        // merge = false — заменить все варианты группы этим набором
        "journal_variants" => journal::journal_variants(core, p),

        // список группы с вариантами: Word, Excel или CSV
        "journal_variants_export" => exports::journal_variants_export(core, p),

        #[cfg(not(feature = "journal-only"))]
        "analytics" => {
            // сводка по заданию: какие пункты решают неверно, варианты, частые ошибки, ИИ
            use std::collections::BTreeMap;
            let group = p.get("group").str_or("");
            let only = p.get("assignment").str_or("");
            #[derive(Default)]
            struct Acc {
                code: String,
                title: String,
                n: i64,
                sum: f64,
                dist: [i64; 4],
                ai: i64,
                plag: i64,
                checked_quotes: usize,
                hallucinations: usize,
                tasks: BTreeMap<String, [i64; 4]>,
                variants: BTreeMap<String, (i64, f64)>,
                groups: BTreeMap<String, (i64, f64, i64)>,
                errors: BTreeMap<String, (i64, String)>,
                signs: BTreeMap<String, i64>,
                pending: i64,
            }
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let mut acc: BTreeMap<String, Acc> = BTreeMap::new();
            for w in &ws.works {
                if !group.is_empty() && w.group != group {
                    continue;
                }
                let Some(set) = core.set_for_work(&ws, w) else { continue };
                if !only.is_empty() && !report::set_matches(core, &ws, w, &only) {
                    continue;
                }
                let a = acc.entry(set.id.clone()).or_default();
                a.code = set.topic();
                a.title = set.title.clone();
                let Some(o) = ws.outcomes.get(&w.id).filter(|o| o.status == "done" && !o.llm.is_null()) else {
                    a.pending += 1;
                    continue;
                };
                let Some(g) = o.final_grade() else { continue };
                let (checked, bad) = super::evidence::counts(&o.llm);
                a.checked_quotes += checked;
                a.hallucinations += bad;
                a.n += 1;
                a.sum += g;
                a.dist[(g.floor().clamp(2.0, 5.0) as usize) - 2] += 1;
                if o.violation == "ai" {
                    a.ai += 1;
                }
                if o.violation == "plagiarism" {
                    a.plag += 1;
                }
                let gr = a.groups.entry(if w.group.is_empty() { "без группы".into() } else { w.group.clone() }).or_default();
                gr.0 += 1;
                gr.1 += g;
                if o.violation == "ai" {
                    gr.2 += 1;
                }
                let scan = core.scan(&ws, w);
                if let Some(v) = scan.variant_shown() {
                    let e = a.variants.entry(v).or_default();
                    e.0 += 1;
                    e.1 += g;
                }
                for t in super::evidence::trusted_tasks(&o.llm) {
                    let n = t.get("n").as_str().map(|x| x.to_string()).or_else(|| t.get("n").as_f64().map(|x| format!("{}", x))).unwrap_or_default();
                    if n.trim().is_empty() {
                        continue;
                    }
                    let k = match t.get("status").str_or("").to_lowercase().as_str() {
                        "верно" => 0,
                        "частично" => 2,
                        "не выполнено" => 3,
                        _ => 1,
                    };
                    a.tasks.entry(n.trim().to_string()).or_default()[k] += 1;
                }
                for e in o.llm.get("errors").str_list() {
                    // одна и та же ошибка у разных студентов: без цитат, по первым словам
                    let mut clean = String::new();
                    let mut depth = 0;
                    for c in e.chars() {
                        match c {
                            '«' => depth += 1,
                            '»' => depth = (depth - 1).max(0),
                            _ if depth == 0 => clean.push(c),
                            _ => {}
                        }
                    }
                    let key: String = clean.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 1).take(6).collect::<Vec<_>>().join(" ");
                    if key.is_empty() {
                        continue;
                    }
                    let x = a.errors.entry(key).or_insert((0, clean.trim().trim_end_matches(|c: char| c == ' ' || c == ',' || c == ':' || c == '—').to_string()));
                    x.0 += 1;
                }
                for e in scan.evidence.iter().filter(|e| e.weight != "weak") {
                    let what: String = e.what.split(':').next().unwrap_or("").chars().take(90).collect();
                    *a.signs.entry(what).or_default() += 1;
                }
            }
            let mut out = Json::arr();
            for (id, a) in acc {
                let mut tasks: Vec<(String, [i64; 4])> = a.tasks.into_iter().collect();
                tasks.sort_by_key(|(n, _)| natural_key(n));
                let mut errors: Vec<(String, (i64, String))> = a.errors.into_iter().collect();
                errors.sort_by(|x, y| y.1 .0.cmp(&x.1 .0));
                let mut signs: Vec<(String, i64)> = a.signs.into_iter().collect();
                signs.sort_by(|x, y| y.1.cmp(&x.1));
                let mut vars: Vec<(String, (i64, f64))> = a.variants.into_iter().collect();
                vars.sort_by_key(|(v, _)| natural_key(v));
                out.push(
                    Json::obj()
                        .with("id", id.as_str())
                        .with("code", a.code.as_str())
                        .with("title", a.title.as_str())
                        .with("n", a.n)
                        .with("pending", a.pending)
                        .with("avg", if a.n > 0 { Json::Num((a.sum / a.n as f64 * 100.0).round() / 100.0) } else { Json::Null })
                        .with("dist", Json::Arr(a.dist.iter().map(|x| Json::from(*x)).collect()))
                        .with("ai", a.ai)
                        .with("plag", a.plag)
                        .with("quotes_checked", a.checked_quotes)
                        .with("hallucinations", a.hallucinations)
                        .with("tasks", Json::Arr(tasks.into_iter().map(|(n, c)| Json::obj().with("n", n).with("ok", c[0]).with("errors", c[1]).with("partial", c[2]).with("missing", c[3])).collect()))
                        .with("variants", Json::Arr(vars.into_iter().map(|(v, (n, s))| Json::obj().with("variant", v).with("n", n).with("avg", (s / n as f64 * 100.0).round() / 100.0)).collect()))
                        .with("groups", Json::Arr(a.groups.into_iter().map(|(g, (n, s, ai))| Json::obj().with("group", g).with("n", n).with("avg", (s / n as f64 * 100.0).round() / 100.0).with("ai", ai)).collect()))
                        .with("errors", Json::Arr(errors.into_iter().take(10).map(|(_, (n, t))| Json::obj().with("text", t).with("n", n)).collect()))
                        .with("signs", Json::Arr(signs.into_iter().take(8).map(|(t, n)| Json::obj().with("text", t).with("n", n)).collect())),
                );
            }
            Ok(Json::obj().with("sets", out))
        }

        #[cfg(not(feature = "journal-only"))]
        "set_deadline" => {
            // срок сдачи для выбранных работ (0 — убрать); правило «позже срока» пересчитывается
            let ids = p.get("ids").str_list();
            let at = p.get("deadline").f64_or(0.0).max(0.0) as u64;
            {
                let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                for w in ws.works.iter_mut().filter(|w| ids.contains(&w.id)) {
                    w.deadline = at;
                }
                // и в календарь журнала группы: срок темы «группа + задание»
                #[cfg(not(feature = "checking-only"))]
                if at > 0 {
                    core.deadlines_to_journal(&ws, &ids)?;
                }
            }
            core.save_session();
            Ok(core.state_json())
        }

        // ---- задания с фото, эталоны нейросетью, вопросы перед генерацией
        #[cfg(not(feature = "journal-only"))]
        "read_path_b64" => {
            let path = p.get("path").str_or("");
            if !super::docx::is_image(&path) {
                return Err("Это не изображение".into());
            }
            let b = super::vault::read_document(&path).map_err(|e| e.to_string())?;
            if super::raster_import::is_tiff(&path) {
                let frames = super::raster_import::tiff_pages(&b)?.iter().enumerate().map(|(i,img)|
                    Json::obj().with("b64",b64(img)).with("mime","image/png").with("name",format!("{} · {}.png",super::core::file_name(&path),i+1))).collect();
                return Ok(Json::obj().with("pages",Json::Arr(frames)));
            }
            if super::raster_import::is_avif(&path) { super::raster_import::avif_dimensions(&b)?; }
            Ok(Json::obj().with("b64", b64(&b)).with("mime", super::docx::image_mime(&path)).with("name", super::core::file_name(&path).as_str()))
        }
        #[cfg(not(feature = "checking-only"))]
        "schedule_plan" => {
            // график занятий: файл, фото или уже прочитанные строки → что поменяется в журнале
            use super::schedule::{self as sc, Schedule};
            let group = p.get("group").str_or("");
            if group.is_empty() {
                return Err("Выберите группу журнала".into());
            }
            let sch: Schedule = if !p.get("sched").is_null() {
                sched_of(p.get("sched"))
            } else if !p.get("images").as_arr().is_empty() {
                #[cfg(feature = "journal-only")]
                return Err(super::edition::NEED_FULL.into());
                #[cfg(not(feature = "journal-only"))]
                let images: Vec<(String, String)> = p.get("images").as_arr().iter().map(|i| (i.get("mime").str_or("image/jpeg"), i.get("b64").str_or(""))).filter(|(_, b)| !b.is_empty()).collect();
                #[cfg(not(feature = "journal-only"))]
                sc::read_photos(core, &images)?
            } else {
                let path = p.get("path").str_or("");
                if path.is_empty() {
                    return Err("Выберите файл графика".into());
                }
                let bytes = super::vault::read_document(&path).map_err(|e| format!("не удалось прочитать файл: {}", e))?;
                sc::read_file(&path, &bytes)?
            };
            let o = sc::Opts {
                deadline: p.get("deadline").str_or("next"),
                days: p.get("days").i64_or(7),
                tests_same: p.get("tests_same").bool_or(true),
                overwrite: p.get("overwrite").bool_or(true),
                create: p.get("create").bool_or(true),
                part: Some(p.get("part").i64_or(-1)).filter(|x| *x >= 0).map(|x| x as usize),
            };
            let plan = {
                let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                sc::plan(&j, &group, &sch, &o)
            };
            Ok(plan.with("sched", sched_json(&sch)))
        }
        #[cfg(not(feature = "checking-only"))]
        "schedule_apply" => {
            let group = p.get("group").str_or("");
            if group.is_empty() {
                return Err("Выберите группу журнала".into());
            }
            let items = p.get("items").as_arr().to_vec();
            let (u, c) = {
                let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                let r = super::schedule::apply(&mut j, &group, &items, &p.get("semester").str_or(""));
                // все даты графика (и лекции) — занятия для посещаемости
                let ls: Vec<(String, String)> = p.get("lessons").as_arr().iter().map(|d| (d.get("date").str_or(""), d.get("note").str_or(""))).collect();
                j.add_lessons(&group, &ls);
                j.save()?;
                r
            };
            Ok(journal_view(core, &p).with("updated", u).with("created", c))
        }
        #[cfg(not(feature = "checking-only"))]
        "schedule_from_journal" => {
            // график по датам выдачи тем журнала — для выбранных групп (по таблице на группу)
            let groups = p.get("groups").str_list();
            if groups.is_empty() {
                return Err("Выберите группы".into());
            }
            let sch = {
                let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                super::schedule::from_journal(&j, &groups, &p.get("subject").str_or(""))
            };
            Ok(sched_json(&sch))
        }
        #[cfg(not(feature = "checking-only"))]
        "schedule_export" => exports::schedule_export(p),
        #[cfg(not(feature = "checking-only"))]
        "schedule_template" => {
            let path = p.get("path").str_or("");
            if path.is_empty() {
                return Err("Не выбран файл".into());
            }
            // без графика — пустой шаблон с подсказкой, с графиком — сохранить созданный в приложении
            let sched = p.get("sched");
            let b = if sched.is_null() {
                if p.get("format").str_or("docx") == "xlsx" { super::schedule::template_xlsx() } else { super::schedule::template_docx() }
            } else {
                let sch = sched_of(sched);
                if p.get("format").str_or("docx") == "xlsx" { super::schedule::to_xlsx(&sch, false) } else { super::schedule::to_docx(&sch, false) }
            };
            std::fs::write(&path, b).map_err(|e| format!("не удалось сохранить: {}", e))?;
            Ok(Json::obj().with("path", path))
        }
        #[cfg(not(feature = "journal-only"))]
        "photo_text" => {
            let images: Vec<(String, String)> = p.get("images").as_arr().iter().map(|i| (i.get("mime").str_or("image/jpeg"), i.get("b64").str_or(""))).filter(|(_, b)| !b.is_empty()).collect();
            let (task, key) = super::taskphoto::photo_text(core, &images, &p.get("purpose").str_or("task"), &p.get("subject").str_or(""))?;
            Ok(Json::obj().with("task", task).with("key", key))
        }
        #[cfg(not(feature = "journal-only"))]
        "solve_task" => {
            let t = super::taskphoto::solve(core, &p.get("task").str_or(""), &p.get("subject").str_or(""), &p.get("level").str_or(""))?;
            Ok(Json::obj().with("key", t))
        }
        #[cfg(not(feature = "journal-only"))]
        "trap_plan" => super::variants::plan_trap(core,p),
        #[cfg(not(feature = "journal-only"))]
        "trap_apply" => {
            let (path,id,bytes)=super::variants::trap_source(core,p)?;
            if p.get("hash").str_or("")!=super::core::fnv(&bytes).to_string(){return Err("Документ изменился. Сформируйте ловушку заново".into())}
            let new=super::docx::insert_traps(&bytes,&Json::from(vec![p.clone()]),&id)?;
            let dir=core.data_dir.join("backups").join("docs");
            std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
            let backup=dir.join(format!("{}_{}_{}",super::core::now_s(),super::core::fnv(&bytes),super::core::file_name(&path)));
            super::vault::write(&backup,&bytes).map_err(|e|e.to_string())?;
            if super::vault::is_sealed(&std::fs::read(&path).map_err(|e|e.to_string())?){
                super::vault::write_sealed_atomic(std::path::Path::new(&path),&new)
            }else{super::vault::write_atomic(std::path::Path::new(&path),&new)}.map_err(|e|e.to_string())?;
            core.refresh_file(&path);
            Ok(core.state_json().with("path",path).with("backup",backup.to_string_lossy().to_string()))
        }
        #[cfg(not(feature = "journal-only"))]
        "save_task_text" => {
            let (tp, kp) = super::taskphoto::save(core, &p.get("code").str_or(""), &p.get("title").str_or(""), &p.get("scope").str_or(""), &p.get("semester").str_or(""), &p.get("task").str_or(""), &p.get("key").str_or(""),p.get("trap"))?;
            Ok(core.state_json().with("task_path", tp).with("key_path", kp))
        }
        #[cfg(not(feature = "journal-only"))]
        "work_task" => review::work_task(core, p),
        #[cfg(not(feature = "journal-only"))]
        "set_text" => {
            // условие и ответы набора одним текстом (для «Нет ответов» и генератора)
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let set = ws.sets.iter().find(|s| s.id == p.get("set").str_or("")).ok_or("задание не найдено")?;
            let many = set.variants.len() > 1;
            let mut task = String::new();
            let mut key = String::new();
            for (id, v) in &set.variants {
                if many && id != "*" {
                    task.push_str(&format!("Вариант {}\n", id));
                }
                task.push_str(v.task_visible.trim());
                task.push_str("\n\n");
                if !v.key.trim().is_empty() {
                    if many && id != "*" {
                        key.push_str(&format!("Вариант {}\n", id));
                    }
                    key.push_str(v.key.trim());
                    key.push_str("\n\n");
                }
            }
            Ok(Json::obj().with("task", task.trim()).with("key", key.trim()).with("code", set.code.as_str()).with("title", set.title.as_str()).with("scope", set.scope.as_str()).with("semester", set.semester.as_str()))
        }
        #[cfg(not(feature = "journal-only"))]
        "gen_plan" => {
            let (sample, key) = if !p.get("sample").str_or("").trim().is_empty() {
                (p.get("sample").str_or(""), p.get("key").str_or(""))
            } else {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let set = ws.sets.iter().find(|s| s.id == p.get("set").str_or("")).ok_or("Выберите задание-образец")?;
                let v = set.variant(&p.get("variant").str_or("")).or_else(|| set.variants.values().next()).ok_or("В задании нет вариантов")?;
                (v.task_visible.clone(), v.key.clone())
            };
            super::taskphoto::plan(core, &sample, &key)
        }

        "learning_text" => {
            let path=p.get("path").str_or("");
            if !matches!(super::core::ext_of(&path).as_str(),"docx"|"doc"|"odt"|"txt"|"rtf"){return Err("Выберите DOCX, DOC, ODT, RTF или TXT".into())}
            let b=super::vault::read_document(&path).map_err(|e|e.to_string())?;
            let text=super::core::extract_safe(&path,&b)?.visible();
            Ok(Json::obj().with("text",super::docx::learning_section(&text)?))
        }
        "learning_save" => super::curriculum::save(core,p),
        "learning_parse" => super::curriculum::parse(core,p),
        #[cfg(not(feature = "journal-only"))]
        "mcp_local_save" => super::hub::servers(core,Some(p.get("servers"))),
        #[cfg(not(feature = "journal-only"))]
        "mcp_local" => super::hub::servers(core,None),
        #[cfg(not(feature = "journal-only"))]
        "mcp_probe" => super::hub::probe(core, p.get("server")),
        #[cfg(not(feature = "journal-only"))]
        "mcp_tools" => super::hub::call(core,&p.get("name").str_or(""),None),
        #[cfg(not(feature = "journal-only"))]
        "gen_equivalence" => super::variants::equivalence(core, p.get("variants")),
        #[cfg(not(feature = "journal-only"))]
        "gen_variants" => {
            // новые варианты задания нейросетью: файл заданий со скрытыми ловушками + файл ответов
            let own = !p.get("sample").str_or("").trim().is_empty();
            let (sample, key, title, code, next) = if own {
                // образец с фото или вписанный вручную
                let code = p.get("code").str_or("").trim().to_string();
                (p.get("sample").str_or(""), p.get("key").str_or(""), p.get("title").str_or(&code), if code.is_empty() { "Задание".to_string() } else { code }, 1usize)
            } else {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let set = ws.sets.iter().find(|s| s.id == p.get("set").str_or("")).ok_or("Выберите задание-образец")?;
                let base = p.get("variant").str_or("");
                let v = set.variant(&base).or_else(|| set.variants.values().next()).ok_or("В задании нет вариантов")?;
                let next = set.variants.keys().filter_map(|k| k.parse::<usize>().ok()).max().unwrap_or(0) + 1;
                (v.task_visible.clone(), v.key.clone(), if set.title.is_empty() { set.code.clone() } else { set.title.clone() }, set.code.clone(), next)
            };
            let _ = own;
            let count = p.get("count").i64_or(5).clamp(1, 40) as usize;
            let start = p.get("start").i64_or(next as i64).max(1) as usize;
            let dir = p.get("dir").str_or("");
            if dir.is_empty() || !std::path::Path::new(&dir).is_dir() {
                return Err("Выберите папку, куда сохранить варианты".into());
            }
            let vars = super::variants::generate(core, &sample, &key, start, count, p)?;
            let range = if count == 1 { format!("{}", start) } else { format!("{}-{}", start, start + count - 1) };
            let safe = |s: &str| s.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>();
            // Два индивидуальных задания часто составляют с одного образца в одну папку.
            // Сохраняем пары с одинаковым суффиксом, не затирая задания и ответы.
            let folder = std::path::Path::new(&dir);
            let (tp, kp) = (1..=9999).map(|i| {
                let suffix = if i == 1 { String::new() } else { format!(" ({i})") };
                (folder.join(format!("{}_варианты_{range}{suffix}.docx", safe(&code))),
                 folder.join(format!("{}_ответы_{range}{suffix}.docx", safe(&code))))
            }).find(|(t,k)| !t.exists() && !k.exists()).ok_or("Выберите другую папку для вариантов")?;
            let save_new = |path: &std::path::Path, data: Vec<u8>| {
                use std::io::Write;
                std::fs::OpenOptions::new().create_new(true).write(true).open(path)
                    .and_then(|mut file| file.write_all(&data).and_then(|_|file.sync_all()))
                    .map_err(|e| format!("Не удалось сохранить {}: {e}", path.display()))
            };
            save_new(&tp, super::variants::tasks_docx(&title, &vars))?;
            save_new(&kp, super::variants::answers_docx(&title, &vars))?;
            Ok(Json::obj()
                .with("tasks", tp.to_string_lossy().to_string())
                .with("answers", kp.to_string_lossy().to_string())
                .with("count", vars.len())
                .with("traps", vars.iter().map(|v| v.traps.len()).sum::<usize>())
                .with("preview", Json::Arr(vars.iter().map(|v| Json::obj().with("n", v.n).with("condition", v.condition.as_str()).with("tasks", Json::Arr(v.tasks.iter().map(|(n, t)| Json::Str(format!("{}. {}", n, t))).collect())).with("traps", Json::Arr(v.traps.iter().map(|(a, h)| Json::Str(format!("после задания {}: {}", a, h))).collect()))).collect())))
        }

        #[cfg(not(feature = "journal-only"))]
        "course_assist_ai" => super::course_assist::ask_ai(core,p),
        #[cfg(not(feature = "journal-only"))]
        m if m.starts_with("course_assist_") => super::course_assist::handle(core,m,p),
        #[cfg(not(feature = "journal-only"))]
        "semantic_plan" | "semantic_models" | "semantic_compare" => super::semantic_compare::handle(core,method,p),
        #[cfg(not(feature = "journal-only"))]
        "document_review" | "comparison_plan" | "compare_assignment_text" | "compare_archive_text" | "compare_group_reference" => super::document_review::handle(core,method,p),
        #[cfg(not(feature = "journal-only"))]
        "compare_works" => review::compare_works(core, p),

        "roster_import" => imports::roster_import(core, p),

        "roster_parse" => imports::roster_parse(p),

        #[cfg(not(feature = "journal-only"))]
        "add_photo_work" => imports::add_photo_work(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_student" => journal::journal_student(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_set" => journal::journal_set(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_topic" => journal::journal_topic(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_fill" => journal::journal_fill(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_assign_subject" => journal::journal_assign_subject(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_group_subjects" => journal::journal_group_subjects(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_averages" => journal::journal_averages(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_calendar" => journal::journal_calendar(core),

        #[cfg(not(feature = "journal-only"))]
        "set_subject" => {
            // предмет набора заданий
            let set = p.get("set").str_or("");
            let subject = p.get("subject").str_or("").trim().to_string();
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut m = st.get("set_subjects").clone();
                if m.is_null() {
                    m = Json::obj();
                }
                m.set(&set, subject.as_str());
                st.set("set_subjects", m);
                let mut subs = st.get("subjects").str_list();
                if !subject.is_empty() && !subs.contains(&subject) {
                    subs.push(subject.clone());
                    st.set("subjects", subs);
                }
            }
            core.save_settings();
            Ok(core.state_json())
        }

        #[cfg(not(feature = "journal-only"))]
        "rubric_set" => {
            // рубрика набора заданий: критерии с баллами и пороги оценок; проверенные работы пересчитываются
            let set = p.get("set").str_or("");
            if set.is_empty() {
                return Err("Не указан набор заданий".into());
            }
            let enabled=p.get("rubric").get("enabled").bool_or(true);
            let r = super::core::Rubric::from_json(&p.get("rubric").clone().with("enabled",true));
            if r.p5 <= r.p4 || r.p4 <= r.p3 || r.p3 <= 0.0 || r.p5 > 100.0 {
                return Err("Пороги оценок должны идти по возрастанию: «3» < «4» < «5» ≤ 100 %".into());
            }
            {
                let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                let mut m = st.get("rubrics").clone();
                if m.is_null() {
                    m = Json::obj();
                }
                if r.items.is_empty() {
                    m.remove(&set);
                } else {
                    let items: Vec<Json> = r.items.iter().map(|c| Json::obj().with("name", c.name.as_str()).with("max", c.max).with("desc", c.desc.as_str()).with("competencies", c.competencies.clone())).collect();
                    m.set(&set, Json::obj().with("enabled",enabled).with("items", Json::Arr(items)).with("scale", Json::obj().with("5", r.p5).with("4", r.p4).with("3", r.p3)));
                }
                st.set("rubrics", m);
            }
            core.save_settings();
            // пересчитать оценки уже проверенных работ этого набора
            let ids: Vec<String> = {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                ws.works.iter().filter(|w| core.set_for_work(&ws, w).map(|s| s.id == set).unwrap_or(false) && ws.outcomes.get(&w.id).map(|o| !o.llm.is_null()).unwrap_or(false)).map(|w| w.id.clone()).collect()
            };
            for id in &ids {
                let _ = core.refinalize(id);
            }
            core.save_session();
            Ok(core.state_json().with("recalculated", ids.len()))
        }

        // ------------------------------------------------ архив работ прошлых лет
        #[cfg(not(feature = "journal-only"))]
        "archive_summary" => Ok(super::history::arc_summary(&core.data_dir).with("settings", core.settings().get("archive").clone())),

        #[cfg(not(feature = "journal-only"))]
        "archive_list" => {
            let code = p.get("code").str_or("");
            let list: Vec<Json> = super::history::arc_load(&core.data_dir).iter().filter(|e| code.is_empty() || e.code == code).map(|e| e.meta().with("words", e.shingles.len())).collect();
            Ok(Json::obj().with("items", Json::Arr(list)))
        }

        #[cfg(not(feature = "journal-only"))]
        "archive_add_paths" => {
            // работы прошлых лет из папки или файлов: только отпечатки текста, в текущую проверку не попадают
            let code = p.get("code").str_or("").trim().to_string();
            if code.is_empty() {
                return Err("Укажите, какая это работа (шифр), например ПР3".into());
            }
            let group = p.get("group").str_or("").trim().to_string();
            let year = p.get("year").i64_or(0);
            // дата записи — 1 сентября указанного учебного года
            let date = if year > 1990 { ((year - 1970) as f64 * 365.2425 * 86400.0 + 243.0 * 86400.0) as u64 } else { super::core::now_s() };
            let files = super::core::Core::expand(&p.get("paths").str_list());
            let (task_sh, title): (std::collections::HashSet<u64>, String) = {
                let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
                let set = ws.sets.iter().find(|s| s.topic() == code);
                (
                    set.map(|s| s.variants.values().flat_map(|v| super::detect::archive_shingles(&format!("{}\n{}", v.task_visible, v.key))).collect()).unwrap_or_default(),
                    set.map(|s| s.title.clone()).unwrap_or_default(),
                )
            };
            let mut items = Vec::new();
            let mut skipped: Vec<String> = Vec::new();
            for (f, _) in files {
                let Ok(bytes) = super::vault::read(&f) else { continue };
                let name = super::core::file_name(&f);
                let text = match super::core::extract_safe(&f, &bytes) {
                    Ok(x) if !x.needs_pdf && !x.needs_images => x.visible(),
                    _ => {
                        skipped.push(name);
                        continue;
                    }
                };
                if text.split_whitespace().count() < 40 {
                    skipped.push(name);
                    continue;
                }
                // ФИО — из имени файла Moodle или из имени файла/папки
                let student = super::moodle::parse_name(&name).map(|x| x.0).unwrap_or_else(|| {
                    let stem = std::path::Path::new(&name).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    stem.replace(['_', '-'], " ").split_whitespace().take(3).collect::<Vec<_>>().join(" ")
                });
                items.push(super::history::ArcEntry {
                    code: code.clone(),
                    title: title.clone(),
                    group: group.clone(),
                    student,
                    date,
                    hash: format!("{:x}", super::core::fnv(&bytes)),
                    shingles: super::detect::archive_shingles(&text).difference(&task_sh).copied().collect(),
                    ..Default::default()
                });
            }
            let n = super::history::arc_add(&core.data_dir, items);
            core.compute_plagiarism();
            Ok(super::history::arc_summary(&core.data_dir).with("added", n).with("skipped", skipped))
        }

        #[cfg(not(feature = "journal-only"))]
        "archive_delete" => {
            let n = super::history::arc_delete(&core.data_dir, &p.get("ids").str_list(), &p.get("code").str_or(""));
            core.compute_plagiarism();
            Ok(super::history::arc_summary(&core.data_dir).with("removed", n))
        }

        "data_dir_move" => {
            // перенести настройки, сессию и журнал в другую папку; вступает в силу после перезапуска
            let to = std::path::PathBuf::from(p.get("dir").str_or("").trim());
            let std_dir = super::core::standard_data_dir();
            if to.as_os_str().is_empty() {
                return Err("Выберите папку".into());
            }
            if super::core::portable_dir().map(|d| d == core.data_dir).unwrap_or(false) {
                return Err("Включён переносной режим: данные лежат в папке «Данные» рядом с программой. Чтобы перенести их, сначала выключите переносной режим (удалите portable.txt рядом с программой).".into());
            }
            // «вернуть стандартную» — тоже перенос, в стандартную папку
            let to = if p.get("reset").bool_or(false) { std_dir.clone() } else { to };
            if !to.is_absolute() { return Err("Укажите абсолютный путь к папке данных".into()); }
            if super::core::same_profile_path(&to, &core.data_dir) {
                return Err("Данные уже лежат в этой папке".into());
            }
            if to.starts_with(&core.data_dir) {
                return Err("Нельзя перенести данные внутрь их же папки".into());
            }
            if super::journal_store::active(&core.data_dir)? {
                return Err("Для смены папки сначала верните журнал из SQLite в JSON в настройках копирования.".into());
            }
            std::fs::create_dir_all(&to).map_err(|e| format!("Не удалось создать папку {}: {}", to.display(), e))?;
            if super::journal_store::active(&to)? {
                return Err("Папка назначения уже содержит рабочий журнал SQLite; данные не скопированы.".into());
            }
            if !super::core::same_profile_path(&to,&std_dir) && to.join("settings.json").exists() && !p.get("use_existing").bool_or(false) {
                return Ok(Json::obj().with("exists", true).with("dir", to.to_string_lossy().to_string()));
            }
            core.try_save_session()?;
            core.try_save_settings()?;
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            let n = super::journal_store::with_inactive_guard(&core.data_dir, || {
                super::journal_store::with_inactive_guard(&to, || {
                    let n = if to.join("settings.json").exists() && p.get("use_existing").bool_or(false) {
                        0
                    } else {
                        super::transfer::copy_legacy_profile(&core.data_dir, &to)?
                    };
                    std::fs::create_dir_all(&std_dir).map_err(|e| e.to_string())?;
                    let pointer = std_dir.join("moved_to.txt");
                    if super::core::same_profile_path(&to,&std_dir) && super::core::installer_data_dir().is_none() {
                        match std::fs::remove_file(pointer) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                            _ => {}
                        }
                    } else {
                        super::vault::write_import_file(&pointer, to.to_string_lossy().as_bytes(), false)
                            .map_err(|e| format!("Не удалось запомнить папку данных: {e}"))?;
                    }
                    Ok(n)
                })
            })?;
            core.log(&format!("Папка данных: {} → {} (после перезапуска)", core.data_dir.display(), to.display()));
            Ok(Json::obj().with("dir", to.to_string_lossy().to_string()).with("files", n).with("restart", true))
        }

        "app_restart" => {
            // перезапуск приложения (после смены папки данных): сохранить всё, запустить заново и выйти
            core.try_save_session()?;
            core.try_save_settings()?;
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                #[cfg(not(feature = "journal-only"))]
                let args = if p.get("install_subject").bool_or(false) {
                    " -ArgumentList '--install-subject-runtime'"
                } else { "" };
                #[cfg(feature = "journal-only")]
                let args = "";
                let cmd = format!("Start-Sleep -Milliseconds 1200; Start-Process -FilePath '{}'{args}", exe.to_string_lossy().replace('\'', "''"));
                std::process::Command::new("powershell.exe")
                    .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &cmd])
                    .creation_flags(0x08000000)
                    .spawn()
                    .map_err(|e| format!("не удалось перезапустить: {}", e))?;
                #[cfg(not(feature = "journal-only"))]
                super::llamacpp::stop_all();
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    std::process::exit(0);
                });
                Ok(Json::obj().with("restarting", true))
            }
            #[cfg(not(windows))]
            {
                Err("Перезапустите тестовый сервер вручную.".into())
            }
        }

        "portable_info" => {
            let exe_dir = super::core::portable_parent();
            Ok(Json::obj()
                .with("portable", super::core::portable_dir().map(|d| d == core.data_dir).unwrap_or(false))
                .with("data_dir", core.data_dir.to_string_lossy().to_string())
                .with("standard", super::core::same_profile_path(&core.data_dir, &super::core::standard_data_dir()))
                .with("installer", if super::enterprise::portable() {String::new()} else {super::core::installer_data_dir().map(|d| d.to_string_lossy().to_string()).unwrap_or_default()})
                .with("standard_dir", super::core::standard_data_dir().to_string_lossy().to_string())
                .with("exe_dir", exe_dir.map(|d| d.to_string_lossy().to_string()).unwrap_or_default()))
        }

        "portable_enable" => {
            // переносной режим: данные — в папку «Данные» рядом с программой; вступит в силу после перезапуска
            let exe_dir = super::core::portable_parent().ok_or("Не удалось определить папку программы")?;
            let dest = exe_dir.join("Данные");
            if dest == core.data_dir {
                return Err("Переносной режим уже включён".into());
            }
            if dest.join("settings.json").exists() {
                return Err(format!("В папке «{}» уже есть данные — переносной режим включится сам при следующем запуске", dest.display()));
            }
            if super::journal_store::active(&core.data_dir)? || (dest.is_dir() && super::journal_store::active(&dest)?) {
                return Err("Перед включением переносного режима верните журнал из SQLite в JSON. Исходная папка не изменена.".into());
            }
            std::fs::create_dir_all(&dest).map_err(|e| format!("Не удалось создать папку рядом с программой ({}): {}. Переносной режим работает, если программа лежит в папке, куда можно писать (например, на флешке).", dest.display(), e))?;
            core.try_save_session()?;
            core.try_save_settings()?;
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            let n = super::journal_store::with_inactive_guard(&core.data_dir, || {
                super::journal_store::with_inactive_guard(&dest, || {
                    let n = super::transfer::copy_legacy_profile(&core.data_dir, &dest)?;
                    super::vault::write_import_file(&exe_dir.join("portable.txt"),
                        "Переносной режим. Данные в папке «Данные» рядом с программой.".as_bytes(), false)
                        .map_err(|e| e.to_string())?;
                    Ok(n)
                })
            })?;
            Ok(Json::obj().with("dir", dest.to_string_lossy().to_string()).with("files", n))
        }

        #[cfg(not(feature = "journal-only"))]
        "calibration" => Ok(super::history::cal_summary(&core.data_dir, &p.get("code").str_or(""))),

        // ------------------------------------------------ отчёты по журналу
        #[cfg(not(feature = "checking-only"))]
        "journal_debtors" => journal::journal_debtors(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_student_report" => journal::journal_student_report(core, p),

        #[cfg(not(feature = "journal-only"))]
        "defense_plan" => {
            // кого вызвать на устную защиту: признаки ИИ, списывание, совпадение с архивом — с вопросами
            let path = p.get("path").str_or("");
            let only = p.get("group").str_or("");
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let mut items: Vec<(String, String, String, Vec<String>, Json)> = Vec::new(); // группа, студент, работа, причины, вопросы
            let only_set = p.get("set").str_or("");
            for w in &ws.works {
                if !report::set_matches(core, &ws, w, &only_set) || (!only.is_empty() && w.group != only && core.program_of(&w.group) != only) {
                    continue;
                }
                let Some(o) = ws.outcomes.get(&w.id) else { continue };
                let mut why: Vec<String> = Vec::new();
                match o.violation.as_str() {
                    "ai" => why.push(format!("признаки ИИ{}", if o.ai_evidence.is_empty() { String::new() } else { format!(": {}", o.ai_evidence.iter().take(2).cloned().collect::<Vec<_>>().join("; ")) })),
                    "plagiarism" => why.push(format!("совпадает с работой: {}", o.plag.iter().map(|(n, sc)| format!("{} ({} %)", n, (sc * 100.0).round())).collect::<Vec<_>>().join(", "))),
                    _ => {}
                }
                if o.violation.is_empty() && !o.ai_suspect.is_null() && o.ai_decision.is_empty() {
                    why.push("есть подозрение на ИИ — решение не принято".into());
                }
                if let Some(h) = ws.archive_hits.get(&w.id) {
                    why.push(format!("совпадает с работой прошлых лет: {}", h.iter().map(|(l, sc)| format!("{} ({} %)", l, (sc * 100.0).round())).collect::<Vec<_>>().join(", ")));
                }
                if why.is_empty() {
                    continue;
                }
                let (who, _) = core.authors(&ws, w);
                let code = core.set_for_work(&ws, w).map(|s| s.topic()).unwrap_or_default();
                items.push((w.group.clone(), who.join(", "), if code.is_empty() { w.name.clone() } else { format!("{} ({})", code, w.name) }, why, o.oral.get("questions").clone()));
            }
            drop(ws);
            items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            let title = if only.is_empty() { "План устной защиты".to_string() } else { format!("План устной защиты — {}", only) };
            let mut blocks = vec![Block::Title(title.clone()), Block::Sub(format!("Сформировано {}. Студентов: {}. Признаки — подсказка нейросети и автоматических проверок, решение за преподавателем.", super::report::today_str(), items.len()))];
            let mut no_q = 0;
            for (i, (g, who, work, why, qs)) in items.iter().enumerate() {
                blocks.push(Block::Heading(format!("{}. {} — {}", i + 1, who, g)));
                blocks.push(Block::Para(format!("Работа: {}", work)));
                blocks.push(Block::Para(format!("Почему: {}.", why.join("; "))));
                if qs.as_arr().is_empty() {
                    no_q += 1;
                    blocks.push(Block::Para("Вопросы не составлены (карточка работы → «Вопросы для устной защиты»).".into()));
                } else {
                    for (k, q) in qs.as_arr().iter().enumerate() {
                        let exp = q.get("expect").str_or("");
                        blocks.push(Block::Para(format!("{}) {}{}", k + 1, q.get("q").str_or(""), if exp.is_empty() { String::new() } else { format!(" — ожидается: {}", exp) })));
                    }
                }
                blocks.push(Block::Para("Итог защиты: ☐ защитил(а), оценка ____   ☐ не защитил(а)".into()));
            }
            if items.is_empty() {
                blocks.push(Block::Para("Работ с признаками ИИ или списывания нет — защита не нужна.".into()));
            }
            std::fs::write(&path, super::report::docx_blocks(&title, &blocks, false)).map_err(|e| format!("не удалось сохранить: {}", e))?;
            Ok(Json::obj().with("path", path).with("students", items.len()).with("no_questions", no_q))
        }

        #[cfg(not(feature = "journal-only"))]
        "defense_candidates" => {
            // работы для защиты без вопросов — интерфейс составит вопросы по очереди
            let only = p.get("group").str_or("");
            let only_set = p.get("set").str_or("");
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = ws
                .works
                .iter()
                .filter(|w| only.is_empty() || w.group == only || core.program_of(&w.group) == only)
                .filter(|w| report::set_matches(core, &ws, w, &only_set))
                .filter(|w| {
                    ws.outcomes.get(&w.id).map(|o| (!o.violation.is_empty() || (!o.ai_suspect.is_null() && o.ai_decision.is_empty()) || ws.archive_hits.contains_key(&w.id)) && o.oral.get("questions").as_arr().is_empty() && !o.llm.is_null()).unwrap_or(false)
                })
                .map(|w| w.id.clone())
                .collect();
            Ok(Json::obj().with("ids", ids))
        }

        #[cfg(not(feature = "checking-only"))]
        "reminders_check" => {
            // сроки сдачи из календаря: скоро срок, а работу сдали не все
            let rem = core.settings().get("reminders").clone();
            let days = rem.get("days").f64_or(2.0).max(0.0);
            let v = journal_view(core, &Json::obj());
            let now = super::core::now_s() as i64;
            let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
            let mut list: Vec<Json> = Vec::new();
            let mut sent = rem.get("sent").clone();
            if sent.is_null() {
                sent = Json::obj();
            }
            let mut to_send: Vec<(String, String)> = Vec::new();
            for g in v.get("groups").as_arr() {
                let gname = g.get("name").str_or("");
                let roster: Vec<&Json> = g.get("students").as_arr().iter().filter(|s| s.get("in_roster").bool_or(true)).collect();
                for t in g.get("topics").as_arr() {
                    let dl = t.get("deadline").str_or("");
                    if dl.is_empty() || t.get("kind").str_or("") == "custom" {
                        continue;
                    }
                    let Some(at) = super::journal::parse_local(&dl) else { continue };
                    let at = at - tz;
                    let left = at - now;
                    if left < 0 || left as f64 > days * 86400.0 {
                        continue;
                    }
                    let code = t.get("code").str_or("");
                    let missing: Vec<String> = roster.iter().filter(|s| {
                        s.get("cells").get(&code).get("grade").is_null() &&
                        !(t.get("attestation_final").bool_or(false) && s.get("attestations").as_arr().iter()
                            .flat_map(|course| course.get("semesters").as_arr())
                            .any(|term| term.get("resolved_test_code").as_str() == Some(code.as_str())
                                && term.get("test_exempt").bool_or(false)))
                    }).map(|s| s.get("name").str_or("")).collect();
                    if missing.is_empty() {
                        continue;
                    }
                    let item = Json::obj().with("group", gname.as_str()).with("code", code.as_str()).with("title", t.get("title").str_or("").as_str()).with("deadline", dl.as_str()).with("hours_left", (left / 3600) as i64).with("missing", missing.len()).with("of", roster.len());
                    list.push(item);
                    let key = format!("{}|{}|{}", gname, code, dl);
                    if sent.get(&key).is_null() {
                        sent.set(&key, now as f64);
                        let when = if left < 86400 { format!("через {} ч", (left / 3600).max(1)) } else { format!("через {} дн.", (left + 43199) / 86400) };
                        to_send.push(if super::notify::english(core) {
                            (format!("Deadline approaching: {code} ({gname})"),format!("Due {}. Missing: {} of {}.",dl.replace('T'," "),missing.len(),roster.len()))
                        } else { (format!("Скоро срок {} у {}", code, gname), format!("Срок {} ({}), не сдали {} из {}", when, dl.replace('T', " "), missing.len(), roster.len())) });
                    }
                }
            }
            if !to_send.is_empty() && rem.get("enabled").bool_or(true) {
                {
                    let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
                    let mut r = st.get("reminders").clone();
                    if r.is_null() {
                        r = Json::obj();
                    }
                    r.set("sent", sent);
                    st.set("reminders", r);
                }
                core.save_settings();
                let st = core.settings();
                if super::notify::wanted(&st, "deadline") {
                    for (t, b) in &to_send {
                        super::notify::send(core, "deadline", t, b);
                    }
                }
            }
            Ok(Json::obj().with("items", Json::Arr(list)).with("notified", to_send.len()))
        }

        #[cfg(not(feature = "checking-only"))]
        "journal_group_rule" => journal::journal_group_rule(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_group_grade" => journal::journal_group_grade(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_semester_credit" => journal::journal_semester_credit(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_attestation_fix" => journal::journal_attestation_fix(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_clear" => journal::journal_clear(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_attendance_clear" => journal::journal_attendance_clear(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_lesson" => journal::journal_lesson(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_makeup" => journal::journal_makeup(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_lessons_add" => journal::journal_lessons_add(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_marks" => journal::journal_marks(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_import_xlsx" => journal::journal_import_xlsx(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_topics_move" => journal::journal_topics_move(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_calcs" => journal::journal_calcs(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_calc_test" => journal::journal_calc_test(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_topics_clear" => journal::journal_topics_clear(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_semester_periods" => journal::journal_semester_periods(core, p),
        #[cfg(not(feature = "checking-only"))]
        "journal_semesters" => journal::journal_semesters(core, p),

        #[cfg(not(feature = "checking-only"))]
        "journal_export" | "journal_preview" => {
            let preview = method == "journal_preview";
            let teacher = core.settings().get("teacher").str_or("");
            let teacher = if teacher.trim().is_empty() { "________________" } else { teacher.trim() };
            let mut subject = p.get("f_subject").str_or("");
            if subject.is_empty() {
                let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                let subjects = j.topics.iter().filter(|(g,_)| p.get("group").as_str().is_none_or(|name|name==g.as_str()))
                    .flat_map(|(_,m)|m.values()).map(|t|t.subject.as_str()).filter(|s|!s.is_empty()).collect::<std::collections::BTreeSet<_>>();
                if subjects.len()==1 {subject = subjects.first().unwrap().to_string();}
            }
            let meta = format!("Дисциплина: {}   ·   Группа: {}   ·   Преподаватель: {}   ·   {}",
                if subject.is_empty() { "все дисциплины" } else { &subject },
                p.get("group").str_or("все группы"), teacher, super::report::today_str());
            // журнал в Excel или Word: столбцы — по галочкам (`cols`), темы — по фильтру семестра и предмета.
            // В Excel все выбранные блоки идут на одном листе, Word сохраняет разбиение на страницы.
            // `semesters` задаёт периоды, для которых нужны отдельные блоки и общая сводка.
            let path = p.get("path").str_or("");
            let fmt = p.get("format").str_or("xlsx");
            // режимы семестров: filter — как фильтр журнала (один или все вместе), each — каждый
            // отдельно (+ сводка), joined — одна таблица, у каждого семестра свои итоги, и итог за всё,
            // summary — только итоги по семестрам
            let mut sems = p.get("semesters").str_list();
            let requested_mode = p.get("sem_mode").str_or(if sems.is_empty() { "filter" } else { "each" });
            // Word has no wide side-by-side header. Preserve its paginated semester layout.
            let with_total_band = requested_mode == "template_total";
            let split_only = requested_mode == "split";
            let mut seen = std::collections::BTreeSet::new();
            sems.retain(|sem| !sem.is_empty() && seen.insert(sem.clone()));
            if matches!(requested_mode.as_str(), "pooled" | "split" | "template_total") && sems.is_empty() {
                return Err("Отметьте хотя бы один семестр для расчёта.".into());
            }
            let mode = if split_only || (fmt == "docx" && matches!(requested_mode.as_str(), "template" | "template_total")) {
                "each".to_string()
            } else { requested_mode };
            if mode != "filter" && sems.is_empty() {
                let mut p0 = p.clone();
                p0.set("f_semester", "");
                sems = journal_view(core, &p0).get("semesters").str_list();
            }
            // Это только подпись: отбор данных и поиск результатов всегда по исходной строке.
            // Не делаем неразличимыми одноимённые периоды разных лет в одной выгрузке.
            let hide_year = p.get("hide_semester_year").as_bool().unwrap_or_else(|| core.settings().get("journal_opts").get("hide_semester_year").bool_or(false))
                && layout::distinct_short_periods(&sems);
            let p = &p.clone().with("hide_semester_year", hide_year);
            // Оба варианта оценок используют один и тот же выбор семестров и макет.
            // Нельзя строить блок с «2» без фильтра или отдавать оценки при выборе
            // одной посещаемости (в том числе в дополнительной годовой сводке).
            let parts = p.get("parts").str_list();
            let want = |k: &str| parts.iter().any(|x| x == k);
            let grades = parts.is_empty() || want("grades");
            let twos = want("twos");
            let attestation = layout::Attestations::read(core, &p);
            let include_in_attendance = p.get("attendance_result").bool_or(grades || twos);
            let make_grades = |filter: &Json| match mode.as_str() {
                "joined" => joined_sheet(core, filter, &sems, None),
                "template" | "template_total" => joined_sheet(core, filter, &sems, Some(&attestation)),
                "pooled" => journal_sheet(core, &filter.clone().with("f_semester", "").with("f_semesters", sems.clone())),
                "summary" => semester_summary(core, filter, &sems).0,
                _ => journal_sheet(core, filter),
            };
            let label_twos = |mut sh: JSheet| {
                sh.title = format!("С учётом того, что несданные работы — это «2» · {}", sh.title);
                sh.legend = format!("С учётом «2» за несданные работы; средние пересчитаны. {}", sh.legend);
                sh
            };
            let summary = if mode == "each" && !split_only && sems.len() > 1 && (with_total_band || p.get("summary").bool_or(true)) && (grades || twos) {
                let mut sh = if grades {
                    semester_summary(core, &p, &sems).0
                } else {
                    label_twos(semester_summary(core, &p.clone().with("missing_two", true), &sems).0)
                };
                attestation.append(&mut sh, &p, &sems, false);
                Some(sh)
            } else { None };
            let units = if mode == "each" { sems.clone() } else { vec![String::new()] };
            let mut sheets = Vec::new();
            for sem in units {
                let mut filter = p.clone();
                if !sem.is_empty() {
                    filter.set("f_semester", sem.as_str());
                }
                let mut list = Vec::new();
                let selected = if matches!(mode.as_str(), "joined" | "summary" | "template" | "template_total" | "pooled") {
                    sems.clone()
                } else {
                    filter.get("f_semester").as_str().filter(|s| !s.is_empty()).map(String::from).into_iter().collect()
                };
                let footer = if selected.len() == 1 {
                    layout::semester_footer(core, &filter.clone().with("f_semester", &selected[0]))
                } else { String::new() };
                if grades { list.push(make_grades(&filter)); }
                if twos { list.push(label_twos(make_grades(&filter.clone().with("missing_two", true)))); }
                for sh in &mut list {
                    if !footer.is_empty() { sh.footer = footer.clone(); }
                    if !matches!(mode.as_str(), "template" | "template_total") { attestation.append(sh, &filter, &selected, false); }
                }
                let mut has_attendance = false;
                let mut add = |filter: &Json| {
                    let before = list.len();
                    if want("attendance") {
                        list.extend(attendance_sheets(core, filter, include_in_attendance.then_some(&attestation)));
                        has_attendance |= list.len() != before;
                    }
                    if p.get("competencies").bool_or(false) { list.extend(layout::competencies(core, filter)); }
                    if let Some(s) = filter.get("f_semester").as_str().filter(|s| !s.is_empty()) {
                        let footer = layout::semester_footer(core, filter);
                        for sh in &mut list[before..] {
                            if fmt == "docx" { sh.title.push_str(&format!(" · {}", layout::semester_label(s, p))); }
                            if sh.footer.is_empty() { sh.footer = footer.clone(); }
                        }
                    }
                };
                if matches!(mode.as_str(), "joined" | "summary" | "template" | "template_total" | "pooled") {
                    for s in &sems {
                        add(&filter.clone().with("f_semester", s));
                    }
                } else { add(&filter); }
                if grades || twos || has_attendance {
                    sheets.push((sem, list.remove(0), list));
                }
            }
            if sheets.is_empty() {
                return Err(if grades || twos { "Выберите хотя бы один семестр." } else {
                    "Для выгрузки посещаемости добавьте занятия или выберите оценки."
                }.into());
            }
            let bytes = if fmt == "docx" {
                let mut all: Vec<&JSheet> = Vec::new();
                for (_, sh, extra) in &sheets {
                    all.push(sh);
                    all.extend(extra.iter());
                }
                all.extend(summary.iter());
                let doc_title = all.first().map(|s| s.title.clone()).unwrap_or_default();
                let (pages, blocks) = layout::word(&all, &meta, teacher);
                let view = layout::snapshot(pages, p)?;
                if preview { return Ok(view); }
                super::report::docx_blocks(&doc_title, &blocks, true)
            } else {
                let mut all = Vec::new();
                let mut period_heads = Vec::new();
                for (sem, sh, extra) in &sheets {
                    if grades && !sem.is_empty() && !all.is_empty() {
                        period_heads.push((all.len(), sem.as_str()));
                    }
                    all.push(sh);
                    all.extend(extra.iter());
                }
                all.extend(summary.iter());
                // Старый параметр layout (в том числе sheets) игнорируем:
                // это же правило для предпросмотра, кнопки «Сохранить» и API.
                let pages = [layout::page("Журнал".into(), &all, &period_heads)];
                let view = layout::snapshot(layout::excel(&pages), p)?;
                if preview { return Ok(view); }
                super::report::xlsx_pages_with_preset(&pages,Some(&super::journal_preset::write(p)))
            };
            write_journal_export(core, &path, &bytes)?;
            Ok(Json::obj().with("path", path))
        }

        // ссылка из работы студента — в браузере по умолчанию (без cmd: в адресе бывают & и ^)
        "open_url" => {
            let url = p.get("url").str_or("");
            let l = url.to_lowercase();
            if !(l.starts_with("http://") || l.starts_with("https://")) || url.chars().any(|c| c.is_control() || c == '"' || c == ' ') {
                return Err("Это не ссылка на сайт".into());
            }
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", &url])
                    .spawn().map_err(|e| format!("Не удалось открыть ссылку в браузере: {e}"))?;
            }
            #[cfg(not(target_os = "windows"))]
            open_in_os(&url, false)?;
            Ok(Json::obj().with("ok", true))
        }

        // как будет выглядеть текст после обезличивания
        #[cfg(not(feature = "journal-only"))]
        "anon_preview" => settings_api::anon_preview(core, p),

        "notify_test" => settings_api::notify_test(core),

        // ---- обновления с GitHub
        "update_check" => {
            if p.get("auto").bool_or(false) && !super::updater::due(&core.settings()) {
                return Ok(Json::obj().with("skipped", true));
            }
            let r = super::updater::check(core)?;
            let skip = core.settings().get("updates").get("skip").str_or("");
            if p.get("auto").bool_or(false) && r.get("available").bool_or(false) && r.get("version").str_or("") != skip {
                super::notify::bilingual(core,"update",("Вышла новая версия",&format!("Evalvium {} — откройте приложение, чтобы обновиться.", r.get("version").str_or(""))),("Update available",&format!("Version {} is available. Open the app for details.",r.get("version").str_or(""))));
            }
            Ok(r)
        }
        "update_download" => {
            let size=p.get("size").as_f64().filter(|n|n.is_finite()&&n.fract()==0.&&*n>0.&&*n<=512.0*1024.0*1024.0).ok_or("Недопустимый размер файла обновления.")? as u64;
            let script = super::updater::download(core, &p.get("url").str_or(""), &p.get("version").str_or(""),
                size, &p.get("digest").str_or(""))?;
            Ok(Json::obj().with("script", script))
        }
        "update_apply" => {
            super::updater::apply_and_exit(core, &p.get("script").str_or(""))?;
            Ok(Json::obj().with("ok", true).with("restarting",false))
        }

        // ---- перенос всего приложения одним файлом
        "export_all" => super::transfer::export(core, &p.get("path").str_or(""), &super::transfer::Parts::user_selection(p.get("parts"))),
        "import_inspect" => imports::import_inspect(core, p),
        "import_all" => imports::import_all(core, p),

        // ---- свои темы и шрифты
        "read_text" => {
            let path = p.get("path").str_or("");
            let ext = super::core::ext_of(&path);
            if !["json", "txt", "proverka-theme"].contains(&ext.as_str()) {
                return Err("Нужен файл .json".into());
            }
            let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
            if meta.len() > 30_000_000 {
                return Err("Файл слишком большой".into());
            }
            Ok(Json::obj().with("text", super::vault::read_to_string(&path).map_err(|e| format!("не удалось прочитать: {}", e))?))
        }
        "font_import" => {
            // .ttf/.otf/.woff/.woff2 — копия в папку данных/fonts
            let path = p.get("path").str_or("");
            let ext = super::core::ext_of(&path);
            if !["ttf", "otf", "woff", "woff2"].contains(&ext.as_str()) {
                return Err("Нужен файл шрифта: .ttf, .otf, .woff или .woff2".into());
            }
            let b = super::vault::read(&path).map_err(|e| e.to_string())?;
            let file = save_font(core, &super::core::file_name(&path), &b)?;
            Ok(Json::obj().with("file", file))
        }
        "font_save" => {
            let b = b64_decode(&p.get("b64").str_or(""));
            if b.is_empty() {
                return Err("пустой шрифт".into());
            }
            let file = save_font(core, &p.get("file").str_or("font.ttf"), &b)?;
            Ok(Json::obj().with("file", file))
        }
        "font_b64" => {
            let file = p.get("file").str_or("");
            if file.contains(['/', '\\']) || file.contains("..") {
                return Err("неверное имя".into());
            }
            let b = std::fs::read(core.data_dir.join("fonts").join(&file)).map_err(|e| e.to_string())?;
            Ok(Json::obj().with("b64", b64(&b)))
        }
        "font_delete" => {
            let file = p.get("file").str_or("");
            if file.contains(['/', '\\']) || file.contains("..") {
                return Err("неверное имя".into());
            }
            let _ = std::fs::remove_file(core.data_dir.join("fonts").join(&file));
            Ok(Json::obj().with("ok", true))
        }
        "copy_file" => {
            // экспорт шрифта: из папки данных — куда выбрал преподаватель
            let file = p.get("font").str_or("");
            if file.contains(['/', '\\']) || file.contains("..") {
                return Err("неверное имя".into());
            }
            std::fs::copy(core.data_dir.join("fonts").join(&file), p.get("to").str_or("")).map_err(|e| format!("не удалось сохранить: {}", e))?;
            Ok(Json::obj().with("ok", true))
        }

        // сохранить текст в файл, выбранный в окне «Сохранить как»
        #[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
        "comments_classify" => {
            // разбор комментариев к оценкам нейросетью: что каждый значит для журнала
            let list: Vec<String> = p.get("comments").as_arr().iter().map(|x| x.str_or("")).filter(|x| !x.trim().is_empty()).take(80).collect();
            if list.is_empty() {
                return Ok(Json::obj().with("items", Json::arr()));
            }
            let body: String = list.iter().enumerate().map(|(i, c)| format!("{}. {}\n", i + 1, c.replace('\n', " ").chars().take(400).collect::<String>())).collect();
            let build = move |_lvl: usize| format!("Комментарии преподавателя к оценкам студентов:\n{}\nДля каждого комментария верни JSON {{\"items\": [{{\"n\": номер, \"as\": \"none|debt|debt_drop|ai|plagiarism|mixed\", \"phrase\": \"ключевые слова из комментария\", \"why\": \"коротко почему\"}}]}}.", body);
            let raw = super::grader::ask_once(core, SYSTEM_COMMENTS, &build, true)?;
            let j = json::extract_object(&raw).ok_or("нейросеть ответила не в формате JSON")?;
            let items: Vec<Json> = j
                .get("items")
                .as_arr()
                .iter()
                .filter_map(|it| {
                    let n = it.get("n").as_f64()? as usize;
                    let a = it.get("as").str_or("none");
                    let a = if matches!(a.as_str(), "none" | "debt" | "debt_drop" | "ai" | "plagiarism" | "mixed") { a } else { "none".to_string() };
                    let c = list.get(n.checked_sub(1)?)?;
                    Some(Json::obj().with("comment", c.as_str()).with("as", a.as_str()).with("phrase", it.get("phrase").str_or("").as_str()).with("why", it.get("why").str_or("").as_str()))
                })
                .collect();
            Ok(Json::obj().with("items", Json::Arr(items)))
        }
        "stats_export" => exports::stats_export(p),
        "save_b64" => exports::save_b64(p),
        ipc::SaveCmd::NAME => ipc::SaveCmd::call(p, exports::save_text),

        // ---------- шифрование данных (152-ФЗ) ----------
        "vault_status" => {
            let m = super::vault::meta_in(&core.data_dir);
            let (enc, plain) = super::vault::stats(&core.data_dir);
            let kf_ok = !m.key_file.is_empty() && super::vault::read_key_file(&m.key_file).is_some();
            let kf_plain = !m.key_file.is_empty() && super::vault::key_from_file(&m.key_file).is_some();
            Ok(Json::obj()
                .with("on", super::vault::is_on_in(&core.data_dir))
                .with("locked", super::vault::is_locked_in(&core.data_dir))
                .with("ui_language", core.settings().get("ui_language").str_or("ru"))
                .with("mode", m.mode.as_str())
                .with("key_file", m.key_file.as_str())
                .with("key_file_ok", kf_ok)
                .with("key_file_plain", kf_plain)
                .with("password", m.pw.is_some())
                .with("autolock", m.autolock)
                .with("shown", m.shown)
                .with("encrypted", enc)
                .with("plain", plain)
                .with("key_file_name", super::vault::KEY_FILE_NAME))
        }
        "vault_enable" => {
            core.save_session();
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            let code = super::vault::enable_with_password(&core.data_dir, &p.get("password").str_or(""))?;
            core.save_session();
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            core.log("Шифрование данных включено");
            Ok(Json::obj().with("code", code))
        }
        "vault_disable" => {
            if core.running.load(Ordering::SeqCst) {
                return Err("Идёт проверка — выключить шифрование можно после неё".into());
            }
            core.save_session();
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            let n = super::vault::disable(&p.get("password").str_or(""))?;
            core.save_session();
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            core.log(&format!("Шифрование данных выключено (расшифровано файлов: {})", n));
            Ok(Json::obj().with("decrypted", n))
        }
        "vault_code" => {
            // с паролем входа код показывается только после пароля: им открываются все данные
            super::vault::verify_password(&p.get("password").str_or(""))?;
            let c = super::vault::recovery_code()?;
            super::vault::mark_shown();
            Ok(Json::obj().with("code", c))
        }
        "vault_save_key" => {
            super::vault::save_key_file(&p.get("path").str_or(""), &p.get("password").str_or(""))?;
            Ok(Json::obj().with("ok", true))
        }
        "vault_mode" => {
            super::vault::set_mode(&p.get("mode").str_or("account"), &p.get("path").str_or(""), &p.get("password").str_or(""))?;
            Ok(Json::obj().with("ok", true))
        }
        "vault_password" => {
            // поставить / сменить / убрать пароль входа
            if p.get("remove").bool_or(false) {
                super::vault::remove_password(&p.get("password").str_or(""))?;
                core.log("Пароль входа снят");
                return Ok(Json::obj().with("ok", true));
            }
            if core.running.load(Ordering::SeqCst) && p.get("rekey").bool_or(true) {
                return Err("Идёт проверка — сменить ключ шифрования можно после неё".into());
            }
            // перед сменой ключа — записать всё несохранённое старым ключом
            core.save_session();
            core.journal.lock().unwrap_or_else(|e| e.into_inner()).save()?;
            let (n, removed) = super::vault::set_password(&p.get("password").str_or(""), &p.get("old").str_or(""), &p.get("code").str_or(""), p.get("rekey").bool_or(true), p.get("autolock").f64_or(15.0).max(0.0) as u32)?;
            core.log(&format!("Пароль входа установлен{}", if n > 0 { format!(", ключ шифрования сменён (перешифровано файлов: {})", n) } else { String::new() }));
            Ok(Json::obj().with("rekeyed", n).with("replaced_key_file", removed))
        }
        "vault_autolock" => {
            super::vault::set_autolock(p.get("minutes").f64_or(0.0).max(0.0) as u32)?;
            Ok(Json::obj().with("ok", true))
        }
        "vault_lock" => {
            if core.running.load(Ordering::SeqCst) {
                return Err("Идёт проверка — приложение заблокируется после неё".into());
            }
            core.save_session();
            {
                let mut journal = core.journal.lock().unwrap_or_else(|e| e.into_inner());
                // Если журнал не открылся, сохранять нечего. Блокировку это не отменяет.
                if journal.read_error.is_none() {
                    journal.save()?;
                }
            }
            #[cfg(not(feature = "journal-only"))]
            super::validation::stop(core);
            super::vault::lock()?;
            core.forget_data();
            if super::vault::meta().mode == "file" && !super::vault::has_password() {
                core.log("Данные закрыты; откроются файлом ключа");
            }
            Ok(core.state_json())
        }
        "vault_presence" => {
            // режим «только файл ключа»: файл ключа на месте? Нет — данные закрываются сразу
            let m = super::vault::meta();
            if m.mode != "file" {
                return Ok(Json::obj().with("watch", false));
            }
            let found = super::vault::key_file_present();
            let locked = super::vault::is_locked();
            if found.is_empty() && !locked {
                #[cfg(not(feature = "journal-only"))]
                if core.running.load(Ordering::SeqCst) {
                    let _ = grader::stop(core, None, false);
                }
                core.save_session();
                // При извлечении ключа нельзя оставлять персональные данные открытыми.
                let save = core.journal.lock().unwrap_or_else(|e| e.into_inner()).save();
                if let Err(e) = &save {
                    core.log(e);
                }
                #[cfg(not(feature = "journal-only"))]
                super::validation::stop(core);
                super::vault::lock_absent()?;
                core.forget_data();
                core.log("Файл ключа пропал (флешку вынули или файл перемещён) — данные закрыты");
                return Ok(Json::obj().with("watch", true).with("present", "").with("locked_now", true).with("journal_error", save.err()).with("state", core.state_json()));
            }
            // без пароля данные открываются, как только файл ключа снова на месте
            if !core.running.load(Ordering::SeqCst) && !found.is_empty() && locked && m.pw.is_none() && super::vault::ABSENT.load(Ordering::SeqCst) && super::vault::unlock("", &found).is_ok() {
                super::vault::ABSENT.store(false, Ordering::SeqCst);
                core.reload_after_unlock();
                return Ok(Json::obj().with("watch", true).with("present", found.as_str()).with("unlocked_now", true).with("state", core.state_json()));
            }
            Ok(Json::obj().with("watch", true).with("present", found.as_str()).with("password", m.pw.is_some()))
        }
        "vault_unlock" => {
            let pw = p.get("password").str_or("");
            if !pw.is_empty() {
                super::vault::unlock_password(&pw, &p.get("key_file").str_or(""))?;
            } else {
                super::vault::unlock(&p.get("code").str_or(""), &p.get("key_file").str_or(""))?;
            }
            core.reload_after_unlock();
            Ok(core.state_json())
        }
        "vault_encrypt_now" => {
            let n = super::vault::migrate(&core.data_dir);
            super::journal_store::migration_backups(&core.data_dir,true)?;
            Ok(Json::obj().with("encrypted", n))
        }

        // РПД в PDF читается локально. Редактор работ и просмотр Access
        // не нужны для импорта компетенций.
        #[cfg(feature = "journal-only")]
        "doc_view" => {
            let path = p.get("path").str_or("");
            if super::core::ext_of(&path) != "pdf" { return Err(super::edition::NEED_FULL.into()); }
            let bytes = super::vault::read_document(&path).map_err(|e| e.to_string())?;
            if !bytes.starts_with(b"%PDF-") { super::diagnostics::parser_error(); return Err("Неверный формат PDF.".into()); }
            Ok(Json::obj().with("kind", "pdf").with("b64", b64(&bytes))
                .with("name", super::core::file_name(&path)).with("path", path).with("editable", false))
        }
        #[cfg(not(feature = "journal-only"))]
        ipc::OfficeCmd::NAME => ipc::OfficeCmd::call(p, |request| super::office_reference::dispatch(core,request)),
        #[cfg(not(feature = "journal-only"))]
        "ppt_native_slide" => super::ppt_native::dispatch(core, p),
        #[cfg(not(feature = "journal-only"))]
        "doc_view" => {
            // документ для просмотра и правки в приложении
            let path = p.get("path").str_or("");
            let bytes = super::vault::read_document(&path).map_err(|e| format!("Не удалось открыть «{}»: {}", super::core::file_name(&path), e))?;
            let kind = super::docview::kind_of(&path);
            if kind == "access" && !p.get("access_object").is_null() {
                return super::access::object_layout(&bytes, p.get("access_object"));
            }
            let mut m = if kind == "access" { super::access::preview(core, &super::core::ext_of(&path), &bytes) } else { super::parser_worker::preview(&path, &bytes).inspect_err(|_| super::diagnostics::parser_error())? };
            let ro = std::fs::metadata(&path).map(|m| m.permissions().readonly()).unwrap_or(true);
            m.set("name", super::core::file_name(&path));
            m.set("path", path.as_str());
            m.set("size", bytes.len());
            if (super::core::ext_of(&path) == "pptx" && bytes.len() <= super::ppt_native::SOURCE_LIMIT) || (matches!(super::core::ext_of(&path).as_str(),"doc"|"xls"|"ppt"|"docx"|"xlsx") && bytes.len()<=32<<20) {
                m.set("source_revision", super::operations::digest(&bytes));
            }
            m.set("editable", matches!(kind, "docx" | "xlsx" | "pptx" | "pdf" | "csv" | "code" | "html") && !ro);
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            m.set("work", ws.works.iter().any(|w| w.contains_path(&path)));
            m.set("task", ws.tasks.iter().any(|t| t.path == path));
            Ok(m)
        }
        #[cfg(not(feature = "journal-only"))]
        "doc_save" => {
            // правки из окна просмотра → файл (или «Сохранить как»); исходник — в резервную копию
            let path = p.get("path").str_or("");
            let out = p.get("out").str_or("");
            let bytes = super::vault::read_document(&path).map_err(|e| e.to_string())?;
            if matches!(super::docview::kind_of(&path), "ods" | "odp" | "rtf") { return Err("Этот файл открыт только для просмотра".into()); }
            if super::docview::kind_of(&path) == "drawio" { return Err("Схема открыта только для просмотра".into()); }
            if super::docview::kind_of(&path) == "notebook" { return Err("IPYNB открыт только для просмотра".into()); }
            if super::legacy::is_legacy(&path) { return Err("Старый формат Office открыт только для просмотра".into()); }
            // PDF правится в интерфейсе (pdf-lib) и приходит готовым файлом
            let given = p.get("b64").str_or("");
            let new = if !given.is_empty() {
                let b = b64_decode(&given);
                if b.len() < 8 || &b[..5] != b"%PDF-" {
                    return Err("Файл после правки повреждён — сохранение отменено".into());
                }
                b
            } else {
                super::parser_worker::save_edits(&path, &bytes, p.get("edits"))?
            };
            if !out.is_empty() {
                if core.ws.lock().unwrap_or_else(|e| e.into_inner()).works.iter().any(|w| w.contains_path(&out)) {
                    return Err("Это файл загруженной работы. Выберите новое имя копии или сохраните оригинал с подтверждением.".into());
                }
                std::fs::write(&out, &new).map_err(|e| format!("Не удалось сохранить «{}»: {}", super::core::file_name(&out), e))?;
                return Ok(Json::obj().with("path", out.as_str()).with("refreshed", 0));
            }
            let dir = core.data_dir.join("backups").join("docs");
            let _ = std::fs::create_dir_all(&dir);
            let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            let backup = dir.join(format!("{}_{}", time.as_nanos(), super::core::file_name(&path)));
            super::vault::write(&backup, &bytes).map_err(|e| e.to_string())?;
            write_like(&path, &new).map_err(|e| format!("Не удалось записать «{}»: {}. Файл открыт в другой программе? Закройте его или сохраните копию.", super::core::file_name(&path), e))?;
            let n = core.refresh_file(&path);
            core.log(&format!("Документ изменён в приложении: {}", super::core::file_name(&path)));
            Ok(Json::obj().with("path", path.as_str()).with("backup", backup.to_string_lossy().to_string()).with("refreshed", n))
        }
        #[cfg(not(feature = "journal-only"))]
        "doc_restore" => {
            let path = p.get("path").str_or("");
            let backup = p.get("backup").str_or("");
            let b = super::vault::read_document(&backup).map_err(|e| e.to_string())?;
            write_like(&path, &b).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&backup);
            core.refresh_file(&path);
            Ok(Json::obj().with("ok", true))
        }
        ipc::OpenCmd::NAME => ipc::OpenCmd::call(p, |args| {
            let path = args.path;
            let select = args.select.unwrap_or(false);
            // Shell associations can execute scripts or compile documents. Keep source review passive.
            // Revealing the containing folder is a separate, non-executing action.
            if !select && super::source::passive_review_source(&super::core::ext_of(&path)) && !std::path::Path::new(&path).is_dir() {
                return Err("Исходник можно просмотреть в приложении или показать в папке; запуск внешней программы отключён.".into());
            }
            if !cfg!(windows) { return Err("Для открытия файла во внешней программе нужен настольный Evalvium для Windows.".into()); }
            // зашифрованный файл (из папки данных) открывается расшифрованной копией
            let real = if select { path.clone() } else { super::vault::plain_path(&path)? };
            open_in_os(&real, select)?;
            Ok(ipc::Opened{ok:true,copy:real != path})
        }),

        _ if !super::edition::FULL => Err(super::edition::NEED_FULL.into()),
        _ => Err(format!("неизвестная команда: {}", method)),
    }
}

/// Записать файл так же, как он лежал: зашифрованный (папка данных) — зашифрованным,
/// обычный (работа студента в своей папке) — как есть.
fn write_like(path: &str, data: &[u8]) -> std::io::Result<()> {
    use std::io::Read;
    let sealed = match std::fs::File::open(path) {
        Ok(file) => {
            let mut prefix = Vec::new();
            file.take(4).read_to_end(&mut prefix)?;
            super::vault::is_sealed(&prefix)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    if sealed {
        super::vault::write(path, data)
    } else {
        std::fs::write(path, data)
    }
}

#[cfg(not(feature = "checking-only"))]
#[path = "journal_layout.rs"]
mod layout;

#[cfg(not(feature = "checking-only"))]
#[path = "api_journal_sheets.rs"]
mod sheets;
#[cfg(not(feature = "checking-only"))]
use sheets::{attendance_sheets, final_grade, final_thr, grade_fill, joined_sheet, journal_average, journal_sheet, semester_short, semester_summary, JSheet};

#[cfg(not(feature = "journal-only"))]
fn request_provider(core: &Core, provider: &Json) -> Provider {
    let settings = core.settings();
    Provider::from_json(&settings::provider_with_saved_key(provider, settings.get("providers").as_arr()))
}

/// Код пакета переноса: введённый, из файла ключа или ключ этих данных (тот же компьютер).
fn pack_code(core: &Core, p: &Json) -> Result<String, String> {
    let kf = p.get("key_file").str_or("");
    if !kf.is_empty() {
        return super::vault::code_from_file(&kf);
    }
    let c = p.get("code").str_or("");
    if !c.trim().is_empty() {
        return Ok(c);
    }
    Ok(super::vault::recovery_code_in(&core.data_dir).unwrap_or_default())
}

pub fn open_in_os(path: &str, select: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::{os::windows::process::CommandExt, path::Path};
        let norm = path.replace('/', "\\");
        if norm.is_empty() || norm.contains(['"', '\0']) {
            return Err("Некорректное имя файла".into());
        }
        let norm = if let Some(unc) = norm.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            norm.strip_prefix(r"\\?\").unwrap_or(&norm).to_string()
        };
        let p = Path::new(&norm);
        if select {
            // Выделить файл; длинный или перемещённый путь — открыть ближайшую доступную папку.
            let mut explorer = std::process::Command::new("explorer.exe");
            if p.exists() && norm.chars().count() < 250 {
                explorer.raw_arg(format!("/select,\"{norm}\""));
            } else {
                let parent = p.ancestors().skip(1).find(|d| d.is_dir())
                    .ok_or("Не найдена папка сохранённого файла")?;
                explorer.arg(parent);
            }
            explorer.spawn().map_err(|e| format!("Не удалось открыть Проводник: {e}"))?;
        } else {
            // ShellExecuteW получает имя файла отдельной UTF-16 строкой: без cmd и его подстановок.
            #[link(name = "shell32")]
            extern "system" {
                fn ShellExecuteW(hwnd: isize, operation: *const u16, file: *const u16, parameters: *const u16, dir: *const u16, show: i32) -> isize;
            }
            let file: Vec<u16> = norm.encode_utf16().chain(Some(0)).collect();
            let null = std::ptr::null();
            // Все указатели действительны до возврата функции. SW_SHOWNORMAL = 1.
            let result = unsafe { ShellExecuteW(0, null, file.as_ptr(), null, null, 1) };
            if result <= 32 {
                return Err(match result {
                    2 | 3 => "Файл или папка больше не найдены".into(),
                    5 => "Недостаточно прав для открытия файла".into(),
                    31 => "В Windows не выбрана программа для этого формата".into(),
                    n => format!("Не удалось открыть файл (код Windows: {n})"),
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (path, select);
        Err("Для открытия внешней программы нужен настольный Evalvium для Windows.".into())
    }
    #[cfg(windows)]
    Ok(())
}

/// base64 → байты (допускается префикс «data:…;base64,»).
pub fn b64_decode(s: &str) -> Vec<u8> {
    let s = match s.find(";base64,") {
        Some(i) => &s[i + 8..],
        None => s,
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    out
}

pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(not(feature = "journal-only"))]
fn ctx_info_json(core: &Arc<Core>, prov: &Provider) -> Json {
    Json::Arr(
        grader::lmstudio_models_info(core, &prov.base_url)
            .into_iter()
            .map(|(id, loaded, max, is_loaded)| Json::obj().with("id", id).with("loaded_ctx", loaded).with("max_ctx", max).with("loaded", is_loaded))
            .collect(),
    )
}

/// Сохранить шрифт в папку данных/fonts (имя без пути, без повторов).
fn save_font(core: &Core, name: &str, data: &[u8]) -> Result<String, String> {
    let ext = super::core::ext_of(name);
    if !["ttf", "otf", "woff", "woff2"].contains(&ext.as_str()) || data.len() > 25_000_000 {
        return Err("Нужен файл шрифта: .ttf, .otf, .woff или .woff2 до 25 МБ".into());
    }
    let dir = core.data_dir.join("fonts");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let mut file = clean.clone();
    let mut k = 2;
    while dir.join(&file).exists() && std::fs::read(dir.join(&file)).map(|b| b != data).unwrap_or(true) {
        file = format!("{}_{}.{}", std::path::Path::new(&clean).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), k, ext);
        k += 1;
    }
    std::fs::write(dir.join(&file), data).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Настроенное подключение к Moodle: (клиент веб-служб, id пользователя).
#[cfg(not(feature = "journal-only"))]
fn moodle_ws_of(core: &Arc<Core>) -> Result<(super::moodle_ws::Ws, i64), String> {
    let c = core.settings().get("moodle_ws").clone();
    let ws = super::moodle_ws::Ws::new(&c.get("url").str_or(""), &c.get("token").str_or(""));
    if ws.token.is_empty() {
        return Err("Moodle не подключён: Настройки → «Moodle напрямую»".into());
    }
    Ok((ws, c.get("userid").f64_or(0.0) as i64))
}

#[cfg(test)]
mod semester_tests {
    use super::*;
    use super::super::http::StdHttp;
    use std::{fs, path::Path};

    fn file(dir: &Path, name: &str, content: &str) -> String {
        fs::create_dir_all(dir).unwrap();
        let file = dir.join(name);
        fs::write(&file, content).unwrap();
        file.to_string_lossy().into_owned()
    }

    #[test]
    fn same_number_and_filenames_keep_separate_references_grades_and_exports() {
        let dir = std::env::temp_dir().join(format!("pv-semesters-{}-{}", std::process::id(), super::super::core::now_s()));
        let open = || Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let core = open();
        let terms = ["1 семестр 2026/27", "2 семестр 2026/27"];
        let keys = ["РешениеБарс", "РешениеИрбис"];
        let mut sets = Vec::new();
        let mut works = Vec::new();
        for (i, term) in terms.iter().enumerate() {
            let folder = dir.join(i.to_string());
            let task = file(&folder, "ПР3.txt", "Вариант 1\nОпишите метод контрольного расчёта.");
            let key = file(&folder, "ПР3_ответы.txt", &format!("Вариант 1\n{}", keys[i]));
            let params = Json::obj().with("semester", *term);
            let state = handle(&core, "add_paths", &params.clone().with("kind", "tasks").with("paths", vec![task, key.clone()])).unwrap();
            let set = state.get("sets").as_arr().iter().find(|s| s.get("semester").as_str() == Some(*term)).unwrap();
            let sid = set.get("id").str_or("");
            handle(&core, "set_subject", &Json::obj().with("set", sid.clone()).with("subject", "Базы данных")).unwrap();
            sets.push(sid);
            let work = file(&folder, "ПР3 Лесовиков.txt", "Вариант 1\nМой пример контрольного расчёта с пояснением.");
            let state = handle(&core, "add_paths", &params.with("kind", "works").with("group", "Т-1").with("paths", vec![work])).unwrap();
            let id = state.get("added_ids").str_list().remove(0);
            let pick = Json::obj().with("id", id.clone());
            let doc = handle(&core, "work_task", &pick).unwrap();
            assert_eq!(doc.get("key_files").as_arr().len(), 1);
            assert_eq!(doc.get("key_files").idx(0).get("path").as_str(), Some(key.as_str()));
            assert!(doc.to_string().contains(keys[i]));
            handle(&core, "set_override", &pick.with("grade", 4 + i as i32)).unwrap();
            works.push(id);
        }
        assert_ne!(sets[0], sets[1]);
        core.compute_plagiarism();
        assert!(core.ws.lock().unwrap().plag.is_empty());
        let first = Json::obj().with("id", works[0].clone());
        assert!(handle(&core, "set_work_assignment", &first.clone().with("code", sets[1].clone())).is_err());
        assert!(handle(&core, "set_work_assignment", &first.clone().with("semester", "несуществующий")).is_err());
        assert!(handle(&core, "set_work_assignment", &first.with("semester", terms[1])).is_err());
        assert!(handle(&core, "set_task_semester", &Json::obj().with("set", sets[0].clone()).with("semester", terms[1])).is_err());
        for (i, term) in terms.iter().enumerate() {
            let scope = format!("__semester:{term}");
            let report = handle(&core, "report_preview", &Json::obj().with("set", scope.clone())).unwrap();
            assert_eq!(report.get("rows").as_arr().len(), 1);
            assert!(report.get("rows").idx(0).get("file").str_or("").contains(*term));
            assert_eq!(core.journal_add_scoped("", &scope).unwrap(), 1);
            assert_eq!(core.journal.lock().unwrap().entries.len(), i + 1);
        }
        drop(core);
        let core = open();
        assert_eq!(core.ws.lock().unwrap().sets.len(), 2);
        // Временные id работ выдаются заново, сессия хранит путь.
        let works = terms.map(|term| core.ws.lock().unwrap().works.iter().find(|w| w.semester == term).unwrap().id.clone());
        for (i, term) in terms.iter().enumerate() {
            let pick = Json::obj().with("id", works[i].clone());
            let doc = handle(&core, "work_task", &pick).unwrap();
            assert_eq!(doc.get("semester").as_str(), Some(*term));
            assert!(doc.to_string().contains(keys[i]));
            assert!(!doc.to_string().contains(keys[1-i]));
            let prompt = handle(&core, "prompt_preview", &pick).unwrap().get("user").str_or("");
            assert!(prompt.contains(keys[i]) && !prompt.contains(keys[1-i]), "{prompt}");
            let params = Json::obj().with("group", "Т-1").with("f_semester", *term).with("f_subject", "Базы данных");
            let view = handle(&core, "journal", &params).unwrap();
            let group = view.get("groups").idx(0);
            let codes = group.get("codes").str_list();
            assert_eq!(codes.len(), 1);
            assert!(codes[0].contains(*term));
            let student = group.get("students").idx(0);
            assert_eq!(student.get("cells").get(&codes[0]).get("grade").as_f64(), Some(4.0 + i as f64));
            for fmt in ["xlsx", "docx"] {
                let export = handle(&core, "journal_preview", &params.clone().with("format", fmt)).unwrap().to_string();
                assert!(export.contains(*term) && !export.contains(terms[1-i]), "{export}");
            }
        }
        let change = Json::obj().with("ids", vec![works[1].clone()]).with("group", "Т-2");
        handle(&core, "set_work_group", &change).unwrap();
        let j = core.journal.lock().unwrap();
        assert!(j.entries.iter().any(|e| e.group == "Т-1" && j.topic(&e.group, &e.code).semester == terms[0]));
        assert!(j.entries.iter().any(|e| e.group == "Т-2" && j.topic(&e.group, &e.code).semester == terms[1]));
        drop(j);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reusable_assignment_keeps_grades_deadlines_and_rechecks_in_their_academic_years() {
        let temp = tempfile::tempdir().unwrap();
        let open = || Core::new(temp.path().to_owned(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let core = open();
        let term = "1 семестр";
        let params = Json::obj().with("semester", term);
        let task = file(temp.path(), "ПР1.txt", "Вариант 1\nВычислите сумму.");
        let state = handle(&core, "add_paths", &params.clone().with("kind", "tasks").with("paths", vec![task])).unwrap();
        let sid = state.get("sets").idx(0).get("id").str_or("");
        let years = ["2025", "2026"];
        let periods = ["1 семестр 2025/26", "1 семестр 2026/27"];
        let timestamp = |year: &str, day| super::super::journal::parse_local(&format!("{year}-11-{day:02}T12:00")).unwrap() as u64;
        for (i, year) in years.iter().enumerate() {
            let path = file(&temp.path().join(year), "ПР1 Луговиков.txt", &format!("Вариант 1\nМой ответ: {i}."));
            let state = handle(&core, "add_paths", &params.clone().with("kind", "works").with("group", "Т-1")
                .with("code", sid.clone()).with("paths", vec![path])).unwrap();
            let id = state.get("added_ids").str_list().remove(0);
            {
                let mut ws = core.ws.lock().unwrap();
                let w = ws.works.iter_mut().find(|w| w.id == id).unwrap();
                // Первая работа сдана уже в следующем учебном году, но
                // относится к прежнему сроку. Вторая — обычная новая сдача.
                w.submitted = timestamp(if i == 0 { years[1] } else { year }, 14);
                w.deadline = timestamp(year, 20 + i);
            }
            handle(&core, "set_override", &Json::obj().with("id", id).with("grade", 4 + i as i32)).unwrap();
        }
        let add = || Json::obj().with("only_set", format!("__semester:{term}"));
        let result = handle(&core, "journal_add", &add()).unwrap();
        assert_eq!(result.get("recorded_semesters").str_list(), periods);
        assert_eq!(result.get("added").as_f64(), Some(2.0));
        drop(core);
        let core = open();
        assert_eq!(handle(&core, "journal_add", &add()).unwrap().get("recorded_semesters").str_list(), periods);
        {
            let ws = core.ws.lock().unwrap();
            let j = core.journal.lock().unwrap();
            assert_eq!(j.entries.len(), 2);
            assert_eq!(ws.sets.len(), 1);
            for (i, period) in periods.iter().enumerate() {
                let e = j.entries.iter().find(|e| j.topic(&e.group, &e.code).semester == *period).unwrap();
                let origin = e.origin.as_ref().unwrap();
                assert_eq!(origin.assignment_id, sid);
                assert_eq!(origin.semester, term);
                assert_eq!(e.grade, Some(4.0 + i as f64));
                let topic = j.topic(&e.group, &e.code);
                assert!(topic.deadline.starts_with(&format!("{}-11-{}", years[i], 20 + i)));
            }
        }
        let state = core.state_json();
        assert_eq!(state.get("works").as_arr().iter().map(|w| w.get("journal_semester").str_or("")).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(), periods);
        // A pre-upgrade journal may already have the source linked to an
        // explicitly undated topic. Reposting must not migrate or duplicate it.
        {
            let mut j = core.journal.lock().unwrap();
            let code = j.entries.iter().find(|e| j.topic(&e.group, &e.code).semester == periods[0]).unwrap().code.clone();
            let mut t = j.topic("Т-1", &code);
            t.semester = term.to_owned();
            j.set_topic("Т-1", &code, t);
        }
        assert_eq!(handle(&core, "journal_add", &add()).unwrap().get("recorded_semesters").str_list(), [term, periods[1]]);
        assert_eq!(core.journal.lock().unwrap().entries.len(), 2);
        // A saved dated set with the same code must not overwrite the reusable set.
        let archived = file(&temp.path().join("archive"), "ПР1.txt", "Вариант 1\nАрхивное задание.");
        let state = handle(&core, "add_paths", &Json::obj().with("kind","tasks").with("semester",periods[0]).with("paths",vec![archived])).unwrap();
        let old = state.get("sets").as_arr().iter().find(|s| s.get("semester").as_str() == Some(periods[0])).unwrap().get("id").str_or("");
        assert!(handle(&core, "set_task_semester", &Json::obj().with("set", old).with("semester",term)).is_err());
        assert_eq!(core.ws.lock().unwrap().sets.len(), 2);
        assert_eq!(core.journal.lock().unwrap().entries.len(), 2);
    }

    #[test]
    fn unassigned_legacy_set_moves_only_when_requested_and_free_check_stays_free() {
        let dir = std::env::temp_dir().join(format!("pv-legacy-term-{}-{}", std::process::id(), super::super::core::now_s()));
        let open = || Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let core = open();
        let task = file(&dir, "ПР1.txt", "Опишите метод расчёта.");
        core.add_tasks(&[task], None, "");
        let set = core.ws.lock().unwrap().sets[0].id.clone();
        let work = file(&dir, "ПР1 Лесовиков.txt", "Решение.");
        let state = handle(&core, "add_paths", &Json::obj().with("kind", "works").with("paths", vec![work]).with("code", set.clone())).unwrap();
        let id = state.get("added_ids").str_list().remove(0);
        let p = Json::obj().with("set", set.clone()).with("subject", "Базы данных");
        handle(&core, "set_subject", &p).unwrap();
        drop(core);
        let core = open();
        let pick = Json::obj().with("id", id);
        assert_eq!(handle(&core, "work_task", &pick).unwrap().get("semester").as_str(), Some(""));
        let term = "2 семестр 2026/27";
        let state = handle(&core, "set_task_semester", &p.with("semester", term)).unwrap();
        let sid = state.get("sets").idx(0).get("id").str_or("");
        assert_ne!(sid, set);
        assert_eq!(core.settings().get("set_subjects").get(&sid).as_str(), Some("Базы данных"));
        assert_eq!(handle(&core, "work_task", &pick).unwrap().get("semester").as_str(), Some(term));
        let free = file(&dir, "Иванова.txt", "Свободная тема.");
        let state = handle(&core, "add_paths", &Json::obj().with("kind", "works").with("paths", vec![free])
            .with("semester", "3 семестр").with("free_check", true)).unwrap();
        let free_id = state.get("added_ids").str_list().remove(0);
        assert!(core.free_check(&free_id));
        assert!(handle(&core, "work_task", &Json::obj().with("id", free_id.clone())).is_err());
        drop(core);
        let core = open();
        let by_name = |name| core.ws.lock().unwrap().works.iter().find(|w| w.name == name).unwrap().id.clone();
        assert!(core.free_check(&by_name("Иванова.txt")));
        let pick = Json::obj().with("id", by_name("ПР1 Лесовиков.txt"));
        assert_eq!(handle(&core, "work_task", &pick).unwrap().get("semester").as_str(), Some(term));
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod free_check_tests {
    use super::*;
    #[cfg(not(feature = "journal-only"))]
    use super::super::core::FREE_LABEL;
    use super::super::{http::StdHttp, office::XlsxFacts};

    // The journal-only binary deliberately has no MCP client.
    #[cfg(not(feature = "journal-only"))]
    #[test]
    fn free_check_without_tasks_survives_restart_and_reaches_journal() {
        let dir = std::env::temp_dir().join(format!("pv-free-grade-{}", std::process::id()));
        let open = || Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let core = open();
        let path = dir.join("Лесовиков.txt");
        std::fs::write(&path, "Площадь квадрата со стороной два метра равна четырём квадратным метрам.").unwrap();
        let add = Json::obj().with("kind", "works").with("group", "Т-1")
            .with("paths", vec![path.to_string_lossy().into_owned()]).with("free_check", true);
        let state = handle(&core, "add_paths", &add).unwrap();
        assert!(state.get("sets").as_arr().is_empty());
        let id = state.get("added_ids").str_list().remove(0);
        let select = Json::obj().with("id", id.clone()).with("free_check", true);
        let fingerprint = |c: &Core| {
            let ws = c.ws.lock().unwrap();
            c.fingerprint(&ws, &ws.works[0])
        };
        let initial = fingerprint(&core);
        let note = "Проверь единицы измерения";
        handle(&core, "set_work_assignment", &select.clone().with("free_note", note)).unwrap();
        assert_ne!(initial, fingerprint(&core));
        drop(core);
        let core = open();
        assert!(core.free_check(&id));
        let prompt = handle(&core, "prompt_preview", &select).unwrap();
        assert!(prompt.get("system").str_or("").contains("Свободная проверка"));
        let user = prompt.get("user").str_or("");
        assert!(user.contains(note) && user.contains("квадрата"));
        assert!(!user.contains("ловуш") && !user.contains("# УСЛОВИЕ"));
        core.settings.lock().unwrap().set("variant_missing_cap", 3);
        let client = McpClient::new(core.clone(), "тест");
        let verdict = client.call("submit_grade", Json::obj().with("work_id", id).with("grade", 5)
            .with("completeness", 100).with("summary", "Вычисление верно.")
            .with("tasks", vec![Json::obj().with("n","1").with("status","верно")])
            .with("ai_detected",false).with("ai_confidence",0)
            .with("errors",Json::arr()).with("ai_evidence",Json::arr())).unwrap();
        assert_eq!(verdict.get("final_grade").as_f64(), Some(5.0));
        let report = handle(&core, "report_preview", &Json::obj().with("set", "__free")).unwrap();
        assert!(report.get("rows").as_arr()[0].get("file").str_or("").contains(FREE_LABEL));
        #[cfg(not(feature = "checking-only"))]
        {
            assert_eq!(core.journal_add_scoped("", "__free").unwrap(), 1);
            assert_eq!(core.journal.lock().unwrap().entries[0].code, FREE_LABEL);
        }
        #[cfg(feature = "checking-only")]
        {
            // The grading workflow still succeeds, but this physical edition
            // must not write a grade to the unavailable group journal.
            assert_eq!(core.journal_add_scoped("", "__free").unwrap_err(), super::super::edition::NEED_FULL);
            assert!(core.journal.lock().unwrap().entries.is_empty());
            drop(client);
            drop(core);
            let reopened = open();
            let journal = reopened.journal.lock().unwrap();
            journal.ensure_readable().unwrap();
            assert!(journal.entries.is_empty());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn free_check_is_not_auto_and_keeps_quality_checks() {
        let dir = std::env::temp_dir().join(format!("pv-free-mixed-{}", std::process::id()));
        let core = Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let task = dir.join("ПР1.txt");
        std::fs::write(&task, "Вариант 1\nОпишите метод контрольного расчёта.").unwrap();
        core.add_tasks(&[task.to_string_lossy().into_owned()], None, "");
        let paths = ["ПР1 Лесовиков.txt", "ПР1 Громобоева.txt"].map(|name| {
            let file = dir.join(name);
            std::fs::write(&file, "Тестомаркер. **Пример решения** с вычислениями.").unwrap();
            file.to_string_lossy().into_owned()
        });
        core.settings.lock().unwrap().set("custom_markers", vec!["Тестомаркер".to_string()]);
        let state = handle(&core, "add_paths", &Json::obj().with("kind", "works")
            .with("paths", paths.to_vec()).with("group", "Т-1")).unwrap();
        let id = state.get("added_ids").str_list().remove(0);
        let pick = Json::obj().with("id", id.clone());
        handle(&core, "set_work_assignment", &pick.clone().with("free_check", true)).unwrap();
        {
            let mut ws = core.ws.lock().unwrap();
            assert!(!ws.plag.is_empty());
            let w = &mut ws.works[0];
            w.hidden.push("Невидимый комментарий".into());
            w.xlsx.push(("Смета.xlsx".into(), XlsxFacts { formulas: 2, places: vec!["Лист1!B2:B3".into()], ..Default::default() }));
            let w = &ws.works[0];
            assert!(core.set_for_work(&ws, w).is_none());
            assert!(core.set_for_work(&ws, &ws.works[1]).is_some());
            let scan = core.scan(&ws, w);
            assert!(scan.evidence.iter().any(|e| e.kind == "style"));
            assert!(!scan.evidence.iter().any(|e| matches!(e.kind.as_str(), "marker" | "hidden_copy")));
            assert!(scan.excel_ok.iter().any(|s| s.contains("Лист1!B2:B3")));
        }
        let preview = || handle(&core, "prompt_preview", &pick).unwrap().get("user").str_or("");
        assert!(!preview().contains("метод контрольного расчёта"));
        assert_eq!(report::rows(&core, "", "__free").0.len(), 1);
        handle(&core, "set_work_assignment", &pick.clone().with("code", "")).unwrap();
        assert!(preview().contains("метод контрольного расчёта"));
        let ws = core.ws.lock().unwrap();
        assert!(core.scan(&ws, &ws.works[0]).evidence.iter().any(|e| e.kind == "marker"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod journal_tests {
    use super::*;

    #[test]
    fn decision_reports_only_saved_journal_changes() {
        let dir = std::env::temp_dir().join(format!("pv-journal-decision-{}", std::process::id()));
        let core = Core::new(dir.clone(), Arc::new(super::super::http::StdHttp), Arc::new(|_, _| {}));
        let path = dir.join("ПР1 Лесовиков.txt");
        std::fs::write(&path, "Ответ на задание").unwrap();
        core.add_works(&[path.to_string_lossy().into_owned()], None, "Т-1");
        let id = core.ws.lock().unwrap().works[0].id.clone();
        let decision = Json::obj().with("id", id.clone()).with("decision", "keep");
        {
            let mut ws = core.ws.lock().unwrap();
            let o = ws.outcomes.get_mut(&id).unwrap();
            o.status = "done".into();
            let checked = json::parse(r#"{"grade":5,"summary":"Проверено","completeness":100,"ai_detected":false,"ai_confidence":0,"ai_evidence":[],"errors":[],"tasks":[{"n":"1","status":"верно"}]}"#).unwrap();
            o.llm = super::super::evidence::prepare("Ответ на задание", &checked, true);
        }
        let manual = handle(&core, "ai_decide", &decision).unwrap();
        assert_eq!(manual.get("journal_added").as_f64(), Some(0.0));
        core.settings.lock().unwrap().set("journal_auto", true);
        let tmp = dir.join("journal.json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let failed = handle(&core, "ai_decide", &decision).unwrap();
        assert_eq!(failed.get("journal_added").as_f64(), Some(0.0));
        assert!(!failed.get("journal_error").str_or("").is_empty());
        assert!(handle(&core, "journal_add", &Json::obj()).is_err());
        std::fs::remove_dir(tmp).unwrap();
        let retry = handle(&core, "journal_retry", &Json::obj()).unwrap();
        assert!(retry.get("journal_save_error").is_null());
        let saved = handle(&core, "ai_decide", &decision).unwrap();
        assert_eq!(saved.get("journal_added").as_f64(), Some(1.0));
        assert_eq!(super::super::journal::Journal::try_load(&dir).unwrap().entries.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
