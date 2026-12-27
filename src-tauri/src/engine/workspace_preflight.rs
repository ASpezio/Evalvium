//! Automatic recoverable workspace packages before bulk checking/export actions.
//! Preserve the transfer format; both .evalvium and legacy .proverka are readable.
use super::{
    core::{now_s, Core},
    file_lock::HeldFileLock,
    json::Json,
    transfer, vault,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
const KEEP: usize = 30;
const MAX_BYTES: u64 = 512 << 20;
fn valid_name(s: &str) -> bool {
    let Some(s) = s.strip_prefix("before-").and_then(|s| {
        s.strip_suffix(".evalvium")
            .or_else(|| s.strip_suffix(".proverka"))
    }) else {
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
fn root(core: &Core, create: bool) -> Result<Option<PathBuf>, String> {
    let b = core.data_dir.join("backups");
    let r = b.join("workspace-before");
    for p in [&b, &r] {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err("Папка резервных копий недоступна.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {
                fs::create_dir(p).map_err(|e| e.to_string())?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Some(r))
}
fn guard(core: &Core) -> Result<HeldFileLock, String> {
    let p = core.data_dir.join("workspace-before.lock");
    if fs::symlink_metadata(&p).is_ok_and(|m| !m.is_file()) {
        return Err("Блокировка резервных копий недоступна.".into());
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p)
        .map_err(|e| e.to_string())?;
    HeldFileLock::exclusive(f).map_err(|e| format!("Другая операция создаёт копию работ: {e}"))
}
fn files(r: &Path) -> Vec<(PathBuf, u64)> {
    let mut list = fs::read_dir(r)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            if !valid_name(e.file_name().to_str()?) {
                return None;
            }
            let m = fs::symlink_metadata(e.path()).ok()?;
            m.is_file().then(|| (e.path(), m.len()))
        })
        .collect::<Vec<_>>();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}
pub(super) fn capture(c: &Core) -> Result<(), String> {
    if c.preview_only || !c.checking_enabled() {
        return Ok(());
    }
    c.ensure_loaded()
        .map_err(|e| format!("session.json: {e}"))?;
    let _g = guard(c)?;
    let dir = root(c, true)?.ok_or("Папка резервных копий недоступна.")?;
    let path = dir.join(format!(
        "before-{:020}-{}.evalvium",
        now_s(),
        vault::hex(&super::crypto::random(12)?)
    ));
    let parts = transfer::Parts {
        session: true,
        ..Default::default()
    };
    // No original files, credentials, gradebook, settings or model requests.
    transfer::export_backup(c, &path.to_string_lossy(), &parts)
        .map_err(|e| format!("Не удалось создать копию работ перед операцией: {e}"))?;
    let manifest = transfer::inspect(&path.to_string_lossy(), || {
        vault::recovery_code_in(&c.data_dir)
    })?;
    if !manifest.get("parts").get("session").bool_or(false)
        || manifest.get("parts").get("journal").bool_or(false)
        || manifest.get("parts").get("keys").bool_or(false)
    {
        return Err("Не удалось проверить резервную копию работ.".into());
    }
    let mut list = files(&dir);
    list.sort_by(|a, b| {
        (b.0 == path)
            .cmp(&(a.0 == path))
            .then_with(|| b.0.cmp(&a.0))
    });
    let mut kept = 0usize;
    let mut total = 0u64;
    for (p, n) in list {
        if p == path || (kept < KEEP && total.saturating_add(n) <= MAX_BYTES) {
            kept += 1;
            total = total.saturating_add(n);
            continue;
        }
        // Do not delete unknown/corrupt/user-created files, even in this folder.
        if transfer::inspect(&p.to_string_lossy(), || {
            vault::recovery_code_in(&c.data_dir)
        })
        .is_ok()
        {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}
pub(super) fn before(c: &Core, m: &str, p: &Json) -> Result<(), String> {
    let needs = match m {
        "add_paths" => {
            !p.get("single_file").bool_or(false)
                && (p.get("paths").as_arr().len() > 1
                    || p.get("paths").as_arr().iter().any(|v| {
                        v.as_str()
                            .is_some_and(|s| std::fs::symlink_metadata(s).is_ok_and(|m| m.is_dir()))
                    }))
        }
        "moodle_import" | "moodle_ws_fetch" | "export" | "export_feedback" | "feedback_pdf"
        | "export_research" | "export_oral" => true,
        "review_teacher_export" => p.get("action").as_str() == Some("write"),
        "import_all" | "export_all" => transfer::Parts::user_selection(p.get("parts")).session,
        _ => false,
    };
    if needs {
        capture(c)
    } else {
        Ok(())
    }
}
pub(super) fn list(c: &Core) -> Result<Json, String> {
    if !c.checking_enabled() {
        return Err(super::edition::NEED_FULL.into());
    }
    c.ensure_loaded()?;
    let _g = guard(c)?;
    let r = root(c, false)?;
    let mut items = Vec::new();
    if let Some(dir) = &r {
        for (path, n) in files(dir).into_iter().take(KEEP) {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let at = name
                .strip_prefix("before-")
                .and_then(|s| s.split_once('-'))
                .and_then(|(n, _)| n.parse::<u64>().ok())
                .unwrap_or(0);
            items.push(
                Json::obj()
                    .with("name", name)
                    .with("at", at)
                    .with("bytes", n),
            );
        }
    }
    Ok(Json::obj().with("list", items).with(
        "dir",
        r.map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    ))
}
#[cfg(test)]
mod tests {
    use super::super::{api, http::StdHttp, json};
    use super::*;
    use std::sync::Arc;
    fn call(c: &Arc<Core>, m: &str, p: Json) -> Json {
        json::parse(&api::dispatch(c, m, &p.to_string()).unwrap()).unwrap()
    }
    #[test]
    fn pre_import_and_export_packages_are_scoped_and_recoverable() {
        let d = tempfile::tempdir().unwrap();
        let c = Core::new(
            d.path().join("profile"),
            Arc::new(StdHttp),
            Arc::new(|_, _| {}),
        );
        let paths = ["fixture-a.txt", "fixture-b.txt"]
            .iter()
            .map(|name| {
                let p = d.path().join(name);
                fs::write(&p, "Synthetic submission: primary key.").unwrap();
                p.to_string_lossy().to_string()
            })
            .collect::<Vec<_>>();
        let result = call(
            &c,
            "add_paths",
            Json::obj()
                .with("kind", "works")
                .with("paths", paths)
                .with("free_check", true),
        );
        assert_eq!(result.get("works").as_arr().len(), 2);
        let list = call(&c, "workspace_backup_list", Json::obj());
        assert_eq!(list.get("list").as_arr().len(), 1);
        let before = PathBuf::from(list.get("dir").str_or(""))
            .join(list.get("list").idx(0).get("name").str_or(""));
        assert_eq!(
            before.extension().and_then(|e| e.to_str()),
            Some("evalvium")
        );
        let legacy = before.with_extension("proverka");
        fs::rename(&before, &legacy).unwrap(); // historical package, same archive format
        let manifest = transfer::inspect(&legacy.to_string_lossy(), || {
            vault::recovery_code_in(&c.data_dir)
        })
        .unwrap();
        assert!(manifest.get("parts").get("session").bool_or(false));
        assert!(
            !manifest.get("parts").get("journal").bool_or(false)
                && !manifest.get("parts").get("keys").bool_or(false)
        );
        let exported = d.path().join("report.xlsx");
        call(
            &c,
            "export",
            Json::obj()
                .with("path", exported.to_string_lossy().as_ref())
                .with("format", "xlsx"),
        );
        assert_eq!(
            call(&c, "workspace_backup_list", Json::obj())
                .get("list")
                .as_arr()
                .len(),
            2
        );
        assert!(exported.is_file());
        let names = call(&c, "workspace_backup_list", Json::obj())
            .get("list")
            .as_arr()
            .iter()
            .map(|e| e.get("name").str_or(""))
            .collect::<Vec<_>>();
        assert!(names.iter().any(|n| n.ends_with(".proverka")));
        assert!(names.iter().any(|n| n.ends_with(".evalvium")));
    }
}
