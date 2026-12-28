//! Optional machine policy, a new explicitly isolated portable root, and a
//! bounded local administrative event log. Never read or log request content.
use super::{
    file_lock::HeldFileLock,
    json::{self, Json},
};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

const ROOT_MARKER: &str = ".portable-root-v1";
const ROOT_VERSION: &[u8] = b"proverka-portable-root:1\n";
const AUDIT_DIR: &str = "admin-audit";
static PORTABLE: OnceLock<Portable> = OnceLock::new();
static POLICY: OnceLock<Policy> = OnceLock::new();
static MSI_MANAGED: OnceLock<bool> = OnceLock::new();

pub struct Portable {
    root: PathBuf,
    _lock: HeldFileLock,
}
#[derive(Clone, Debug)]
struct Policy {
    configured: bool,
    portable: bool,
    updates: bool,
    autostart: bool,
    execution: bool,
    diagnostics: bool,
    audit: bool,
    max_bytes: u64,
    files: usize,
    clear: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            configured: false,
            portable: true,
            updates: true,
            autostart: true,
            execution: true,
            diagnostics: true,
            audit: false,
            max_bytes: 256 * 1024,
            files: 4,
            clear: false,
        }
    }
}
const INVALID: &str = "Некорректная административная политика. Обратитесь к администратору.";
const BLOCKED: &str = "Операция запрещена административной политикой или переносным режимом.";
fn boolean(doc: &Json, key: &str, default: bool) -> Result<bool, String> {
    match doc.get(key) {
        Json::Null => Ok(default),
        Json::Bool(v) => Ok(*v),
        _ => Err(INVALID.into()),
    }
}
impl Policy {
    fn parse(s: &str) -> Result<Self, String> {
        let doc = json::parse(s).map_err(|_| INVALID)?;
        if doc.as_obj().iter().any(|(_, v)| v.is_null()) {
            return Err(INVALID.into());
        }
        if !matches!(doc, Json::Obj(_))
            || doc.get("schema").as_f64() != Some(1.0)
            || doc.as_obj().iter().any(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "schema"
                        | "allow_portable"
                        | "allow_updates"
                        | "allow_enable_autostart"
                        | "allow_subject_execution"
                        | "allow_diagnostics"
                        | "audit"
                )
            })
        {
            return Err(INVALID.into());
        }
        let a = doc.get("audit");
        if a.as_obj().iter().any(|(_, v)| v.is_null()) {
            return Err(INVALID.into());
        }
        if !matches!(a, Json::Null | Json::Obj(_))
            || a.as_obj().iter().any(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "enabled" | "max_bytes" | "files" | "allow_clear"
                )
            })
        {
            return Err(INVALID.into());
        }
        fn number(a: &Json, k: &str, default: u64, min: u64, max: u64) -> Result<u64, String> {
            if a.get(k).is_null() {
                return Ok(default);
            }
            let n = a.get(k).as_f64().ok_or(INVALID)?;
            if n.fract() != 0.0 || n < min as f64 || n > max as f64 {
                return Err(INVALID.into());
            }
            Ok(n as u64)
        }
        Ok(Self {
            configured: true,
            portable: boolean(&doc, "allow_portable", true)?,
            updates: boolean(&doc, "allow_updates", true)?,
            autostart: boolean(&doc, "allow_enable_autostart", true)?,
            execution: boolean(&doc, "allow_subject_execution", true)?,
            diagnostics: boolean(&doc, "allow_diagnostics", true)?,
            audit: boolean(a, "enabled", false)?,
            max_bytes: number(a, "max_bytes", 256 * 1024, 4096, 2 * 1024 * 1024)?,
            files: number(a, "files", 4, 1, 8)? as usize,
            clear: boolean(a, "allow_clear", false)?,
        })
    }
}
fn policy() -> &'static Policy {
    POLICY.get_or_init(Policy::default)
}

// Read only a machine hive, on both x64 and ARM64. There is deliberately no
// HKCU/env/current-directory override. Missing policy => normal preferences.
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode."
)]
fn system_policy_at(location: &str) -> Result<Option<String>, String> {
    use std::{ffi::c_void, ptr};
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let sub = wide(location);
    let val = wide("Policy");
    let mut buffer = vec![0u16; 8192];
    let mut size = (buffer.len() * 2) as u32;
    // HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY | RRF_NOEXPAND.
    let result = unsafe {
        RegGetValueW(
            0x80000002u32 as i32 as isize,
            sub.as_ptr(),
            val.as_ptr(),
            0x10010002,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result == 2 || result == 3 {
        return Ok(None);
    }
    if result != 0 || size < 2 || size % 2 != 0 || size as usize > buffer.len() * 2 {
        return Err(INVALID.into());
    }
    let count = size as usize / 2;
    if buffer[count - 1] != 0 || buffer[..count - 1].contains(&0) {
        return Err(INVALID.into());
    }
    String::from_utf16(&buffer[..count - 1])
        .map(Some)
        .map_err(|_| INVALID.into())
}
#[cfg(unix)]
#[allow(
    dead_code,
    reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode."
)]
fn system_policy_at(location: &str) -> Result<Option<String>, String> {
    use std::os::unix::fs::MetadataExt;
    let path = Path::new(location);
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0 => (),
        _ => return Err(INVALID.into()),
    }
    for p in path.parent().unwrap().ancestors() {
        let m = fs::symlink_metadata(p).map_err(|_| INVALID)?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err(INVALID.into());
        }
    }
    read_limited(path, 16384)
        .map(Some)
        .map_err(|_| INVALID.into())
}
/// During a policy rollout, neither location may weaken restrictions set in
/// the other. Missing is not the same as a malformed policy: parse every
/// present policy, fail closed for invalid controls, preserve required audit.
fn merge_policies(legacy: Option<&str>, current: Option<&str>) -> Result<Policy, String> {
    let legacy = legacy.map(Policy::parse).transpose()?;
    let current = current.map(Policy::parse).transpose()?;
    Ok(match (legacy, current) {
        (None, None) => Policy::default(),
        (Some(p), None) | (None, Some(p)) => p,
        (Some(a), Some(b)) => Policy {
            configured: true,
            portable: a.portable && b.portable,
            updates: a.updates && b.updates,
            autostart: a.autostart && b.autostart,
            execution: a.execution && b.execution,
            diagnostics: a.diagnostics && b.diagnostics,
            audit: a.audit || b.audit,
            max_bytes: a.max_bytes.min(b.max_bytes),
            files: a.files.min(b.files),
            clear: a.clear && b.clear,
        },
    })
}

#[allow(dead_code, reason = "Only the native desktop host reads system policy")]
fn system_policy() -> Result<Policy, String> {
    #[cfg(windows)]
    let (old, new) = (
        r"SOFTWARE\Policies\Spezio\Proverka",
        r"SOFTWARE\Policies\Spezio\Evalvium",
    );
    #[cfg(target_os = "macos")]
    let (old, new) = (
        "/Library/Preferences/com.spezio.proverka.policy.json",
        "/Library/Preferences/com.spezio.evalvium.policy.json",
    );
    #[cfg(all(unix, not(target_os = "macos")))]
    let (old, new) = ("/etc/proverka/policy.json", "/etc/evalvium/policy.json");
    let a = system_policy_at(old)?;
    let b = system_policy_at(new)?;
    merge_policies(a.as_deref(), b.as_deref())
}

#[allow(
    dead_code,
    reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode."
)]
pub fn init_policy() -> Result<(), String> {
    let managed = if cfg!(windows) {
        let exe = std::env::current_exe().map_err(|_| INVALID)?;
        let marker = exe.parent().ok_or(INVALID)?.join("msi-managed.txt");
        match fs::symlink_metadata(&marker) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Ok(_) => {
                if read_limited(&marker, 128).map_err(|_| INVALID)?.trim()
                    != "proverka-managed-msi:1"
                {
                    return Err(INVALID.into());
                }
                true
            }
            Err(_) => return Err(INVALID.into()),
        }
    } else {
        false
    };
    let _ = MSI_MANAGED.set(managed);
    let candidate = system_policy()?;
    POLICY.set(candidate).map_err(|_| INVALID.into())
}
fn read_limited(path: &Path, max: u64) -> Result<String, String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !regular(&m) || m.len() > max {
        return Err("Invalid local control file".into());
    }
    let mut b = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut b))
        .map_err(|e| e.to_string())?;
    if b.len() as u64 > max {
        return Err("Control file size limit".into());
    }
    String::from_utf8(b).map_err(|_| "Invalid UTF-8".into())
}
fn regular(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    m.is_file()
}
fn directory(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    m.is_dir()
}
fn checked_dir(path: &Path) -> Result<(), String> {
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) if directory(&m)=>(),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
            _=>return Err("Папка не должна содержать ссылок, точек повторного анализа или файлов вместо каталогов.".into())
        }
    }
    Ok(())
}
fn overlap(a: &Path, b: &Path) -> bool {
    let direct_overlap = a.starts_with(b) || b.starts_with(a);
    #[cfg(windows)]
    {
        if direct_overlap {
            return true;
        }
        let p = |v: &Path| {
            v.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .trim_end_matches(['\\', '/'])
                .replace('/', "\\")
                .to_lowercase()
        };
        let a = p(a);
        let b = p(b);
        return a == b || a.starts_with(&(b.clone() + "\\")) || b.starts_with(&(a + "\\"));
    }
    #[cfg(not(windows))]
    direct_overlap
}
fn verify_tree(root: &Path) -> Result<(), String> {
    let mut pending = vec![root.to_owned()];
    let mut count = 0usize;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let p = entry.path();
            count += 1;
            if count > 250_000 {
                return Err("Слишком много объектов в portable-профиле; требуется отдельная проверка носителя.".into());
            }
            let m = fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
            if directory(&m) {
                pending.push(p);
            } else if !regular(&m) {
                return Err(
                    "В portable-профиле обнаружена ссылка или неподдерживаемый тип файла.".into(),
                );
            }
        }
    }
    Ok(())
}
fn prepare(root: &Path, excluded: &[PathBuf]) -> Result<Portable, String> {
    if !root.is_absolute()
        || root.parent().is_none()
        || root
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Для portable нужна отдельная абсолютная папка, не корень диска.".into());
    }
    #[cfg(windows)]
    if !matches!(root.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return Err("Portable поддерживает собственную папку локального диска или USB, не UNC или сетевой профиль.".into());
    }
    checked_dir(root)?;
    for x in excluded {
        let x = x.canonicalize().unwrap_or_else(|_| x.clone());
        let candidate = root.canonicalize().unwrap_or_else(|_| root.to_owned());
        if overlap(&candidate, &x) {
            return Err("Portable не должен совпадать с обычным профилем, содержать его или находиться внутри него.".into());
        }
    }
    super::vault::create_profile_directory(root).map_err(|e| e.to_string())?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let marker = root.join(ROOT_MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(_) => {
            if read_limited(&marker, 128)?.as_bytes() != ROOT_VERSION {
                return Err("Неизвестный формат portable.".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fs::read_dir(&root)
                .map_err(|e| e.to_string())?
                .next()
                .is_some()
            {
                return Err("Выберите новую пустую папку portable; существующие профили и файлы не затрагиваются.".into());
            }
            let mut f = fs::File::create_new(&marker).map_err(|e| e.to_string())?;
            f.write_all(ROOT_VERSION)
                .and_then(|_| f.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(e.to_string()),
    }
    let lock = root.join(".portable.lock");
    let file = local_file(&lock)?;
    let guard = HeldFileLock::exclusive(file).map_err(|_| {
        "Portable-профиль уже открыт или диск не поддерживает блокировку. Закройте приложение."
    })?;
    for sub in ["profile", "browser"] {
        let path = root.join(sub);
        checked_dir(&path)?;
        super::vault::create_profile_directory(&path).map_err(|e| e.to_string())?;
        // Never allow a junction/file substitution after the initial check.
        let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !directory(&m) {
            return Err("Некорректная папка portable.".into());
        }
    }
    verify_tree(&root.join("profile"))?;
    #[cfg(windows)]
    verify_tree(&root.join("browser"))?;
    Ok(Portable { root, _lock: guard })
}
fn local_file(path: &Path) -> Result<fs::File, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if regular(&m) => fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string()),
        _ => Err("Локальная служебная запись недоступна".into()),
    }
}
fn request(args: &[String], exe: &Path) -> Result<Option<PathBuf>, String> {
    let mut choice = None;
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--portable-path" {
            if choice.is_some() {
                return Err("Укажите один --portable-path".into());
            }
            let p = iter
                .next()
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or("После --portable-path укажите абсолютную папку.")?;
            choice = Some(PathBuf::from(p));
        } else if arg.starts_with("--portable-path=") {
            return Err("Используйте --portable-path <папка> отдельными аргументами.".into());
        }
    }
    if choice.is_none() {
        let parent = exe.parent().ok_or("Не найдена папка программы")?;
        // Both valid markers describe the same fixed package layout. Reject
        // malformed markers even when the other name is valid; never silently
        // run as an installed application because a legacy package was renamed.
        for name in ["evalvium-portable.json", "proverka-portable.json"] {
            let marker = parent.join(name);
            match fs::symlink_metadata(&marker) {
                Ok(_) => {
                    let doc = json::parse(&read_limited(&marker, 1024)?)?;
                    if doc.get("schema").as_f64() != Some(1.0)
                        || doc.get("directory").as_str() != Some("PortableData")
                        || doc.as_obj().len() != 2
                    {
                        return Err("Некорректный файл конфигурации portable".into());
                    }
                    choice = Some(parent.join("PortableData"));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
    if choice.is_some()
        && args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--wipe-data" | "--backup-data" | "--install-subject-runtime"
            )
        })
    {
        return Err("Команды установщика недоступны для portable. Используйте встроенное резервное копирование.".into());
    }
    Ok(choice)
}
#[allow(
    dead_code,
    reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode."
)]
pub fn init_portable(args: &[String], exe: &Path, excluded: &[PathBuf]) -> Result<(), String> {
    if let Some(root) = request(args, exe)? {
        if !cfg!(windows) {
            return Err("Новый изолированный portable-пакет предназначен для Windows; используйте штатную установку для своей ОС.".into());
        }
        if !policy().portable {
            return Err(BLOCKED.into());
        }
        PORTABLE
            .set(prepare(&root, excluded)?)
            .map_err(|_| "Portable уже открыт")?;
    }
    Ok(())
}
pub fn portable() -> bool {
    PORTABLE.get().is_some()
}
pub fn profile() -> Option<PathBuf> {
    PORTABLE.get().map(|p| p.root.join("profile"))
}
#[allow(
    dead_code,
    reason = "Only the native desktop host initializes deployment and browser isolation; the devserver must not read machine policy or start portable mode."
)]
pub fn browser() -> Option<PathBuf> {
    PORTABLE.get().map(|p| p.root.join("browser"))
}
pub fn subject_allowed() -> bool {
    policy().execution && !portable()
}
pub fn diagnostics_allowed() -> bool {
    policy().diagnostics && !portable()
}
pub fn status() -> Json {
    let p = policy();
    let msi = MSI_MANAGED.get().copied().unwrap_or(false);
    Json::obj()
        .with("managed", p.configured || msi)
        .with("msi", msi)
        .with("portable", portable())
        .with("allow_portable", p.portable)
        .with("allow_updates", p.updates && !portable() && !msi)
        .with("allow_enable_autostart", p.autostart && !portable())
        .with("allow_subject_execution", subject_allowed())
        .with("allow_diagnostics", diagnostics_allowed())
        .with("audit_enabled", p.audit)
        .with("audit_max_bytes", p.max_bytes as i64)
        .with("audit_files", p.files as i64)
        .with("audit_allow_clear", p.clear)
}
fn permitted(policy: &Policy, portable: bool, method: &str, p: &Json) -> bool {
    match method {
        "update_check" | "update_download" | "update_apply" => policy.updates && !portable,
        "autostart" if p.get("action").as_str() == Some("set") => {
            !portable && (p.get("enabled").as_bool() == Some(false) || policy.autostart)
        }
        "local_install" | "local_start" | "local_stop" | "local_pull" | "llama_install"
            if portable =>
        {
            false
        }
        "subject_install" => policy.execution && !portable,
        "subject_execution_policy" => {
            p.get("enabled").as_bool() == Some(false) || (policy.execution && !portable)
        }
        "diagnostic_set" => {
            p.get("enabled").as_bool() == Some(false) || (policy.diagnostics && !portable)
        }
        "diagnostic_preview" | "diagnostic_save" | "diagnostic_system" => {
            policy.diagnostics && !portable
        }
        "portable_enable" => policy.portable && !portable,
        "data_dir_move" | "app_restart" if portable => false,
        "vault_enable" if portable => p.get("password").as_str().is_some_and(|s| !s.is_empty()),
        "vault_mode" if portable => false,
        "vault_password" if portable => {
            !p.get("remove").bool_or(false)
                && p.get("password").as_str().is_some_and(|s| !s.is_empty())
        }
        _ => true,
    }
}
pub(super) fn authorize(dir: &Path, method: &str, p: &Json) -> Result<(), String> {
    let msi_update = MSI_MANAGED.get().copied().unwrap_or(false)
        && matches!(method, "update_check" | "update_download" | "update_apply");
    if !msi_update && permitted(policy(), portable(), method, p) {
        return Ok(());
    }
    record(dir, "policy", "denied", false);
    Err(BLOCKED.into())
}
pub(super) fn local_entry(name: &std::ffi::OsStr) -> bool {
    name == AUDIT_DIR
}
fn log_dir(dir: &Path) -> Result<PathBuf, String> {
    let d = dir.join(AUDIT_DIR);
    checked_dir(&d)?;
    super::vault::create_profile_directory(&d).map_err(|e| e.to_string())?;
    let marker = d.join(".audit-v1");
    const VERSION: &str = "proverka-admin-audit:1\n";
    match fs::symlink_metadata(&marker) {
        Ok(_) => {
            if read_limited(&marker, 128)? != VERSION {
                return Err("Unknown audit directory".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fs::read_dir(&d)
                .map_err(|e| e.to_string())?
                .next()
                .is_some()
            {
                return Err("Reserved audit directory already contains files".into());
            }
            let mut f = fs::File::create_new(marker).map_err(|e| e.to_string())?;
            f.write_all(VERSION.as_bytes())
                .and_then(|_| f.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(e.to_string()),
    }
    Ok(d)
}
fn slot(d: &Path, i: usize) -> PathBuf {
    d.join(format!("events-{i}.jsonl"))
}
fn append(dir: &Path, p: &Policy, line: &[u8]) -> Result<(), String> {
    if !p.audit {
        return Ok(());
    }
    let d = log_dir(dir)?;
    let _guard =
        HeldFileLock::exclusive(local_file(&d.join("write.lock"))?).map_err(|_| "Journal busy")?;
    // Verify every target before renaming: no links, directories or foreign files.
    for i in 0..8 {
        match fs::symlink_metadata(slot(&d, i)) {
            Ok(m) if !regular(&m) => return Err("Unavailable audit slot".into()),
            Ok(m) if m.len() > p.max_bytes => {
                fs::remove_file(slot(&d, i)).map_err(|e| e.to_string())?
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    for i in p.files..8 {
        match fs::remove_file(slot(&d, i)) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut f = local_file(&slot(&d, 0))?;
    if f.metadata().map_err(|e| e.to_string())?.len() + line.len() as u64 > p.max_bytes {
        drop(f);
        fs::remove_file(slot(&d, p.files - 1))
            .or_else(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .map_err(|e| e.to_string())?;
        for i in (0..p.files - 1).rev() {
            let from = slot(&d, i);
            if from.exists() {
                fs::rename(from, slot(&d, i + 1)).map_err(|e| e.to_string())?;
            }
        }
        f = local_file(&slot(&d, 0))?;
    }
    // A fixed schema only; no supplied path, identity, model, input or exception.
    use std::io::Seek;
    f.seek(std::io::SeekFrom::End(0))
        .and_then(|_| f.write_all(line))
        .and_then(|_| f.sync_data())
        .map_err(|e| e.to_string())
}
pub fn record(dir: &Path, category: &'static str, event: &'static str, ok: bool) {
    if !policy().audit {
        return;
    }
    let line = format!(
        "{{\"time\":{},\"category\":\"{}\",\"event\":\"{}\",\"ok\":{}}}\n",
        super::core::now_s(),
        category,
        event,
        ok
    );
    let _ = append(dir, policy(), line.as_bytes());
}
pub(super) fn note_operation(dir: &Path, method: &str, ok: bool) {
    let (category, event) = match method {
        "update_check" | "update_download" | "update_apply" => ("deployment", "update"),
        "autostart" => ("deployment", "autostart"),
        "data_dir_move" | "portable_enable" => ("storage", "profile"),
        "vault_enable" | "vault_disable" | "vault_password" | "vault_unlock" => {
            ("security", "vault")
        }
        "subject_execution_policy" | "subject_install" => ("security", "subject_runtime"),
        "diagnostic_set" | "diagnostic_save" => ("diagnostics", "local_report"),
        "add_paths" | "moodle_import" => ("intake", "import"),
        "operation_apply" => ("workspace", "change"),
        "backup_now" | "backup_restore" => ("storage", "backup"),
        "export" | "export_all" | "export_research" | "export_feedback" => ("export", "report"),
        "start_check" | "cancel_check" => ("grading", "request"),
        _ => return,
    };
    record(dir, category, event, ok);
}
fn clear_audit(dir: &Path, p: &Policy, confirmed: bool) -> Result<(), String> {
    if !p.audit || !p.clear || !confirmed {
        return Err(BLOCKED.into());
    }
    let d = log_dir(dir)?;
    let _guard =
        HeldFileLock::exclusive(local_file(&d.join("write.lock"))?).map_err(|_| "Journal busy")?;
    for i in 0..8 {
        let path = slot(&d, i);
        match fs::symlink_metadata(&path) {
            Ok(m) if regular(&m) => fs::remove_file(path).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("Unavailable audit slot".into()),
        }
    }
    Ok(())
}
pub(super) fn audit_control(dir: &Path, p: &Json) -> Result<Json, String> {
    clear_audit(dir, policy(), p.get("confirmed").as_bool() == Some(true))?;
    Ok(status())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_policy_and_precedence() {
        let p=Policy::parse(r#"{"schema":1,"allow_updates":false,"allow_subject_execution":false,"audit":{"enabled":true,"max_bytes":4096,"files":2}}"#).unwrap();
        assert!(!permitted(&p, false, "update_apply", &Json::obj()));
        assert!(!permitted(
            &p,
            false,
            "subject_execution_policy",
            &Json::obj().with("enabled", true)
        ));
        assert!(permitted(
            &p,
            false,
            "subject_execution_policy",
            &Json::obj().with("enabled", false)
        ));
        assert!(!permitted(
            &Policy::default(),
            true,
            "vault_enable",
            &Json::obj()
        ));
        assert!(permitted(
            &Policy::default(),
            true,
            "vault_enable",
            &Json::obj().with("password", "test")
        ));
        assert!(Policy::parse(r#"{"schema":1,"api_key":"secret"}"#).is_err());
        assert!(Policy::parse(r#"{"schema":1,"audit":{"files":0}}"#).is_err());
        assert!(Policy::parse(r#"{"schema":1,"allow_updates":"false"}"#).is_err());
    }
    #[test]
    fn new_policy_name_cannot_bypass_legacy_controls() {
        let old = r#"{"schema":1,"allow_updates":false,"allow_diagnostics":false,"audit":{"enabled":true,"files":3,"max_bytes":10000}}"#;
        let new = r#"{"schema":1,"allow_updates":true,"allow_portable":false,"audit":{"enabled":false,"allow_clear":true,"files":8,"max_bytes":12000}}"#;
        let p = merge_policies(Some(old), Some(new)).unwrap();
        assert!(p.configured && p.audit);
        assert!(!p.portable && !p.updates && !p.diagnostics && !p.clear);
        assert_eq!((p.files, p.max_bytes), (3, 10000));
        assert!(merge_policies(Some("bad"), Some(new)).is_err());
        assert!(merge_policies(Some(old), Some("bad")).is_err());
        assert!(merge_policies(None, Some(new)).unwrap().clear);
        assert!(!merge_policies(Some(old), None).unwrap().updates);
    }
    #[test]
    fn either_portable_marker_is_accepted_and_invalid_alias_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Evalvium.exe");
        let args = vec!["Evalvium.exe".to_owned()];
        let new = dir.path().join("evalvium-portable.json");
        let old = dir.path().join("proverka-portable.json");
        let text = br#"{"schema":1,"directory":"PortableData"}"#;
        fs::write(&new, text).unwrap();
        assert_eq!(
            request(&args, &exe).unwrap(),
            Some(dir.path().join("PortableData"))
        );
        fs::write(&old, text).unwrap();
        assert_eq!(
            request(&args, &exe).unwrap(),
            Some(dir.path().join("PortableData"))
        );
        fs::write(&old, b"bad").unwrap();
        assert!(request(&args, &exe).is_err());
        fs::write(&old, text).unwrap();
        fs::remove_file(new).unwrap();
        assert_eq!(
            request(&args, &exe).unwrap(),
            Some(dir.path().join("PortableData"))
        );
    }
    #[test]
    fn portable_does_not_touch_existing_profiles() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("installed");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("settings.json"), b"original").unwrap();
        assert!(prepare(&old, std::slice::from_ref(&old)).is_err());
        assert!(prepare(temp.path(), std::slice::from_ref(&old)).is_err());
        let root = temp.path().join("isolated");
        let p = prepare(&root, std::slice::from_ref(&old)).unwrap();
        assert!(p.root.join("profile").is_dir() && p.root.join("browser").is_dir());
        assert!(prepare(&root, std::slice::from_ref(&old)).is_err());
        drop(p);
        assert!(prepare(&root, std::slice::from_ref(&old)).is_ok());
        assert_eq!(fs::read(old.join("settings.json")).unwrap(), b"original");
    }
    #[cfg(unix)]
    #[test]
    fn portable_rejects_nested_aliases() {
        let d = tempfile::tempdir().unwrap();
        let outside = d.path().join("outside");
        fs::write(&outside, b"preserve").unwrap();
        let root = d.path().join("portable");
        let p = prepare(&root, &[]).unwrap();
        drop(p);
        std::os::unix::fs::symlink(&outside, root.join("profile/settings.json")).unwrap();
        assert!(prepare(&root, &[]).is_err());
        assert_eq!(fs::read(outside).unwrap(), b"preserve");
    }
    #[test]
    fn logs_rotate_only_fixed_slots() {
        let d = tempfile::tempdir().unwrap();
        let p =
            Policy::parse(r#"{"schema":1,"audit":{"enabled":true,"max_bytes":4096,"files":2}}"#)
                .unwrap();
        for _ in 0..300 {
            append(
                d.path(),
                &p,
                b"{\"category\":\"deployment\",\"event\":\"update\",\"ok\":true}\n",
            )
            .unwrap();
        }
        let root = d.path().join(AUDIT_DIR);
        assert!(slot(&root, 1).is_file() && !slot(&root, 2).exists());
        for i in 0..2 {
            assert!(fs::metadata(slot(&root, i)).unwrap().len() <= 4096);
        }
    }
    #[test]
    fn clear_and_tighten_retention_without_touching_unrelated_files() {
        let d = tempfile::tempdir().unwrap();
        let mut p=Policy::parse(r#"{"schema":1,"audit":{"enabled":true,"max_bytes":8192,"files":3,"allow_clear":true}}"#).unwrap();
        for _ in 0..100 {
            append(d.path(), &p, &[b'x'; 100]).unwrap();
        }
        p.max_bytes = 4096;
        append(d.path(), &p, b"{}\n").unwrap();
        let root = d.path().join(AUDIT_DIR);
        assert!((0..3)
            .filter_map(|i| fs::metadata(slot(&root, i)).ok())
            .all(|m| m.len() <= 4096));
        fs::write(root.join("keep.txt"), b"leave").unwrap();
        assert!(clear_audit(d.path(), &p, false).is_err());
        assert!(slot(&root, 0).exists());
        clear_audit(d.path(), &p, true).unwrap();
        assert!(!slot(&root, 0).exists());
        assert_eq!(fs::read(root.join("keep.txt")).unwrap(), b"leave");
        let other = tempfile::tempdir().unwrap();
        fs::create_dir(other.path().join(AUDIT_DIR)).unwrap();
        fs::write(
            other.path().join(AUDIT_DIR).join("events-0.jsonl"),
            b"foreign",
        )
        .unwrap();
        assert!(append(other.path(), &p, b"{}\n").is_err());
    }
    #[test]
    fn packaged_marker_and_cli_fail_closed() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("app.exe");
        let args = vec!["app".into()];
        assert!(request(&args, &exe).unwrap().is_none());
        fs::write(
            d.path().join("proverka-portable.json"),
            br#"{"schema":1,"directory":"PortableData"}"#,
        )
        .unwrap();
        assert_eq!(
            request(&args, &exe).unwrap(),
            Some(d.path().join("PortableData"))
        );
        let args = vec!["app".into(), "--wipe-data".into()];
        assert!(request(&args, &exe).is_err());
        fs::write(d.path().join("proverka-portable.json"), b"bad").unwrap();
        assert!(request(&["app".into()], &exe).is_err());
    }
}
