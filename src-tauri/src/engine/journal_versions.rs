//! Local version history. A snapshot stores only the visible gradebook, never
//! model credentials, session files or the hidden data of another edition.
use super::{
    core::{now_s, Core},
    file_lock::HeldFileLock,
    journal::Journal,
    journal_store,
    json::{self, Json},
    vault,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
const KEEP: usize = 60;
const MAX_VERSION: u64 = 128 << 20;
const MAX_HISTORY: u64 = 512 << 20;
const HISTORY: &str = "journal-versions";
fn allowed(c: &Core) -> Result<(), String> {
    if c.app_mode() == super::app_mode::Mode::Checking {
        return Err(super::edition::NEED_FULL.into());
    }
    if vault::is_locked_in(&c.data_dir) {
        return Err("Сначала разблокируйте профиль.".into());
    }
    Ok(())
}
fn root(c: &Core) -> PathBuf {
    c.data_dir.join("backups").join(HISTORY)
}
fn safe_dir(p: &Path, create: bool) -> Result<bool, String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err("Папка истории журнала недоступна.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {
            fs::create_dir(p).map_err(|e| e.to_string())?;
            if !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
                return Err("Папка истории журнала недоступна.".into());
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
fn existing_root(c: &Core, create: bool) -> Result<Option<PathBuf>, String> {
    let b = c.data_dir.join("backups");
    if !safe_dir(&b, create)? {
        return Ok(None);
    }
    let r = root(c);
    if !safe_dir(&r, create)? {
        return Ok(None);
    }
    Ok(Some(r))
}
fn guard(c: &Core) -> Result<HeldFileLock, String> {
    let p = c.data_dir.join("journal-versions.lock");
    if fs::symlink_metadata(&p).is_ok_and(|m| !m.is_file()) {
        return Err("Блокировка истории журнала недоступна.".into());
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p)
        .map_err(|e| e.to_string())?;
    HeldFileLock::exclusive(f)
        .map_err(|e| format!("Другая операция использует историю журнала: {e}"))
}
fn id_ok(s: &str) -> bool {
    let Some(s) = s.strip_prefix("v-").and_then(|s| s.strip_suffix(".json")) else {
        return false;
    };
    let Some((a, b)) = s.split_once('-') else {
        return false;
    };
    a.len() == 20
        && a.bytes().all(|c| c.is_ascii_digit())
        && b.len() == 24
        && b.bytes().all(|c| c.is_ascii_hexdigit())
}
fn files(r: &Path) -> Vec<(PathBuf, u64)> {
    let mut list = fs::read_dir(r)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            if !id_ok(name.to_str()?) {
                return None;
            }
            let m = fs::symlink_metadata(e.path()).ok()?;
            m.is_file().then(|| (e.path(), m.len()))
        })
        .collect::<Vec<_>>();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}
fn hash(doc: &Json) -> String {
    super::operations::digest(doc.to_string().as_bytes())
}
fn code(s: &str) -> &'static str {
    match s {
        "import" => "import",
        "export" => "export",
        "migration" => "migration",
        "restore" => "restore",
        "manual" => "manual",
        _ => "bulk",
    }
}
fn read_version(p: &Path) -> Result<Json, String> {
    if !fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MAX_VERSION + 4096) {
        return Err("Копия журнала недоступна или превышает предел размера.".into());
    }
    let text = vault::read_to_string(p).map_err(|e| e.to_string())?;
    let j = json::parse(&text)?;
    if j.get("v").i64_or(0) != 1
        || j.get("id").as_str() != p.file_name().and_then(|s| s.to_str())
        || j.get("digest").str_or("") != hash(j.get("journal"))
    {
        return Err("Копия журнала не прошла проверку целостности.".into());
    }
    Journal::validate_document(j.get("journal"))?;
    Ok(j)
}
fn trim_history(r: &Path, newest: &Path) {
    // Retire only old, valid snapshots owned by this feature, after the new
    // snapshot has been verified. Other backup types and damaged files remain.
    let mut list = files(r);
    list.sort_by(|a, b| {
        (b.0 == newest)
            .cmp(&(a.0 == newest))
            .then_with(|| b.0.cmp(&a.0))
    });
    let mut bytes = 0u64;
    let mut kept = 0usize;
    for (p, n) in list {
        if p == newest || (kept < KEEP && bytes.saturating_add(n) <= MAX_HISTORY) {
            bytes = bytes.saturating_add(n);
            kept += 1;
            continue;
        }
        if read_version(&p).is_ok() {
            let _ = fs::remove_file(p);
        }
    }
}
fn capture_locked(c: &Core, reason: &str) -> Result<String, String> {
    let j = c.journal.lock().unwrap_or_else(|e| e.into_inner());
    j.ensure_readable()?;
    if let Some(e) = &j.save_error {
        return Err(format!("Сначала сохраните журнал: {e}"));
    }
    let doc = j.checked_document()?;
    drop(j);
    capture_document(c, reason, doc)
}
fn capture_document(c: &Core, reason: &str, doc: Json) -> Result<String, String> {
    let r = existing_root(c, true)?.ok_or("Папка истории журнала недоступна.")?;
    let digest = hash(&doc);
    let reason = code(reason);
    // Identical immediately preceding versions for the same action can reuse
    // a verified snapshot; different actions retain their own history entry.
    if let Some((p, _)) = files(&r).first() {
        if let Ok(last) = read_version(p) {
            if last.get("digest").as_str() == Some(digest.as_str())
                && last.get("reason").as_str() == Some(reason)
                && now_s().saturating_sub(last.get("at").i64_or(0).max(0) as u64) < 60
            {
                return Ok(last.get("id").str_or(""));
            }
        }
    }
    let id = format!(
        "v-{:020}-{}.json",
        now_s(),
        vault::hex(&super::crypto::random(12)?)
    );
    let p = r.join(&id);
    let record = Json::obj()
        .with("v", 1)
        .with("id", &id)
        .with("at", now_s())
        .with("reason", reason)
        .with("digest", digest)
        .with("journal", doc);
    let data = record.to_string();
    if data.len() as u64 > MAX_VERSION {
        return Err("Журнал слишком велик для автоматического снимка; данные не изменены.".into());
    }
    vault::write_sealed_atomic(&p, data.as_bytes())
        .map_err(|e| format!("Не удалось сохранить версию журнала: {e}"))?;
    if read_version(&p)? != record {
        return Err("Копия журнала не прошла проверку целостности.".into());
    }
    trim_history(&r, &p);
    Ok(id)
}
pub(super) fn capture(c: &Core, reason: &str) -> Result<(), String> {
    if c.preview_only || c.app_mode() == super::app_mode::Mode::Checking {
        return Ok(());
    }
    allowed(c)?;
    let _g = guard(c)?;
    capture_locked(c, reason).map(|_| ())
}
// Migration recovery deliberately has an unreadable live journal until the
// physical JSON and SQLite documents have been compared. Hold the history
// lock before the storage lock (the same order as version restore), but
// snapshot only the verified document supplied by journal_store::switch.
pub(super) struct MigrationCapture<'a> {
    core: &'a Core,
    _guard: HeldFileLock,
}
impl<'a> MigrationCapture<'a> {
    pub(super) fn begin(core: &'a Core) -> Result<Self, String> {
        allowed(core)?;
        Ok(Self {
            core,
            _guard: guard(core)?,
        })
    }
    pub(super) fn capture(&self, verified: &Json) -> Result<(), String> {
        capture_document(self.core, "migration", verified.clone()).map(|_| ())
    }
}
// Determine only actual operations. Previews never write a backup.
pub(super) fn before(c: &Core, method: &str, p: &Json) -> Result<(), String> {
    let reason = match method {
        "journal_import_xlsx" | "moodle_ws_dates" | "moodle_ics_dates"
            if !p.get("dry").bool_or(true) =>
        {
            "import"
        }
        "import_all" if super::transfer::Parts::user_selection(p.get("parts")).journal => "import",
        "moodle_import_grades" | "moodle_ws_grades" => "import",
        "journal_teacher_export" if p.get("action").as_str() == Some("write") => "export",
        "export_all" if super::transfer::Parts::user_selection(p.get("parts")).journal => "export",
        "journal_export"
        | "journal_student_report"
        | "stats_export"
        | "learning_export"
        | "moodle_export_gradebook" => "export",
        "journal_clear"
        | "journal_topics_clear"
        | "journal_topics_move"
        | "journal_semesters"
        | "journal_semester_periods"
        | "journal_calcs"
        | "journal_assign_subject"
        | "journal_fill"
        | "journal_roster"
        | "journal_variants"
        | "journal_lessons_add"
        | "journal_attendance_clear"
        | "group_delete"
        | "schedule_apply"
        | "journal_add" => "bulk",
        _ => return Ok(()),
    };
    capture(c, reason)
}
fn date_ok(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}
fn daily(c: &Core, id: &str) -> Result<Json, String> {
    if !date_ok(id) {
        return Err("Неверное имя резервной копии.".into());
    }
    let b = c.data_dir.join("backups");
    if !safe_dir(&b, false)? {
        return Err("Резервная копия не найдена.".into());
    }
    let dir = b.join(id);
    if !safe_dir(&dir, false)? {
        return Err("Резервная копия не найдена.".into());
    }
    let path = dir.join("journal.json");
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_VERSION + 4096) {
        return Err("Журнал в копии недоступен.".into());
    }
    let text = vault::read_to_string(path).map_err(|e| e.to_string())?;
    let doc = Journal::parse_document(&text)?;
    Ok(Json::obj()
        .with("id", id)
        .with("reason", "daily")
        .with("digest", hash(&doc))
        .with("journal", doc))
}
fn selected(c: &Core, id: &str) -> Result<Json, String> {
    if date_ok(id) {
        return daily(c, id);
    }
    if !id_ok(id) {
        return Err("Неверное имя версии журнала.".into());
    }
    let r = existing_root(c, false)?.ok_or("Версия журнала не найдена.")?;
    read_version(&r.join(id))
}
fn counts(doc: &Json) -> Json {
    Json::obj()
        .with("grades", doc.get("entries").as_arr().len())
        .with("groups", doc.get("rosters").as_obj().len())
        .with(
            "students",
            doc.get("rosters")
                .as_obj()
                .iter()
                .map(|(_, v)| v.as_arr().len())
                .sum::<usize>(),
        )
}
fn card(record: &Json) -> Json {
    let mut row = counts(record.get("journal"));
    for k in ["id", "at", "reason", "digest"] {
        row.set(k, record.get(k).clone());
    }
    row
}
fn current(c: &Core) -> Result<(String, bool), String> {
    let j = c.journal.lock().unwrap_or_else(|e| e.into_inner());
    if j.read_error.is_some() {
        drop(j);
        return Ok((journal_store::recovery_token(&c.data_dir)?, true));
    }
    if let Some(e) = &j.save_error {
        return Err(format!("Сначала сохраните журнал: {e}"));
    }
    Ok((hash(&j.checked_document()?), false))
}
pub(super) fn handle(c: &Core, method: &str, p: &Json) -> Result<Json, String> {
    allowed(c)?;
    let _g = guard(c)?;
    match method {
        "version_history_list" => {
            let mut rows = Vec::new();
            if let Some(r) = existing_root(c, false)? {
                for (path, _) in files(&r).into_iter().take(KEEP) {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    rows.push(match read_version(&path) {
                        Ok(v) => card(&v),
                        Err(_) => Json::obj().with("id", name.as_ref()).with("error", true),
                    });
                }
            }
            for v in c.backups().as_arr() {
                let id = v.get("name").str_or("");
                if let Ok(record) = daily(c, &id) {
                    rows.push(card(&record));
                }
            }
            Ok(Json::obj().with("list", rows))
        }
        "version_history_create" => Ok(Json::obj().with("id", capture_locked(c, "manual")?)),
        "version_history_preview" => {
            let id = p.get("id").str_or("");
            let record = selected(c, &id)?;
            let (token, damaged) = current(c)?;
            Ok(card(&record)
                .with("current_token", token)
                .with("damaged", damaged))
        }
        "version_history_restore" => {
            if !p.get("confirmed").bool_or(false) {
                return Err("Подтвердите восстановление версии журнала.".into());
            }
            let record = selected(c, &p.get("id").str_or(""))?;
            let (token, damaged) = current(c)?;
            if p.get("digest").as_str() != record.get("digest").as_str()
                || p.get("current_token").as_str() != Some(token.as_str())
            {
                return Err("Журнал или копия изменились. Откройте предпросмотр заново.".into());
            }
            let doc = record.get("journal");
            if damaged {
                journal_store::recover_from_snapshot(&c.data_dir, doc, &token)?;
                *c.journal.lock().unwrap_or_else(|e| e.into_inner()) = Journal::load(&c.data_dir);
                c.journal
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .ensure_readable()?;
            } else {
                capture_locked(c, "restore")?;
                c.replace_journal_document_current(doc)?;
            }
            Ok(c.state_json())
        }
        _ => Err("Неизвестная команда истории журнала.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, sync::Arc};
    fn open(p: &Path) -> Arc<Core> {
        Core::new(
            p.to_path_buf(),
            Arc::new(super::super::http::StdHttp),
            Arc::new(|_, _| {}),
        )
    }
    fn call(c: &Arc<Core>, m: &str, p: Json) -> Result<Json, String> {
        json::parse(&super::super::api::dispatch(c, m, &p.to_string())?)
    }
    fn grade(c: &Arc<Core>, n: i64) {
        call(
            c,
            "journal_set",
            Json::obj()
                .with("group", "Test G")
                .with("student", "Synthetic A")
                .with("code", "Task")
                .with("grade", n),
        )
        .unwrap();
    }
    fn value(c: &Arc<Core>) -> f64 {
        c.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .checked_document()
            .unwrap()
            .get("entries")
            .idx(0)
            .get("grade")
            .as_f64()
            .unwrap()
    }
    fn snapshot(c: &Arc<Core>) -> String {
        call(c, "version_history_create", Json::obj())
            .unwrap()
            .get("id")
            .str_or("")
    }
    fn preview(c: &Arc<Core>, id: &str) -> Json {
        call(c, "version_history_preview", Json::obj().with("id", id)).unwrap()
    }
    fn restore(c: &Arc<Core>, id: &str, v: &Json, confirmed: bool) -> Result<Json, String> {
        call(
            c,
            "version_history_restore",
            Json::obj()
                .with("id", id)
                .with("confirmed", confirmed)
                .with("current_token", v.get("current_token").clone())
                .with("digest", v.get("digest").clone()),
        )
    }
    #[test]
    fn pre_export_versions_restore_only_gradebook_and_fence() {
        let d = tempfile::tempdir().unwrap();
        let c = open(d.path());
        grade(&c, 3);
        let id = snapshot(&c);
        let v = preview(&c, &id);
        assert!(restore(&c, &id, &v, false).is_err());
        grade(&c, 4);
        assert!(restore(&c, &id, &v, true).is_err());
        assert_eq!(value(&c), 4.);
        let export = d.path().join("test-gradebook.xlsx");
        call(
            &c,
            "journal_export",
            Json::obj()
                .with("path", export.to_string_lossy().as_ref())
                .with("group", "Test G")
                .with("format", "xlsx"),
        )
        .unwrap();
        let list = call(&c, "version_history_list", Json::obj()).unwrap();
        assert!(list
            .get("list")
            .as_arr()
            .iter()
            .any(|r| r.get("reason").as_str() == Some("export")));
        let st = fs::read(d.path().join("session.json")).unwrap_or_default();
        restore(&c, &id, &preview(&c, &id), true).unwrap();
        assert_eq!(value(&c), 3.);
        assert_eq!(
            fs::read(d.path().join("session.json")).unwrap_or_default(),
            st
        );
        assert!(call(&c, "version_history_list", Json::obj())
            .unwrap()
            .get("list")
            .as_arr()
            .iter()
            .any(|r| r.get("reason").as_str() == Some("restore")));
    }
    #[test]
    fn corrupt_json_recovery_preserves_original_and_record() {
        let d = tempfile::tempdir().unwrap();
        let c = open(d.path());
        grade(&c, 4);
        let id = snapshot(&c);
        drop(c);
        let bad = b"{invalid synthetic data";
        fs::write(d.path().join("journal.json"), bad).unwrap();
        let c = open(d.path());
        assert!(c.journal.lock().unwrap().read_error.is_some());
        let v = preview(&c, &id);
        assert!(v.get("damaged").bool_or(false));
        restore(&c, &id, &v, true).unwrap();
        assert_eq!(value(&c), 4.);
        let q = fs::read_dir(d.path().join("backups"))
            .unwrap()
            .flatten()
            .find(|p| {
                p.file_name()
                    .to_string_lossy()
                    .starts_with("journal-recovery-")
            })
            .unwrap()
            .path();
        assert_eq!(fs::read(q.join("journal.json")).unwrap(), bad);
    }
    #[test]
    fn corrupt_sqlite_recovery_rebuilds_staged_database_and_keeps_raw_bytes() {
        let d = tempfile::tempdir().unwrap();
        let c = open(d.path());
        grade(&c, 5);
        let id = snapshot(&c);
        call(
            &c,
            "journal_storage_switch",
            Json::obj().with("target", "sqlite").with("confirmed", true),
        )
        .unwrap();
        assert!(journal_store::active(d.path()).unwrap());
        drop(c);
        let db = d.path().join("journal-storage.sqlite3");
        let junk = b"corrupted synthetic SQLite";
        fs::write(&db, junk).unwrap();
        let c = open(d.path());
        assert!(c.journal.lock().unwrap().read_error.is_some());
        let v = preview(&c, &id);
        assert!(v.get("damaged").bool_or(false));
        restore(&c, &id, &v, true).unwrap();
        assert!(journal_store::active(d.path()).unwrap());
        assert_eq!(value(&c), 5.);
        let q = fs::read_dir(d.path().join("backups"))
            .unwrap()
            .flatten()
            .find(|p| {
                p.file_name()
                    .to_string_lossy()
                    .starts_with("journal-recovery-")
            })
            .unwrap()
            .path();
        assert_eq!(fs::read(q.join("journal-storage.sqlite3")).unwrap(), junk);
    }
}
