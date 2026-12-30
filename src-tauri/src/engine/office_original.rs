//! Отдельное действие преподавателя, не источник снимков или данных для проверки.
use super::{
    core::{ext_of, Core},
    ipc::{OfficeLaunch, OfficeLaunched},
};

fn app_id(ext: &str) -> Option<&'static str> {
    match ext {
        "doc" | "docx" => Some("WINWORD"),
        "xls" | "xlsx" => Some("EXCEL"),
        "ppt" | "pptx" => Some("POWERPNT"),
        _ => None,
    }
}

/// Модель содержит только статус; путь к программе и сведения о профиле не публикуются.
pub(super) fn status(
    core: &Core,
    path: &str,
    registered: bool,
    revision: bool,
) -> Option<&'static str> {
    let program = app_id(&ext_of(path))?;
    Some(if !cfg!(windows) || !crate::native_desktop_host() {
        "desktop_only"
    } else if !registered || !core.checking_enabled() {
        "not_registered"
    } else if super::vault::is_on_in(&core.data_dir) || super::vault::is_locked_in(&core.data_dir) {
        "protected_profile"
    } else if !revision {
        "unavailable"
    } else if installed(program) {
        "available"
    } else {
        "not_detected"
    })
}

#[cfg(not(windows))]
fn installed(_: &str) -> bool {
    false
}

#[cfg(windows)]
fn installed(program: &str) -> bool {
    // Без запуска Office, поиска в пользовательском PATH и доступа к документам.
    // Это только индикатор наличия; исполнитель никогда не запускает найденный путь.
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .any(|base| {
            ["Office16", "Office15", "Office14"].iter().any(|v| {
                ["Microsoft Office/root", "Microsoft Office"]
                    .iter()
                    .any(|layout| {
                        base.join(layout)
                            .join(v)
                            .join(format!("{program}.EXE"))
                            .is_file()
                    })
            })
        })
}

#[cfg(not(windows))]
pub(super) fn open(_: &Core, _: OfficeLaunch) -> Result<OfficeLaunched, String> {
    Err("Для защищённого просмотра нужен настольный Evalvium для Windows.".into())
}

#[cfg(windows)]
pub(super) fn open(core: &Core, req: OfficeLaunch) -> Result<OfficeLaunched, String> {
    use super::ppt_native::windows::{local, powershell};
    use std::{
        fs::OpenOptions,
        io::Read,
        os::windows::{fs::OpenOptionsExt, process::CommandExt},
        path::Path,
        process::{Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
    };
    const REFUSED: &str = "Защищённый просмотр недоступен. Используйте встроенный просмотр.";
    const CHANGED: &str = "Файл или профиль изменился. Откройте актуальную работу заново.";
    static BUSY: Mutex<()> = Mutex::new(());
    if !req.confirmed || !crate::native_desktop_host() {
        return Err(REFUSED.into());
    }
    let _guard = BUSY
        .try_lock()
        .map_err(|_| "Дождитесь открытия предыдущего документа.")?;
    let raw = req.path.as_str();
    let path = Path::new(raw);
    let kind = ext_of(raw);
    let program = app_id(&kind).ok_or(REFUSED)?;
    let allowed = || {
        if !core.checking_enabled()
            || super::vault::is_on_in(&core.data_dir)
            || super::vault::is_locked_in(&core.data_dir)
        {
            return false;
        }
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.works.iter().any(|w| w.contains_path(raw)) || ws.tasks.iter().any(|t| t.path == raw)
    };
    if !allowed()
        || req.source_revision.len() != 64
        || !req.source_revision.bytes().all(|b| b.is_ascii_hexdigit())
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || !local(path)
        || !installed(program)
    {
        return Err(REFUSED.into());
    }
    // Не разрешаем менять или заменять файл между сверкой ревизии и открытием Office.
    let f = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| CHANGED)?;
    let meta = f.metadata().map_err(|_| CHANGED)?;
    let limit = if kind == "pptx" {
        super::ppt_native::SOURCE_LIMIT
    } else {
        32 << 20
    };
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(REFUSED.into());
    }
    let mut bytes = Vec::new();
    (&f).take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CHANGED)?;
    if bytes.len() > limit || super::operations::digest(&bytes) != req.source_revision {
        return Err(CHANGED.into());
    }
    drop(bytes);
    if !allowed() {
        return Err(CHANGED.into());
    }
    // COM открывает исключительно ProtectedViewWindows. Никакого shell/open_path fallback.
    let script = concat!(
        include_str!("office_open_protected.ps1"),
        "\ntry { Open-EvalviumOfficeOriginal; exit 0 } catch { exit 23 }"
    );
    let encoded = super::api::b64(
        &script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let ps = powershell()?;
    let mut child = Command::new(&ps)
        .current_dir(ps.parent().ok_or(REFUSED)?)
        .creation_flags(0x08000000)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-EncodedCommand",
            &encoded,
        ])
        .env("EV_OFFICE_SOURCE", path)
        .env("EV_OFFICE_APP", program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| REFUSED)?;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => {
                return Ok(OfficeLaunched {
                    protected_view: true,
                })
            }
            Ok(Some(_)) => return Err(REFUSED.into()),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(80)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Office не подтвердил открытие. Проверьте его окно; повторного запуска не было.".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_office_formats_are_explicit() {
        for (pair, name) in [
            (["doc", "docx"], "WINWORD"),
            (["xls", "xlsx"], "EXCEL"),
            (["ppt", "pptx"], "POWERPNT"),
        ] {
            for ext in pair {
                assert_eq!(app_id(ext), Some(name));
            }
        }
        for ext in [
            "pdf", "csv", "xlsm", "docm", "pptm", "lnk", "exe", "js", "docx.exe", "",
        ] {
            assert!(app_id(ext).is_none());
        }
    }
    #[test]
    fn original_is_never_launched_by_the_test_transport() {
        use super::super::{
            api,
            http::StdHttp,
            json::{parse, Json},
            operations::digest,
        };
        use std::{fs, sync::Arc};
        let tmp = tempfile::tempdir().unwrap();
        let core = Core::new(
            tmp.path().join("profile"),
            Arc::new(StdHttp),
            Arc::new(|_, _| {}),
        );
        let examples: &[(&str, &[u8])] = &[
            ("doc",include_bytes!("../../../tools/fixtures/legacy-office/assignment.doc")),
            ("xls",include_bytes!("../../../tools/fixtures/legacy-office/calculation.xls")),
            ("ppt",include_bytes!("../../../tools/fixtures/legacy-office/conclusion.ppt")),
            ("docx",include_bytes!("../../../tools/fixtures/contributor-demo/sample/assignment/ПР1.docx")),
            ("xlsx",include_bytes!("../../../tools/fixtures/contributor-demo/sample/submissions/Демо-группа/Студент 01/ПР1.xlsx")),
            ("pptx",include_bytes!("../../../tools/fixtures/ppt-layout/layout.pptx")),
        ];
        for (i, (ext, bytes)) in examples.iter().enumerate() {
            let path = tmp
                .path()
                .join(format!("ПР{}.{ext}", i + 1))
                .to_string_lossy()
                .to_string();
            fs::write(&path, bytes).unwrap();
            api::dispatch(
                &core,
                "add_paths",
                &Json::obj()
                    .with("kind", "tasks")
                    .with("paths", vec![path.clone()])
                    .to_string(),
            )
            .unwrap();
            let req = Json::obj().with("path", path.as_str());
            let model =
                parse(&api::dispatch(&core, "doc_view", &req.to_string()).unwrap()).unwrap();
            assert_eq!(model.get("task").as_bool(), Some(true), "{ext}");
            assert_eq!(
                model.get("source_revision").as_str(),
                Some(digest(bytes).as_str()),
                "{ext}"
            );
            assert_eq!(
                model.get("office_original_status").as_str(),
                Some("desktop_only"),
                "{ext}"
            );
            for confirmed in [false, true] {
                let cmd = req
                    .clone()
                    .with("confirmed", confirmed)
                    .with("source_revision", digest(bytes));
                assert!(api::dispatch(&core, "office_open_original", &cmd.to_string()).is_err());
            }
            assert_eq!(&fs::read(path).unwrap()[..], *bytes);
        }
    }
}
