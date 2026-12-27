//! LM Studio и Ollama «в один клик»: найти программу, установить её через winget,
//! запустить или остановить сервер, скачать модель. Ход длинных операций приходит
//! событием `local_progress` { kind, line, pct }.

use super::core::Core;
use super::json::Json;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const EXE_SUFFIX: &str = if cfg!(windows) { ".exe" } else { "" };

fn hide(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    let _ = c;
}

/// Ollama, запущенная приложением (чтобы её же и остановить).
fn ollama_child() -> &'static Mutex<Option<Child>> {
    static S: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}
// Reserve before launching the server/CLI. Cancellation is observed by the thread that
// owns the child handle; no caller can accidentally kill another job or a reused PID.
struct ActiveJob { owner:String, cancelled:bool }
fn active_job()->&'static Mutex<Option<ActiveJob>> {
    static S:OnceLock<Mutex<Option<ActiveJob>>>=OnceLock::new();
    S.get_or_init(||Mutex::new(None))
}
struct Lease;
impl Drop for Lease { fn drop(&mut self){ *active_job().lock().unwrap_or_else(|e|e.into_inner())=None; } }
fn reserve(owner:&str)->Result<Lease,String>{
    let mut slot=active_job().lock().unwrap_or_else(|e|e.into_inner());
    if slot.is_some(){return Err("Уже идёт установка или скачивание — дождитесь окончания".into());}
    *slot=Some(ActiveJob{owner:owner.into(),cancelled:false});Ok(Lease)
}
fn cancelled()->bool{active_job().lock().unwrap_or_else(|e|e.into_inner()).as_ref().is_some_and(|j|j.cancelled)}
fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Найти программу в PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    super::os_paths::find(name)
}

fn first_file(c: Vec<Option<PathBuf>>) -> Option<PathBuf> {
    c.into_iter().flatten().find(|p| super::os_paths::executable(p))
}

pub fn lms_cli() -> Option<PathBuf> {
    let home = env_path(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    first_file(vec![
        home.as_ref().map(|h| h.join(".lmstudio").join("bin").join(format!("lms{}", EXE_SUFFIX))),
        home.as_ref().map(|h| h.join(".cache").join("lm-studio").join("bin").join(format!("lms{}", EXE_SUFFIX))),
        which("lms"),
    ])
}

pub fn lms_app() -> Option<PathBuf> {
    if cfg!(target_os="macos") {
        return first_file(vec![Some(PathBuf::from("/Applications/LM Studio.app/Contents/MacOS/LM Studio")),env_path("HOME").map(|h|h.join("Applications/LM Studio.app/Contents/MacOS/LM Studio"))]);
    }
    if !cfg!(windows) {return which("lm-studio");}
    let la = env_path("LOCALAPPDATA");
    let pf = env_path("ProgramFiles");
    first_file(vec![
        la.as_ref().map(|d| d.join("Programs").join("LM Studio").join("LM Studio.exe")),
        la.as_ref().map(|d| d.join("Programs").join("lm-studio").join("LM Studio.exe")),
        pf.as_ref().map(|d| d.join("LM Studio").join("LM Studio.exe")),
    ])
}

pub fn ollama_bin() -> Option<PathBuf> {
    if !cfg!(windows) {
        return first_file(vec![which("ollama"), cfg!(target_os="macos").then(||PathBuf::from("/Applications/Ollama.app/Contents/Resources/ollama"))]);
    }
    let la = env_path("LOCALAPPDATA");
    first_file(vec![la.as_ref().map(|d| d.join("Programs").join("Ollama").join("ollama.exe")), which("ollama")])
}

fn winget() -> Option<PathBuf> {
    if !cfg!(windows) {return None;}
    first_file(vec![env_path("LOCALAPPDATA").map(|d| d.join("Microsoft").join("WindowsApps").join("winget.exe")), which("winget")])
}

fn local_models(core: &Core, kind: &str) -> Option<Json> {
    let (url, field) = match kind {
        "lmstudio" => ("http://localhost:1234/v1/models", "data"),
        "ollama" => ("http://localhost:11434/api/tags", "models"),
        _ => return None,
    };
    let r = core.http.request("GET", url, &[], None, 2).ok()?;
    if !(200..300).contains(&r.status) { return None; }
    let j = super::json::parse(&r.body).ok()?;
    match j.get(field) {
        models @ Json::Arr(_) => Some(models.clone()),
        _ => None,
    }
}

fn online(core: &Core, kind: &str) -> bool {
    local_models(core, kind).is_some()
}

/// Что установлено и что запущено.
pub fn status(core: &Core) -> Json {
    let lms = lms_cli();
    let app = lms_app();
    let oll = ollama_bin();
    // Статус и список моделей берём из одного успешного ответа, а не
    // из трёх раздельных запросов (в том числе ошибку 404 не считаем успехом).
    let ollama = local_models(core, "ollama");
    let mut ollama_models = Json::arr();
    if let Some(Json::Arr(models)) = &ollama {
        for m in models {
            ollama_models.push(Json::obj()
                .with("name", m.get("name").str_or(""))
                .with("size_gb", (m.get("size").f64_or(0.0) / 1e9 * 10.0).round() / 10.0));
        }
    }
    let lm_on = online(core, "lmstudio");
    Json::obj()
        .with("winget", winget().is_some())
        .with("busy", active_job().lock().map(|g| g.is_some()).unwrap_or(false))
        .with(
            "lmstudio",
            Json::obj()
                .with("installed", lms.is_some() || app.is_some())
                .with("cli", lms.map(|p| p.to_string_lossy().to_string()))
                .with("app", app.map(|p| p.to_string_lossy().to_string()))
                .with("online", lm_on),
        )
        .with(
            "ollama",
            Json::obj()
                .with("installed", oll.is_some())
                .with("bin", oll.map(|p| p.to_string_lossy().to_string()))
                .with("online", ollama.is_some())
                .with("ours", ollama_child().lock().map(|g| g.is_some()).unwrap_or(false))
                .with("models", ollama_models),
        )
}

/// Убрать из строки вывода цветовые коды терминала и спиннеры.
pub fn clean_line(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() {
                    it.next();
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if ('\u{2800}'..='\u{28ff}').contains(&c) || c == '\u{8}' {
            continue; // символы-спиннеры Брайля, backspace
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Последний процент в строке («pulling 4f2a…  45% ▕██  ▏ 2.1 GB/4.7 GB»).
pub fn pct_of(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut best = None;
    for (i, ch) in s.char_indices() {
        if ch != '%' {
            continue;
        }
        let mut j = i;
        while j > 0 && (b[j - 1].is_ascii_digit() || b[j - 1] == b'.' || b[j - 1] == b',') {
            j -= 1;
        }
        if j < i {
            if let Ok(v) = s[j..i].replace(',', ".").parse::<f64>() {
                if (0.0..=100.0).contains(&v) {
                    best = Some(v);
                }
            }
        }
    }
    best
}

/// Запустить программу, показывая ход по строкам; дождаться конца.
fn run_progress(core: &Core, kind: &str, exe: &PathBuf, args: &[&str], limit: Duration, owner:&str) -> Result<String, String> {
    if cancelled(){return Err("Загрузка отменена / Download cancelled".into());}
    let mut c = Command::new(exe);
    if kind=="ollama" && args.first()==Some(&"pull") { c.env("OLLAMA_HOST","http://127.0.0.1:11434"); }
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide(&mut c);
    let mut child = c.spawn().map_err(|e| format!("не удалось запустить {}: {}", exe.display(), e))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = Vec::new();
    for mut src in [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)].into_iter().flatten() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut cur: Vec<u8> = Vec::new();
            loop {
                match src.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        for &b in &buf[..n] {
                            if b == b'\n' || b == b'\r' {
                                if !cur.is_empty() {
                                    let _ = tx.send(String::from_utf8_lossy(&cur).to_string());
                                    cur.clear();
                                }
                            } else {
                                cur.push(b);
                            }
                        }
                    }
                }
            }
            if !cur.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&cur).to_string());
            }
        }));
    }
    drop(tx);
    let start = Instant::now();
    let mut last = String::new();
    let mut tail: Vec<String> = Vec::new();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let status = loop {
        while let Ok(l) = rx.try_recv() {
            let l = clean_line(&l);
            if l.is_empty() || l == last {
                continue;
            }
            last = l.clone();
            tail.push(l.clone());
            if tail.len() > 6 {
                tail.remove(0);
            }
            if last_emit.elapsed() >= Duration::from_millis(250) {
                last_emit = Instant::now();
                (core.emit)("local_progress", Json::obj().with("kind", kind).with("request_id",owner).with("line", l.as_str()).with("pct", pct_of(&l)).to_string());
            }
        }
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if cancelled() || start.elapsed() > limit {
            #[cfg(windows)] {
                // winget can have installer children. The parent handle is still owned here.
                if args.first()==Some(&"install"){let mut kill=Command::new("taskkill");kill.args(["/PID",&child.id().to_string(),"/T","/F"]);hide(&mut kill);let _=kill.status();}
            }
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(120));
    };
    for r in readers {
        let _ = r.join();
    }
    while let Ok(l) = rx.try_recv() {
        let l = clean_line(&l);
        if !l.is_empty() {
            tail.push(l);
        }
    }

    (core.emit)("local_progress", Json::obj().with("kind", kind).with("request_id",owner).with("line", "").with("pct", Json::Null).with("done", true).to_string());
    match status {
        Some(s) if s.success() => Ok(tail.last().cloned().unwrap_or_default()),
        Some(_) => Err(format!("не получилось: {}", tail.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" • "))),
        None => Err("операция прервана".into()),
    }
}

/// Прервать установку или скачивание.
pub fn cancel(owner:&str)->bool{
    let mut slot=active_job().lock().unwrap_or_else(|e|e.into_inner());
    if let Some(job)=slot.as_mut().filter(|j|j.owner==owner) {job.cancelled=true;true}else{false}
}
/// Установить программу через winget (встроен в Windows 10/11).
pub fn install(core: &Core, kind: &str) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("Установите сервер для вашей ОС с официального сайта или через системный менеджер пакетов, затем обновите список.".into());
    }
    let id = match kind {
        "lmstudio" => "ElementLabs.LMStudio",
        "ollama" => "Ollama.Ollama",
        _ => return Err("неизвестная программа".into()),
    };
    let w = winget().ok_or("В Windows нет winget (Установщик приложений). Скачайте программу с сайта — кнопка «Открыть сайт».")?;
    core.log(&format!("Установка {} через winget", id));
    let _lease=reserve("")?;
    run_progress(
        core,
        kind,
        &w,
        &["install", "-e", "--id", id, "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"],
        Duration::from_secs(1800),"",
    )?;
    let name = if kind == "ollama" { "Ollama" } else { "LM Studio" };
    super::notify::bilingual(core,"long",(&format!("{} установлен",name),"Можно запускать сервер и скачивать модели."),(&format!("{name} installed"),"You can start the server and download models."));
    Ok(format!("{} установлен", name))
}

fn wait_online(core: &Core, kind: &str, secs: u64) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        if online(core, kind) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// Запустить сервер.
pub fn start(core: &Core, kind: &str) -> Result<String, String> {
    if online(core, kind) {
        return Ok("Сервер уже работает".into());
    }
    match kind {
        "lmstudio" => {
            if let Some(lms) = lms_cli() {
                let mut c = Command::new(&lms);
                c.args(["server", "start"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                hide(&mut c);
                let _ = c.status();
                if wait_online(core, kind, 25) {
                    return Ok("Сервер LM Studio запущен".into());
                }
            }
            if let Some(app) = lms_app() {
                Command::new(&app).spawn().map_err(|e|format!("Не удалось открыть LM Studio: {e}"))?;
                if wait_online(core, kind, 30) {
                    return Ok("LM Studio открыт, сервер работает".into());
                }
                return Err("LM Studio открыт, но сервер не включён: в LM Studio откройте вкладку «Developer» и включите «Start server» (или запустите LM Studio один раз — тогда приложение сможет включать сервер само)".into());
            }
            Err("LM Studio не найден — нажмите «Установить»".into())
        }
        "ollama" => {
            let bin = ollama_bin().ok_or("Ollama не найдена — нажмите «Установить»")?;
            let mut c = Command::new(&bin);
            c.env("OLLAMA_HOST","127.0.0.1:11434").arg("serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            hide(&mut c);
            let child = c.spawn().map_err(|e| format!("не удалось запустить Ollama: {}", e))?;
            *ollama_child().lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
            if wait_online(core, kind, 20) {
                Ok("Сервер Ollama запущен".into())
            } else {
                Err("Ollama запущена, но не отвечает — подождите несколько секунд и нажмите «Обновить»".into())
            }
        }
        _ => Err("неизвестный сервер".into()),
    }
}

/// Остановить сервер.
pub fn stop(core: &Core, kind: &str) -> Result<String, String> {
    match kind {
        "lmstudio" => {
            let lms = lms_cli().ok_or("Остановите сервер в самой LM Studio (вкладка «Developer»)")?;
            let mut c = Command::new(&lms);
            c.args(["server", "stop"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            hide(&mut c);
            let status = c.status().map_err(|e|format!("Не удалось остановить LM Studio: {e}"))?;
            if !status.success() || online(core,kind) {return Err("LM Studio не подтвердила остановку сервера.".into());}
            Ok("Сервер LM Studio остановлен".into())
        }
        "ollama" => {
            if let Some(mut ch) = ollama_child().lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            #[cfg(windows)]
            if online(core, kind) {
                for im in ["ollama app.exe", "ollama.exe"] {
                    let mut c = Command::new("taskkill");
                    c.args(["/IM", im, "/F"]);
                    hide(&mut c);
                    let _ = c.status();
                }
            }
            std::thread::sleep(Duration::from_millis(400));
            if online(core, kind) {
                Err("Ollama продолжает работать: остановите внешний сервер в приложении или в диспетчере служб своей ОС.".into())
            } else {
                Ok("Сервер Ollama остановлен".into())
            }
        }
        _ => Err("неизвестный сервер".into()),
    }
}

/// Проверка названия модели: буквы, цифры, «:/._-@».
pub fn valid_model(name: &str) -> bool {
    !name.is_empty() && name.len() < 200 && !name.starts_with('-') && name.chars().all(|c| c.is_ascii_alphanumeric() || ":/._-@".contains(c))
}

/// Скачать модель: `ollama pull` или `lms get`.
pub fn pull(core: &Core, kind: &str, model: &str,owner:&str) -> Result<String, String> {
    let model = model.trim();
    if !valid_model(model) {
        return Err("Название модели — латиница, цифры и знаки : / . _ - (например qwen2.5:7b)".into());
    }
    let _lease=reserve(owner)?;
    (core.emit)("local_progress",Json::obj().with("kind",kind).with("request_id",owner).with("line","").with("pct",Json::Null).to_string());
    match kind {
        "ollama" => {
            let bin = ollama_bin().ok_or("Ollama не найдена — нажмите «Установить»")?;
            if !online(core, kind) {
                start(core, kind)?;
            }
            run_progress(core, kind, &bin, &["pull", model], Duration::from_secs(4 * 3600),owner)?;
            super::notify::bilingual(core,"long",("Модель скачана",&format!("{} готова к работе в Ollama.",model)),("Model downloaded",&format!("{model} is ready in Ollama.")));
            Ok(format!("Модель {} скачана", model))
        }
        "lmstudio" => {
            let lms = lms_cli().ok_or("Не найдена командная строка LM Studio (lms): запустите LM Studio хотя бы один раз")?;
            run_progress(core, kind, &lms, &["get", model, "--yes"], Duration::from_secs(4 * 3600),owner)?;
            super::notify::bilingual(core,"long",("Модель скачана",&format!("{} готова к работе в LM Studio.",model)),("Model downloaded",&format!("{model} is ready in LM Studio.")));
            Ok(format!("Модель {} скачана", model))
        }
        _ => Err("неизвестный сервер".into()),
    }
}

/// Убедиться, что сервер есть среди нейросетей приложения, и (по желанию) выбрать его.
pub fn ensure_provider(core: &Core, kind: &str, model: Option<&str>, activate: bool) -> Result<String, String> {
    let url = match kind {
        "ollama" => "http://localhost:11434",
        "lmstudio" => "http://localhost:1234/v1",
        _ => return Err("Неизвестный тип локального сервера".into()),
    };
    let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
    let mut provs: Vec<Json> = st.get("providers").as_arr().to_vec();
    let idx = provs.iter().position(|p| p.get("kind").str_or("") == kind && p.get("base_url").str_or("").trim_end_matches('/') == url);
    let id = match idx {
        Some(i) => {
            if let Some(m) = model {
                provs[i].set("model", m);
            }
            provs[i].get("id").str_or("")
        }
        None => {
            let mut id = kind.to_string();
            let mut suffix = provs.len() + 1;
            while provs.iter().any(|p| p.get("id").as_str() == Some(id.as_str())) {
                id = format!("{kind}-{suffix}");
                suffix += 1;
            }
            provs.push(
                Json::obj()
                    .with("id", id.as_str())
                    .with("kind", kind)
                    .with("name", if kind == "ollama" { "Ollama" } else { "LM Studio" })
                    .with("base_url", url)
                    .with("model", model.unwrap_or(""))
                    .with("temperature", 0.1)
                    .with("max_tokens", 3000)
                    .with("num_ctx", 16384)
                    .with("structured", true)
                    .with("timeout_s", 900)
                    .with("local", true),
            );
            id
        }
    };
    let mut next = st.clone();
    next.set("providers", Json::Arr(provs));
    if activate {
        next.set("active_provider", id.as_str());
    }
    if *st != next {
        core.write_settings_file(&next)?;
        *st = next;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_profiles_and_status_stay_distinct() {
        use super::super::{api, http::{HttpClient, HttpResponse}};
        use std::{fs, sync::Arc};
        struct Server;
        impl HttpClient for Server {
            fn request(&self, _: &str, url: &str, _: &[(String, String)], _: Option<&str>, _: u64) -> Result<HttpResponse, String> {
                Ok(if url.ends_with("/api/tags") {
                    HttpResponse { status: 200, body: r#"{"models":[{"name":"mock"}]}"#.into() }
                } else {
                    HttpResponse { status: 404, body: r#"{"message":"not found"}"#.into() }
                })
            }
        }
        let dir = std::env::temp_dir().join(format!("pv-local-{}-{}", std::process::id(), super::super::core::now_s()));
        let core = Core::new(dir.clone(), Arc::new(Server), Arc::new(|_, _| {}));
        let state = status(&core);
        assert!(state.get("ollama").get("online").bool_or(false));
        assert_eq!(state.get("ollama").get("models").idx(0).get("name").as_str(), Some("mock"));
        assert!(!state.get("lmstudio").get("online").bool_or(true));

        let prov = |id: &str| Json::obj().with("kind", "lmstudio").with("id", id).with("base_url", "http://localhost:8008/v1").with("model", "old");
        let profiles = Json::Arr(vec![prov("lmstudio"), prov("lmstudio-3")]);
        core.settings.lock().unwrap().set("providers", profiles);
        let request = r#"{"kind":"lmstudio","model":"new","activate":true}"#;
        api::dispatch(&core, "local_use", request).unwrap();
        api::dispatch(&core, "local_use", request).unwrap();
        let st = core.settings();
        let rows = st.get("providers").as_arr();
        assert_eq!(rows.len(), 3);
        let active = rows.iter().filter(|p| p.get("id") == st.get("active_provider")).collect::<Vec<_>>();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].get("model").as_str(), Some("new"));
        core.running.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(api::dispatch(&core, "local_use", request).is_err());
        core.running.store(false, std::sync::atomic::Ordering::SeqCst);
        drop(core);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn progress_lines() {
        assert_eq!(clean_line("\u{1b}[?25l\u{280b} pulling manifest \u{1b}[K"), "pulling manifest");
        assert_eq!(pct_of("pulling 4f2a:  45% ▕██  ▏ 2.1 GB/4.7 GB"), Some(45.0));
        assert_eq!(pct_of("Downloading 12.5% of 3 files, 100% verified? no: 7%"), Some(7.0));
        assert_eq!(pct_of("no percent"), None);
        assert!(valid_model("qwen2.5:7b"));
        assert!(valid_model("lmstudio-community/Qwen2.5-7B-Instruct-GGUF"));
        assert!(!valid_model("-rf"));
        assert!(!valid_model("a b"));
        assert!(!valid_model("x&calc"));
    }
}
