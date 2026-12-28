use super::super::ppt_native::windows::{local, powershell};
use super::{bounded, Path, MAX, UNAVAILABLE};
use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn read(source: &Path, kind: &str, rev: &str) -> Result<Vec<u8>, String> {
    let base = std::env::temp_dir();
    if !local(source) || !local(&base) || !matches!(kind, "docx" | "xlsx" | "doc" | "xls" | "ppt") {
        return Err(UNAVAILABLE.into());
    }
    let dir = tempfile::Builder::new()
        .prefix("evalvium-office-")
        .tempdir_in(base)
        .map_err(|_| UNAVAILABLE)?;
    let window = matches!(kind, "doc" | "xls" | "ppt");
    let out = dir
        .path()
        .join(if window { "view.png" } else { "view.pdf" });
    let script = if window {
        include_str!("office_windows_window.ps1")
    } else {
        include_str!("office_windows.ps1")
    };
    let encoded = super::super::api::b64(
        &script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let mut child = Command::new(powershell()?)
        .current_dir(dir.path())
        .creation_flags(0x08000000)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-EncodedCommand",
            &encoded,
        ])
        .env("EV_OFFICE_SOURCE", source)
        .env("EV_OFFICE_KIND", kind)
        .env("EV_OFFICE_HASH", rev)
        .env("EV_OFFICE_OUT", &out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| UNAVAILABLE)?;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait(){Ok(Some(s)) if s.success()=>break,Ok(Some(_))=>return Err("Нет сохранённого активного документа или приложение Office не разрешило безопасный экспорт.".into()),Ok(None) if Instant::now()<end=>std::thread::sleep(Duration::from_millis(80)),_=>{let _=child.kill();let _=child.wait();return Err("Office не успел ответить. Программа Office не закрыта.".into())}}
    }
    if !local(&out) {
        return Err(UNAVAILABLE.into());
    }
    let pdf = bounded(&out, MAX)?;
    let valid = if window {
        pdf.starts_with(b"\x89PNG\r\n\x1a\n")
            && super::super::imgfit::dims(&pdf).is_some_and(|(x, y)| {
                x > 0
                    && y > 0
                    && x <= 10000
                    && y <= 10000
                    && u64::from(x) * u64::from(y) <= 32_000_000
            })
    } else {
        super::valid_pdf(&pdf)
    };
    if !valid {
        return Err(UNAVAILABLE.into());
    }
    Ok(pdf)
}
