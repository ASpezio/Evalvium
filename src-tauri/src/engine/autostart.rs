//! User opt-in only. Desktop entries/LaunchAgents are data, never shell commands.
use super::json::Json;
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
const MARKER: &str = "proverka-managed-autostart-v1";

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn entry(os: &str, exe: &Path, tray: bool) -> Result<String, String> {
    let path = exe
        .to_str()
        .filter(|s| !s.chars().any(|c| c.is_control()))
        .filter(|_| exe.is_absolute())
        .ok_or("Недопустимый путь приложения.")?;
    if os == "macos" {
        Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- {MARKER} -->\n<plist version=\"1.0\"><dict><key>Label</key><string>ru.pspu.proverka.login</string><key>ProgramArguments</key><array><string>{}</string>{}</array><key>RunAtLoad</key><true/></dict></plist>\n", xml(path), if tray {"<string>--tray</string>"} else {""}))
    } else {
        // freedesktop Exec quoting first, then the desktop-file string escape
        // pass. Literal percent signs must not become field-code arguments.
        let mut arg = String::new();
        for c in path.chars() {
            if ['\\', '"', '`', '$'].contains(&c) {
                arg.push('\\');
            }
            if c == '%' {
                arg.push('%');
            }
            arg.push(c);
        }
        Ok(format!("[Desktop Entry]\n# {MARKER}\nType=Application\nName=Evalvium\nExec=\"{}\"{}\nTerminal=false\n",arg.replace('\\',"\\\\"),if tray {" --tray"} else {""}))
    }
}

fn update(path: &Path, os: &str, exe: &Path, p: &Json) -> Result<Json, String> {
    let current = match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 32768 => {
            let mut s = String::new();
            fs::File::open(path)
                .and_then(|f| f.take(32769).read_to_string(&mut s))
                .map_err(|e| e.to_string())?;
            if !s
                .lines()
                .any(|l| l == format!("# {MARKER}") || l == format!("<!-- {MARKER} -->"))
            {
                return Err("Одноимённая запись автозапуска не принадлежит приложению.".into());
            }
            Some(s)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        _ => return Err("Запись автозапуска недоступна или принадлежит другой программе.".into()),
    };
    let mut enabled = current.is_some();
    let mut minimized = current.as_ref().is_some_and(|s| {
        s.contains("<string>--tray</string>")
            || s.lines()
                .any(|l| l.starts_with("Exec=") && l.ends_with("\" --tray"))
    });
    match p.get("action").as_str().unwrap_or("get") {
        "get" => (),
        "set" => {
            enabled = p
                .get("enabled")
                .as_bool()
                .ok_or("Нужен выбор автозапуска")?;
            minimized = enabled && p.get("minimized").bool_or(true);
            if enabled {
                let content = entry(os, exe, minimized)?;
                let dir = path.parent().ok_or("Нет папки автозапуска")?;
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
                file.write_all(content.as_bytes())
                    .and_then(|_| file.as_file().sync_all())
                    .map_err(|e| e.to_string())?;
                if current.is_some() {
                    file.persist(path)
                } else {
                    file.persist_noclobber(path)
                }
                .map_err(|e| e.to_string())?;
            } else if current.is_some() {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        _ => return Err("Неизвестная команда автозапуска".into()),
    }
    Ok(Json::obj()
        .with("supported", true)
        .with("enabled", enabled)
        .with("minimized", minimized))
}

pub(super) fn handle(p: &Json) -> Result<Json, String> {
    // A standalone devserver must not register itself as the user's desktop app.
    if !crate::NATIVE_DESKTOP_HOST {
        return Ok(Json::obj()
            .with("supported", false)
            .with("enabled", false)
            .with("minimized", false));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Не найдена домашняя папка")?;
    let os = std::env::consts::OS;
    let path = if os == "macos" {
        home.join("Library/LaunchAgents/ru.pspu.proverka.login.plist")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"))
            .join("autostart/ru.pspu.proverka.desktop")
    };
    update(
        &path,
        os,
        &super::core::launch_executable().ok_or("Нет пути к приложению")?,
        p,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creates_reads_and_removes_only_own_entry() {
        for os in ["linux", "macos"] {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("autostart/fixture");
            let exe = Path::new("/Applications/Проверка 100% & T/$app");
            let p = Json::obj()
                .with("action", "set")
                .with("enabled", true)
                .with("minimized", true);
            update(&path, os, exe, &p).unwrap();
            let body = fs::read_to_string(&path).unwrap();
            if os == "macos" {
                assert!(body.contains("100% &amp;"))
            } else {
                assert!(body.contains("100%% &"))
            }
            assert!(update(&path, os, exe, &Json::obj())
                .unwrap()
                .get("minimized")
                .bool_or(false));
            assert!(!update(&path, os, exe, &p.clone().with("enabled", false))
                .unwrap()
                .get("enabled")
                .bool_or(true));
            fs::write(&path, "someone else's entry").unwrap();
            assert!(update(&path, os, exe, &p).is_err());
            assert_eq!(fs::read_to_string(path).unwrap(), "someone else's entry");
        }
    }
}
