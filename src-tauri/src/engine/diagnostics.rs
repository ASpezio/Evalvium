//! Локальные категории ошибок и обезличенный снимок состояния. В отчёт не
//! входят пути, время, устройства, содержимое файлов, тела ответов или исключения.
use super::{core::Core, json::Json, zip::ZipWriter};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static LOCAL: OnceLock<Local> = OnceLock::new();
pub(super) const CONSENT: &str = ".diagnostics-consent-v1";
pub(super) const PANIC: &str = ".diagnostics-rust-panic";
pub(super) const PARSE: &str = ".diagnostics-parser-error";

struct Local {
    dir: PathBuf,
    enabled: Mutex<bool>,
    system: Mutex<Option<Json>>,
    collecting: Mutex<()>,
}
pub(super) fn local_entry(name: &std::ffi::OsStr) -> bool {
    super::enterprise::local_entry(name)
        || name
            .to_str()
            .is_some_and(|s| matches!(s, CONSENT | PANIC | PARSE))
}

// The envelope is local state only. It is not part of the report.
fn profile_binding(dir: &Path) -> Option<[u8; 32]> {
    let path = dir.canonicalize().ok()?;
    Some(super::crypto::sha256(path.as_os_str().as_encoded_bytes()))
}
fn has_consent(dir: &Path) -> bool {
    use std::io::Read;
    let Some(binding) = profile_binding(dir) else {
        return false;
    };
    let path = dir.join(CONSENT);
    if !std::fs::symlink_metadata(&path)
        .is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= 4096)
    {
        return false;
    }
    let mut blob = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(4097).read_to_end(&mut blob))
        .is_err()
        || blob.len() > 4096
    {
        return false;
    }
    super::crypto::unprotect_key(&blob).is_some_and(|v| v.as_slice() == binding)
}
fn grant(dir: &Path) -> std::io::Result<()> {
    let binding =
        profile_binding(dir).ok_or_else(|| std::io::Error::other("Папка профиля недоступна."))?;
    let blob = super::crypto::protect_key(&binding)
        .ok_or_else(|| std::io::Error::other("Не удалось защитить локальное согласие."))?;
    // Remove an obsolete/foreign marker only after an explicit new opt-in.
    remove(dir, CONSENT)?;
    let mut f = File::create_new(dir.join(CONSENT))?;
    f.write_all(&blob)?;
    f.sync_all()
}
fn marker(dir: &Path, name: &str) -> bool {
    std::fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_file() && m.len() == 0)
}
fn touch(dir: &Path, name: &str) -> std::io::Result<()> {
    match File::create_new(dir.join(name)) {
        Ok(f) => f.sync_all(),
        Err(e) if e.kind() == ErrorKind::AlreadyExists && marker(dir, name) => Ok(()),
        Err(e) => Err(e),
    }
}
fn remove(dir: &Path, name: &str) -> std::io::Result<()> {
    match std::fs::remove_file(dir.join(name)) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
impl Local {
    fn new(dir: &Path) -> Self {
        Self {
            dir: dir.into(),
            enabled: Mutex::new(super::enterprise::diagnostics_allowed() && has_consent(dir)),
            system: Mutex::new(None),
            collecting: Mutex::new(()),
        }
    }
    fn enabled(&self) -> bool {
        *self.enabled.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn set(&self, enable: bool) -> Result<(), String> {
        let mut flag = self.enabled.lock().unwrap_or_else(|e| e.into_inner());
        if enable && !*flag {
            remove(&self.dir, PANIC)
                .and_then(|_| remove(&self.dir, PARSE))
                .and_then(|_| grant(&self.dir))
                .map_err(|e| e.to_string())?;
            *flag = true;
        } else if !enable {
            *flag = false;
            remove(&self.dir, CONSENT)
                .and_then(|_| remove(&self.dir, PANIC))
                .and_then(|_| remove(&self.dir, PARSE))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn note(&self, name: &str) {
        // Never block a panic hook on an application-held lock.
        if !super::enterprise::diagnostics_allowed() {
            return;
        }
        if let Ok(flag) = self.enabled.try_lock() {
            if *flag {
                let _ = touch(&self.dir, name);
            }
        }
    }
    fn event_names(&self) -> Vec<&'static str> {
        [(PANIC, "rust_panic"), (PARSE, "document_parser_error")]
            .into_iter()
            .filter(|(name, _)| marker(&self.dir, name))
            .map(|(_, code)| code)
            .collect()
    }
    fn status(&self) -> Json {
        let on = self.enabled();
        let pending = on && !self.event_names().is_empty();
        Json::obj().with("enabled", on).with("pending", pending)
    }
    fn preview(&self) -> Result<String, String> {
        if !self.enabled() {
            return Err("Сначала разрешите локальную диагностику.".into());
        }
        Ok(Json::obj()
            .with("schema", 2)
            .with(
                "system",
                self.system
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
            )
            .with("app_version", env!("CARGO_PKG_VERSION"))
            .with("os", std::env::consts::OS)
            .with("arch", std::env::consts::ARCH)
            .with(
                "edition",
                if cfg!(feature = "checking-only") {
                    "checking"
                } else if cfg!(feature = "journal-only") {
                    "journal"
                } else {
                    "full"
                },
            )
            .with(
                "events",
                Json::Arr(self.event_names().into_iter().map(Json::from).collect()),
            )
            .pretty())
    }
    fn save(&self, path: &Path, reviewed: &str, confirmed: bool) -> Result<(), String> {
        if !confirmed {
            return Err("Сохранение не подтверждено.".into());
        }
        let _guard = self
            .collecting
            .try_lock()
            .map_err(|_| "Дождитесь завершения диагностики.")?;
        let text = self.preview()?;
        if reviewed != text {
            return Err("Состав изменился. Откройте предпросмотр заново.".into());
        }
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_none_or(|s| !s.eq_ignore_ascii_case("zip"))
        {
            return Err("Выберите новый файл .zip.".into());
        }
        let mut archive = ZipWriter::new();
        archive.add_str("diagnostics.json", &text);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| {
                if e.kind() == ErrorKind::AlreadyExists {
                    "Файл уже существует. Выберите новое имя.".into()
                } else {
                    e.to_string()
                }
            })?;
        let result = f.write_all(&archive.finish()).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = result {
            let _ = std::fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(())
    }
}
pub fn install(dir: &Path) {
    if LOCAL.set(Local::new(dir)).is_ok() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(local) = LOCAL.get() {
                local.note(PANIC);
            }
            previous(info);
        }));
    }
}
pub(super) fn parser_error() {
    if let Some(local) = LOCAL.get() {
        local.note(PARSE);
    }
}
// Только состояние настоящих операций обновления этого запуска. Ни URL, ни версия
// внешнего ответа, ни текст ошибки не сохраняются здесь.
static UPDATE: Mutex<&'static str> = Mutex::new("not_observed");
pub(super) fn update_state() -> &'static str {
    *UPDATE.lock().unwrap_or_else(|e| e.into_inner())
}
pub(super) fn note_update(method: &str, r: &Result<Json, String>) {
    if !matches!(method, "update_check" | "update_download" | "update_apply") {
        return;
    }
    let v = r.as_ref().ok();
    if v.is_some_and(|x| x.get("skipped").bool_or(false)) {
        return;
    }
    let label = match (method, v) {
        ("update_check", Some(x)) if x.get("pending").bool_or(false) => "publication_pending",
        ("update_check", Some(x)) if x.get("closed").bool_or(false) => "repository_unavailable",
        ("update_check", Some(x)) if x.get("available").bool_or(false) => "update_available",
        ("update_check", Some(_)) => "checked",
        ("update_download", Some(_)) => "download_completed",
        ("update_apply", Some(_)) => "install_requested",
        ("update_check", None) => "check_failed",
        ("update_download", None) => "download_failed",
        ("update_apply", None) => "install_failed",
        _ => return,
    };
    *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = label;
}
pub(super) fn handle(core: &Core, method: &str, p: &Json) -> Result<Json, String> {
    let dir = core.data_dir.as_path();
    let d = LOCAL
        .get()
        .filter(|d| d.dir == dir)
        .ok_or("Локальная диагностика недоступна для этой папки.")?;
    match method {
        "diagnostic_status" => Ok(d.status()),
        "diagnostic_system" => {
            if !super::enterprise::diagnostics_allowed() {
                return Err("Диагностика отключена политикой.".into());
            }
            let probe = p.get("probe_model").bool_or(false);
            if probe && p.get("confirmed").as_bool() != Some(true) {
                return Err("Подтвердите проверку подключения.".into());
            }
            if probe {
                core.app_mode().check("list_models", &Json::obj())?;
                if !core.checking_enabled() || super::vault::is_locked_in(&core.data_dir) {
                    return Err("Проверка модели недоступна.".into());
                }
            }
            let _guard = d
                .collecting
                .try_lock()
                .map_err(|_| "Дождитесь завершения диагностики.")?;
            let result = super::diagnostic_system::collect(core, probe);
            *d.system.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
            Ok(result)
        }
        "diagnostic_set" => {
            d.set(p.get("enabled").as_bool().ok_or("Не указано согласие.")?)?;
            Ok(d.status())
        }
        "diagnostic_preview" => Ok(Json::obj().with("text", d.preview()?)),
        "diagnostic_save" => {
            d.save(
                Path::new(p.get("path").as_str().ok_or("Не указан файл.")?),
                p.get("reviewed").as_str().unwrap_or(""),
                p.get("confirmed").bool_or(false),
            )?;
            Ok(Json::obj().with("ok", true))
        }
        _ => Err("Неизвестная команда диагностики.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_snapshot_zip_requires_review_and_explicit_confirmation() {
        let temp = tempfile::tempdir().unwrap();
        let d = Local {
            dir: temp.path().into(),
            enabled: Mutex::new(true),
            system: Mutex::new(Some(
                Json::obj()
                    .with("status", "synthetic")
                    .with("numeric", 1234),
            )),
            collecting: Mutex::new(()),
        };
        let shown = d.preview().unwrap();
        let target = temp.path().join("report.zip");
        assert!(d.save(&target, &shown, false).is_err());
        *d.system.lock().unwrap() = Some(Json::obj().with("status", "changed"));
        assert!(d.save(&target, &shown, true).is_err());
        let shown = d.preview().unwrap();
        d.save(&target, &shown, true).unwrap();
        let bytes = std::fs::read(&target).unwrap();
        let z = super::super::zip::ZipArchive::open(&bytes).unwrap();
        assert_eq!(z.names(), vec!["diagnostics.json"]);
        assert_eq!(z.read("diagnostics.json").unwrap(), shown.as_bytes());
        assert!(!shown.contains(&*temp.path().to_string_lossy()));
    }
    #[test]
    fn disabled_by_default_exact_preview_zip_no_free_text() {
        let dir = std::env::temp_dir().join(format!("pz-diagnostics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = Local::new(&dir);
        d.set(false).unwrap();
        d.note(PANIC);
        d.note(PARSE);
        assert!(d.preview().is_err());
        assert!(d.event_names().is_empty());
        d.set(true).unwrap();
        d.note(PARSE);
        let old = d.preview().unwrap();
        d.note(PANIC);
        let path = dir.join("test.zip");
        let _ = std::fs::remove_file(&path);
        assert!(d.save(&path, &old, true).is_err());
        let foreign = dir.join("other-profile");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::copy(dir.join(CONSENT), foreign.join(CONSENT)).unwrap();
        assert!(
            !Local::new(&foreign).enabled(),
            "a copied grant is not consent for this profile"
        );
        let fresh = Local::new(&dir);
        let text = fresh.preview().unwrap();
        assert!(text.contains("rust_panic") && text.contains("document_parser_error"));
        assert!(!text.contains(&*dir.to_string_lossy()));
        assert!(fresh.save(&path, &text, false).is_err());
        fresh.save(&path, &text, true).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let zip = super::super::zip::ZipArchive::open(&bytes).unwrap();
        assert_eq!(zip.names(), vec!["diagnostics.json"]);
        assert_eq!(zip.read("diagnostics.json").unwrap(), text.as_bytes());
        assert!(fresh.save(&path, &text, true).is_err());
        fresh.set(false).unwrap();
        assert!(!Local::new(&dir).enabled());
        assert!(fresh.event_names().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
