// Оболочка Tauri 2 для «Проверки заданий».
// Вся логика — в модуле engine (чистый Rust). Здесь только:
//  • окно приложения и одна команда `api` для интерфейса;
//  • HTTP-клиент с HTTPS (ureq) для облачных нейросетей;
//  • режим `--mcp` (MCP-сервер по stdio для внешних клиентов).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod desktop_ui;
use desktop_ui::{english, text};
fn journal_storage_fault(_: &std::path::Path, _: &str) {}
mod model_transport;
/// Only the native desktop host may opt into running student programs.
fn journal_storage_full_fixture(_: &std::path::Path) -> bool { false }
const NATIVE_DESKTOP_HOST: bool = true;
#[cfg(not(feature = "journal-only"))]
mod chat_window;

use engine::core::Core;
use engine::http::{HttpClient, HttpResponse};
#[cfg(not(feature = "journal-only"))]
use engine::http::RawResponse;
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;

/// HTTP(S)-клиент на ureq: локальные модели и облачные API.
struct UreqClient;

impl HttpClient for UreqClient {
    #[cfg(not(feature = "journal-only"))]
    fn supports_stream(&self) -> bool { true }
    #[cfg(not(feature = "journal-only"))]
    fn request_stream(&self, method: &str, url: &str, headers: &[(String,String)], body: Option<&str>, timeout_s:u64,
        cancel:&std::sync::atomic::AtomicBool, on_chunk:&mut dyn FnMut(&[u8])->Result<(),String>) -> Result<u16,String> {
        use std::{io::Read,sync::atomic::Ordering};
        let local=engine::llm::local_http_address(url);
        if cancel.load(Ordering::Acquire) {return Err(engine::http::CANCELLED.into());}
        let seconds = timeout_s.max(5);
        let agent = model_transport::agent(!local, 8, Some(seconds), None, seconds.saturating_add(60));
        let r = model_transport::send(&agent, method, url, &[], headers, body.map(str::as_bytes)).map_err(|e| friendly(&e))?;
        let status = r.status().as_u16();
        if !(200..300).contains(&status) { return Ok(status); }
        let mut reader = r.into_body().into_reader();
        let mut total=0usize;let mut buf=[0u8;8192];
        loop {
            if cancel.load(Ordering::Acquire) {return Err(engine::http::CANCELLED.into());}
            let n=reader.read(&mut buf).map_err(|e|friendly(&e.to_string()))?;
            if cancel.load(Ordering::Acquire) {return Err(engine::http::CANCELLED.into());}
            if n==0 {break;}
            total+=n;if total>16*1024*1024{return Err("Ответ модели слишком велик".into());}
            on_chunk(&buf[..n])?;
        }
        Ok(status)
    }

    #[cfg(not(feature = "journal-only"))]
    fn request_cancellable(
        &self, method: &str, url: &str, headers: &[(String, String)], body: Option<&str>, timeout_s: u64,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<HttpResponse, String> {
        use std::sync::atomic::Ordering;
        if url.starts_with("http://") && engine::llm::local_http_address(url) {
            let url = if url.starts_with("http://localhost:") || url.starts_with("http://localhost/") || url == "http://localhost" {
                url.replacen("http://localhost", "http://127.0.0.1", 1)
            } else {
                url.to_string()
            };
            return engine::http::StdHttp.request_cancellable(method, &url, headers, body, timeout_s, cancel);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(engine::http::CANCELLED.into());
        }
        let response = self.request(method, url, headers, body, timeout_s);
        if cancel.load(Ordering::Acquire) { Err(engine::http::CANCELLED.into()) } else { response }
    }

    /// Ссылки из работ студентов: без автоматических переадресаций (каждую
    /// проверяет ядро — чтобы ссылка не увела в локальную сеть), с пределом размера.
    #[cfg(not(feature = "journal-only"))]
    fn get_raw(&self, url: &str, headers: &[(String, String)], max_bytes: usize, timeout_s: u64) -> Result<RawResponse, String> {
        use std::io::Read;
        let seconds = timeout_s.max(5);
        let agent = model_transport::agent(!engine::llm::local_http_address(url), 10, Some(seconds), None, seconds);
        let defaults = [("User-Agent", "evalvium"),
            ("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
            ("Accept-Language", "ru-RU,ru;q=0.9,en;q=0.6")];
        let r = model_transport::send(&agent, "GET", url, &defaults, headers, None).map_err(|e| friendly(&e))?;
        let status = r.status().as_u16();
        // HeaderMap iteration includes repeated values, e.g. each Set-Cookie.
        let hdrs = r.headers().iter().filter_map(|(name, val)| val.to_str().ok().map(|v| (name.as_str().to_owned(), v.to_owned()))).collect();
        let mut body = Vec::new();
        r.into_body().into_reader().take(max_bytes as u64 + 1).read_to_end(&mut body).map_err(|e| format!("обрыв загрузки: {}", e))?;
        Ok(RawResponse { status, headers: hdrs, body })
    }

    fn request(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<&str>, timeout_s: u64) -> Result<HttpResponse, String> {
        let local = engine::llm::local_http_address(url);
        let seconds = timeout_s.max(5);
        // The ureq 2 request client did not opt into an environment proxy, even for remote models.
        let agent = model_transport::agent(false, if local { 3 } else { 8 }, Some(seconds), Some(60), seconds.saturating_add(60));
        // Локальные серверы на Windows обычно слушают IPv4.
        let local_url;
        let url = if url.starts_with("http://localhost:") || url.starts_with("http://localhost/") {
            local_url = url.replacen("http://localhost", "http://127.0.0.1", 1);
            local_url.as_str()
        } else {
            url
        };
        let mut r = model_transport::send(&agent, method, url, &[], headers, body.map(str::as_bytes)).map_err(|e| friendly(&e))?;
        let status = r.status().as_u16();
        let text = if status >= 400 { r.body_mut().read_to_string().unwrap_or_default() }
                   else { r.body_mut().read_to_string().map_err(|e| e.to_string())? };
        Ok(HttpResponse { status, body: text })
    }

    fn download(&self, url: &str, dest: &std::path::Path, progress: &dyn Fn(u64, u64)) -> Result<u64, String> {
        use std::io::{Read, Write};
        let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).timeout_connect(Some(Duration::from_secs(20))).timeout_per_read(Some(Duration::from_secs(120))).max_redirects(8).build());
        let r = agent.get(url).header("User-Agent", "evalvium").call().map_err(|e| format!("не удалось скачать: {}", e))?;
        let len: u64 = r.headers().get("Content-Length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
        let tmp = dest.with_extension("part");
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut rd = r.into_body().into_reader();
        let mut buf = vec![0u8; 1 << 20];
        let mut got: u64 = 0;
        let mut last = std::time::Instant::now();
        loop {
            let n = rd.read(&mut buf).map_err(|e| format!("обрыв скачивания: {}", e))?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            got += n as u64;
            if last.elapsed() > Duration::from_millis(400) {
                progress(got, len);
                last = std::time::Instant::now();
            }
        }
        drop(f);
        if len > 0 && got < len {
            return Err("скачивание оборвалось — попробуйте ещё раз".into());
        }
        std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
        progress(got, len);
        Ok(got)
    }
}

fn friendly(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("connection refused") || l.contains("отказ") || l.contains("10061") {
        format!("сервер модели не запущен или недоступен ({})", e)
    } else if l.contains("timed out") || l.contains("timeout") {
        format!("истекло время ожидания ответа модели — увеличьте таймаут или выберите модель поменьше ({})", e)
    } else {
        e.to_string()
    }
}

// Запрос установщика переживает создание WebView. Событие лишь будит уже
// открытый интерфейс, а прочитать запрос можно только один раз.
#[cfg(not(feature = "journal-only"))]
static SUBJECT_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(feature = "journal-only"))]
fn request_subject_install(args: &[String]) -> bool {
    let requested = args.iter().skip(1).any(|arg| arg == "--install-subject-runtime");
    if requested {
        SUBJECT_REQUEST.store(true, std::sync::atomic::Ordering::Release);
    }
    requested
}

fn local_app_origin(url:&tauri::Url)->bool {
    url.port().is_none() && url.username().is_empty() && url.password().is_none() &&
        ((matches!(url.scheme(),"http"|"https") && url.host_str()==Some("tauri.localhost")) ||
         (url.scheme()=="tauri" && url.host_str()==Some("localhost")))
}
fn main_caller(view:&tauri::Webview)->bool {
    view.label()=="main" && view.url().is_ok_and(|url|local_app_origin(&url)&&matches!(url.path(),"/"|"/index.html"))
}
#[tauri::command]
async fn api(window:tauri::Webview, state: tauri::State<'_, Arc<Core>>, method: String, payload: String) -> Result<String, String> {
    if !main_caller(&window) || method.starts_with("chat_") { return Err("Команда недоступна".into()); }
    #[cfg(not(feature = "journal-only"))]
    if method == "take_subject_install_request" {
        let requested = SUBJECT_REQUEST.swap(false, std::sync::atomic::Ordering::AcqRel);
        return Ok((requested && state.checking_enabled()).to_string());
    }
    // Мастер может сменить папку данных до того, как WebView заберёт запрос.
    #[cfg(not(feature = "journal-only"))]
    let payload = if method == "app_restart" && state.checking_enabled() && SUBJECT_REQUEST.load(std::sync::atomic::Ordering::Acquire) {
        engine::json::Json::obj().with("install_subject", true).to_string()
    } else {
        payload
    };
    let core = state.inner().clone();
    #[cfg(not(windows))]
    let is_info = method == "app_info";
    #[cfg(not(windows))]
    let is_restart = method == "app_restart";
    let result=tauri::async_runtime::spawn_blocking(move || engine::api::dispatch(&core, &method, &payload))
        .await.map_err(|e| e.to_string())?;
    #[cfg(not(feature = "journal-only"))]
    { use tauri::Manager; chat_window::invalidate(window.app_handle(),&state); }
    #[cfg(not(windows))]
    if is_restart && result.as_ref().is_ok_and(|s| engine::json::parse(s)
        .is_ok_and(|r| r.get("restarting").as_bool() == Some(true))) {
        // Engine has completed its save operations. Tauri handles the native
        // launcher (including AppImage), window teardown and singleton release.
        use tauri::Manager;
        window.app_handle().request_restart();
    }
    #[cfg(not(windows))]
    if is_info {
        use tauri::Manager;
        let mut info = engine::json::parse(&result?)?;
        let name = text(english(window.app_handle()),"guide-ru.md","guide-en.md");
        if let Ok(path) = window.path().resolve(name, tauri::path::BaseDirectory::Resource) {
            if path.is_file() { info.set("guide_path",engine::json::Json::from(path.to_string_lossy().to_string())); }
        }
        return Ok(info.to_string());
    }
    result
}

fn initialize_deployment(args:&[String])->Result<(),String> {
    engine::enterprise::init_policy()?;
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    if !engine::enterprise::status().get("allow_portable").bool_or(true) && engine::core::legacy_portable_requested() {
        return Err("Переносной режим запрещён административной политикой.".into());
    }
    engine::enterprise::init_portable(args,&exe,&engine::core::portable_exclusions())
}
fn startup_error(message:&str,interactive:bool) {
    eprintln!("{message}");
    if !interactive { return; }
    #[cfg(windows)]
    {
        #[link(name="user32")]
        extern "system" { fn MessageBoxW(hwnd:isize,text:*const u16,caption:*const u16,kind:u32)->i32; }
        let wide=|s:&str|s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let msg=wide(message);let title=wide("Evalvium");
        unsafe { MessageBoxW(0,msg.as_ptr(),title.as_ptr(),0x10); }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Err(e)=initialize_deployment(&args) {
        // No profile has been opened; fail closed, not into APPDATA.
        startup_error(&e,!args.iter().any(|a|matches!(a.as_str(),"--mcp"|"--backup-data"|"--wipe-data")));
        std::process::exit(2);
    }

    // Копия перед удалением, без запуска приложения и изменения исходных данных.
    if let Some(i) = args.iter().position(|a| a == "--backup-data") {
        let base = args.get(i + 1).filter(|path| !path.trim().is_empty());
        let Some(base) = base else { std::process::exit(2) };
        let code = if engine::transfer::backup_all(base).is_ok() { 0 } else { 1 };
        std::process::exit(code);
    }
    // для программы удаления: стереть данные этого пользователя (`--wipe-data`)
    if args.iter().any(|a| a == "--wipe-data") {
        engine::core::wipe_user_data();
        return;
    }

    let data_dir = engine::core::default_data_dir();
    engine::diagnostics::install(&data_dir);

    // MCP-сервер для внешних клиентов (LM Studio, Claude Desktop, Cursor…)
    #[cfg(not(feature = "journal-only"))]
    if args.iter().any(|a| a == "--mcp") {
        let core = Core::new(data_dir, Arc::new(UreqClient), Arc::new(|_: &str, _: String| {}));
        engine::enterprise::record(&core.data_dir,"lifecycle","mcp_started",true);
        engine::mcp::run_stdio(core.clone());
        engine::enterprise::record(&core.data_dir,"lifecycle","mcp_stopped",true);
        return;
    }

    #[cfg(feature = "journal-only")]
    if args.iter().any(|a| a == "--mcp") {
        std::process::exit(2);
    }
    #[cfg(feature = "journal-only")]
    let start_hidden = args.iter().any(|a| a == "--tray");
    #[cfg(not(feature = "journal-only"))]
    let start_hidden = !request_subject_install(&args) && args.iter().any(|a| a == "--tray");

    let mut context = tauri::generate_context!();
    if engine::enterprise::portable() {
        // Distinct instance ID, so opening a portable copy cannot focus or
        // change the installed profile. The OS lock is per canonical root.
        let profile=engine::enterprise::profile().expect("portable profile");
        let hash=engine::crypto::sha256(profile.as_os_str().as_encoded_bytes());
        context.config_mut().identifier=format!("com.spezio.proverka.portable.{}",hash[..12].iter().map(|n|format!("{n:02x}")).collect::<String>());
        for w in &mut context.config_mut().app.windows { w.create=false; }
    }
    let builder = tauri::Builder::default();
    // Only the isolated chat overrides this policy. The main WebView and
    // embedded documents cannot record, request a camera, or share the screen.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let builder = builder.on_permission_request(|_, kind| {
        use tauri::webview::{PermissionKind, PermissionResponse};
        match kind {
            PermissionKind::Microphone | PermissionKind::Camera | PermissionKind::DisplayCapture => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        }
    });
    builder
        // второй запуск не открывает второе окно (иначе две копии спорят за сессию),
        // а просто выводит уже открытое на передний план (в том числе из трея)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
            #[cfg(not(feature = "journal-only"))]
            if request_subject_install(&_args) {
                let _ = app.emit_to("main", "subject_install_request", "{}");
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            use tauri::Manager;
            let handle = app.handle().clone();
            let emitter: engine::core::Emitter = Arc::new(move |event: &str, payload: String| {
                // значок в трее: сколько проверено, сколько осталось, кнопка «Остановить»
                #[cfg(not(feature = "journal-only"))]
                if event == "run_state" {
                    if let Ok(j) = engine::json::parse(&payload) {
                        tray_progress(&j);
                    }
                }
                if matches!(event, "run_state" | "settings_saved") {
                    let app = handle.clone();
                    let localize = event == "settings_saved";
                    let _ = handle.run_on_main_thread(move || {
                        if localize {
                            desktop_ui::localize_windows(&app);
                            #[cfg(windows)]
                            if !engine::enterprise::portable() {
                                if let Some(core)=app.try_state::<Arc<Core>>() {
                                    register_toast_id(&core.data_dir,&app.config().identifier,english(&app));
                                }
                            }
                        }
                        refresh_tray(&app);
                    });
                    if event == "settings_saved" {
                        return;
                    }
                }
                // уведомление Windows — если включено и (по настройке) окно не перед глазами
                if event == "notify" {
                    // предупреждения и вопросы — всегда в окне приложения; Windows — только если окно не перед глазами
                    let _ = handle.emit_to("main", "notice", payload.clone());
                    show_notification(&handle, &payload);
                    return;
                }
                if event.starts_with("chat_") { let _=handle.emit_to("assistant-chat",event,payload); }
                else { let _ = handle.emit_to("main",event,payload); }
            });
            let core = Core::new(data_dir.clone(), Arc::new(UreqClient), emitter);
            app.manage(core);
            #[cfg(not(feature = "journal-only"))]
            app.manage(Arc::new(chat_window::Shell::default()));
            if let Some(browser)=engine::enterprise::browser() {
                let w=app.config().app.windows.iter().find(|w|w.label=="main").ok_or("Missing main window")?;
                tauri::WebviewWindowBuilder::from_config(app,w)?.data_directory(browser.join("main")).build()?;
            } else {
                register_toast_id(&data_dir, &app.config().identifier, english(app));
            }
            engine::enterprise::record(&data_dir,"lifecycle","started",true);
            let tray_ready = desktop_ui::tray_supported() && build_tray(app).is_ok();
            desktop_ui::localize_windows(app.handle());
            // окно создаётся скрытым: при автозапуске «свёрнутым в трей» оно так и остаётся
            if let Some(w) = app.get_window("main") {
                if !start_hidden || !tray_ready {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            use tauri::Manager;
            #[cfg(not(feature = "journal-only"))]
            if matches!(event,tauri::WindowEvent::Focused(true)){chat_window::host_shown(window.app_handle(),window.label());}
            #[cfg(not(feature = "journal-only"))]
            if matches!(event,tauri::WindowEvent::Focused(false)){chat_window::host_focus_lost(window.app_handle(),window.label());}
            #[cfg(not(feature = "journal-only"))]
            if matches!(event,tauri::WindowEvent::Resized(_)) && window.is_minimized().unwrap_or(false) {
                chat_window::host_hidden(window.app_handle(),window.label());
            }
            #[cfg(not(feature = "journal-only"))]
            if window.label()==chat_window::FLOAT {
                if let tauri::WindowEvent::CloseRequested{api,..}=event {
                    if !QUITTING.load(std::sync::atomic::Ordering::SeqCst) {api.prevent_close();chat_window::request_close(window.app_handle());}
                } return;
            }
            if window.label() != "main" { return; }
            let pref = |key: &str| window.app_handle().state::<Arc<Core>>().settings().get("tray").get(key).bool_or(false);
            match event {
                // «Закрыть» уводит в трей (как в Spotify), если это включено в настройках
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if !QUITTING.load(std::sync::atomic::Ordering::SeqCst) && window.app_handle().tray_by_id("main").is_some() && desktop_ui::tray_supported() && pref("close_to_tray") {
                        api.prevent_close();
                        #[cfg(not(feature = "journal-only"))]
                        chat_window::host_hidden(window.app_handle(),"main");
                        let _ = window.hide();
                    } else {
                        #[cfg(not(feature = "journal-only"))]
                        {api.prevent_close();chat_window::shutdown_main(window.app_handle().clone());}
                    }
                }
                // свернуть — тоже в трей
                tauri::WindowEvent::Resized(_) => {
                    if pref("minimize_to_tray") && window.is_minimized().unwrap_or(false) && window.app_handle().tray_by_id("main").is_some() && desktop_ui::tray_supported() {
                        let _ = window.hide();
                    }
                }
                _ => {}
            }
        })
        // Tauri's command list is compile-time and journal-only excludes chat entirely.
        .invoke_handler({
            #[cfg(not(feature = "journal-only"))]
            { tauri::generate_handler![api,chat_window::chat_open,chat_window::chat_theme,chat_window::chat_bridge,chat_window::chat_transcribe,chat_window::chat_review_voice_cancel,chat_window::chat_paste_image] }
            #[cfg(feature = "journal-only")]
            { tauri::generate_handler![api] }
        })
        .build(context)
        .expect("не удалось запустить приложение")
        .run(|_app, ev| {
            // серверы llama.cpp, запущенные приложением, не должны остаться висеть
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = ev { show_main(_app); }
            if let tauri::RunEvent::Exit = ev {
                use tauri::Manager;
                if let Some(core)=_app.try_state::<Arc<Core>>() { engine::enterprise::record(&core.data_dir,"lifecycle","stopped",true); }
                #[cfg(all(target_os = "linux", not(feature = "journal-only")))]
                chat_window::clean_context();
                #[cfg(not(feature = "journal-only"))]
                engine::llamacpp::stop_all();
                // расшифрованные копии файлов, открытые в Word, не должны оставаться на диске
                engine::vault::clean_temp();
            }
        });
}

/// Уведомление Windows по событию ядра `notify` { kind, title, body }.
fn show_notification<R: tauri::Runtime>(app: &tauri::AppHandle<R>, payload: &str) {
    use tauri::Manager;
    use tauri_plugin_notification::NotificationExt;
    if engine::enterprise::portable() { return; }
    let Ok(j) = engine::json::parse(payload) else { return };
    let Some(core) = app.try_state::<Arc<Core>>() else { return };
    let st = core.settings();
    if !engine::notify::wanted(&st, &j.get("kind").str_or("")) {
        return;
    }
    // окно перед глазами — сообщение уже показано в самом приложении, отдельное уведомление Windows не нужно
    if j.get("kind").str_or("") != "test" && st.get("notify").get("only_background").bool_or(true) {
        let in_front = app
            .get_window("main")
            .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) && w.is_focused().unwrap_or(false))
            .unwrap_or(false);
        if in_front {
            return;
        }
    }
    let fallback = desktop_ui::title(english(app));
    let _ = app.notification().builder().title(j.get("title").str_or(fallback)).body(j.get("body").str_or("")).show();
}

/// Windows показывает всплывающие уведомления только от «известного» приложения:
/// его код (AppUserModelID, у нас — identifier из tauri.conf.json) должен быть
/// записан в реестре, иначе уведомления молча пропадают. Поэтому при запуске приложение
/// само регистрирует себя в HKCU (права администратора не нужны): имя и значок
/// для уведомлений.
#[cfg(windows)]
fn register_toast_id(data_dir: &std::path::Path, id: &str, en: bool) {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    // Avoid spawning registry writes on every unrelated settings update.
    static LAST: std::sync::Mutex<Option<(String,bool)>> = std::sync::Mutex::new(None);
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut last=LAST.lock().unwrap_or_else(|e|e.into_inner());
    if last.as_ref().is_some_and(|(saved,language)|saved==id && *language==en) {return;}
    *last=Some((id.to_string(),en));
    drop(last);
    let id = id.to_string();
    #[cfg(feature = "journal-only")]
    let (file, bytes) = ("journal-icon.png", include_bytes!("../icons/journal/icon.png"));
    #[cfg(feature = "checking-only")]
    let (file, bytes) = ("checking-icon.png", include_bytes!("../icons/checking/icon.png"));
    #[cfg(not(any(feature = "checking-only", feature = "journal-only")))]
    let (file, bytes) = ("app-icon.png", include_bytes!("../icons/128x128.png"));
    let icon = data_dir.join(file);
    std::thread::spawn(move || {
        use std::io::Write;
        // Serialize the short registry updates; stale language requests do not win.
        let _write=WRITE.lock().unwrap_or_else(|e|e.into_inner());
        if !LAST.lock().unwrap_or_else(|e|e.into_inner()).as_ref().is_some_and(|(saved,language)|saved==&id && *language==en) {return;}
        let _ = std::fs::create_dir_all(icon.parent().unwrap_or(std::path::Path::new(".")));
        // Refresh the existing reserved UI cache on upgrade. Stage a new
        // regular file and atomically replace the directory entry, never
        // truncate a link or write through a user-created path.
        let regular=std::fs::symlink_metadata(&icon).map(|m|m.is_file()).unwrap_or_else(|e|e.kind()==std::io::ErrorKind::NotFound);
        if regular {
            if let Some(parent)=icon.parent() {
                if let Ok(mut file)=tempfile::NamedTempFile::new_in(parent) {
                    if file.write_all(bytes).is_ok() {let _=file.persist(&icon);}
                }
            }
        }
        let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{id}");
        let set = |name: &str, value: &str| {
            let _ = std::process::Command::new("reg")
                .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
                .creation_flags(NO_WINDOW)
                .status();
        };
        set("DisplayName", desktop_ui::title(en));
        if std::fs::symlink_metadata(&icon).is_ok_and(|m|m.is_file()) {
            set("IconUri", &icon.to_string_lossy());
        }
        set("IconBackgroundColor", "FF1B2140");
    });
}

#[cfg(not(windows))]
fn register_toast_id(_data_dir: &std::path::Path, _id: &str, _en: bool) {}

/// Пользователь выбрал «Выход» в меню трея — окно закрывается по-настоящему.
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn show_main<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;
    if let Some(w) = app.get_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Что показывает значок в трее о текущей проверке.
#[cfg(not(feature = "journal-only"))]
struct TrayInfo {
    run_id: i64,
    running: bool,
    done: i64,
    total: i64,
    started: Option<std::time::Instant>,
    last: Option<(usize, i64, i64)>,
}

#[cfg(not(feature = "journal-only"))]
static TRAY: std::sync::Mutex<TrayInfo> = std::sync::Mutex::new(TrayInfo { run_id: 0, running: false, done: 0, total: 0, started: None, last: None });

/// Запомнить ход проверки из события `run_state`.
#[cfg(not(feature = "journal-only"))]
fn tray_progress(j: &engine::json::Json) {
    let mut t = TRAY.lock().unwrap_or_else(|e| e.into_inner());
    t.run_id = j.get("run_id").i64_or(t.run_id);
    t.done = j.get("done").i64_or(t.done);
    t.total = j.get("total").i64_or(t.total);
    let running = j.get("running").bool_or(false);
    if running {
        if !t.running || t.started.is_none() {
            t.started = Some(std::time::Instant::now());
        }
    } else if t.running {
        let state = if !j.get("error").str_or("").is_empty() { 0 }
            else if j.get("paused").bool_or(false) { 1 }
            else if j.get("cancelled").bool_or(false) { 2 } else { 3 };
        t.last = Some((state, t.done, t.total));
        t.started = None;
    }
    t.running = running;
}

/// Строка о ходе проверки: количеством, процентами или сколько осталось.
#[cfg(not(feature = "journal-only"))]
fn tray_status(mode: &str, full: bool, en: bool) -> String {
    let t = TRAY.lock().unwrap_or_else(|e| e.into_inner());
    if !t.running {
        let Some((state, done, total)) = t.last else { return text(en, "проверка не идёт", "not grading").into(); };
        let msg = if en { ["grading failed", "grading paused", "grading stopped", "grading complete"] }
            else { ["сбой проверки", "проверка на паузе", "проверка остановлена", "проверка завершена"] };
        return format!("{}: {done} {} {total}", msg[state], text(en, "из", "of"));
    }
    let (d, n) = (t.done, t.total.max(1));
    let pct = d * 100 / n;
    let left = (n - d).max(0);
    // примерное время до конца — по средней скорости этой проверки
    let eta = match t.started {
        Some(st) if d > 0 && left > 0 => {
            let sec = st.elapsed().as_secs_f64() / d as f64 * left as f64;
            if sec < 60.0 { text(en, " · меньше минуты", " · less than a minute").to_string() } else { format!(" · ≈ {} {}", (sec / 60.0).round() as i64, text(en, "мин", "min")) }
        }
        _ => String::new(),
    };
    if en {
        return if full { format!("Graded {d} of {n} ({pct}%) · {left} left{eta}") }
            else { match mode { "percent" => format!("{pct}% graded{eta}"), "left" => format!("{left} of {n} left{eta}"), _ => format!("graded {d} of {n}{eta}") } };
    }
    if full {
        return format!("Проверено {} из {} ({} %) · осталось {}{}", d, n, pct, left, eta);
    }
    match mode {
        "percent" => format!("проверено {} %{}", pct, eta),
        "left" => format!("осталось {} из {}{}", left, n, eta),
        _ => format!("проверено {} из {}{}", d, n, eta),
    }
}

/// Обновить подсказку, меню трея и полоску прогресса на кнопке в панели задач.
#[cfg(not(feature = "journal-only"))]
fn refresh_tray(app: &tauri::AppHandle) {
    use tauri::Manager;
    let (sound, mode) = match app.try_state::<Arc<Core>>() {
        Some(c) => {
            let st = c.settings();
            (st.get("sound").bool_or(true), st.get("tray").get("progress").str_or("count"))
        }
        None => (true, "count".to_string()),
    };
    let (running, pct) = {
        let t = TRAY.lock().unwrap_or_else(|e| e.into_inner());
        (t.running, if t.total > 0 { (t.done * 100 / t.total).clamp(0, 100) as u64 } else { 0 })
    };
    if let Some(tray) = app.tray_by_id("main") {
        let en = english(app);
        let tip = format!("{} — {}", desktop_ui::title(en), tray_status(&mode, false, en));
        let _ = tray.set_tooltip(Some(tip.as_str()));
        if let Ok(menu) = tray_menu(app, sound, &mode, running) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    if let Some(w) = app.get_window("main") {
        use tauri::window::{ProgressBarState, ProgressBarStatus};
        let state = if running {
            ProgressBarState { status: Some(ProgressBarStatus::Normal), progress: Some(pct) }
        } else {
            ProgressBarState { status: Some(ProgressBarStatus::None), progress: None }
        };
        let _ = w.set_progress_bar(state);
    }
}

#[cfg(feature = "journal-only")]
fn refresh_tray(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(desktop_ui::title(english(app))));
        let sound = app.state::<Arc<Core>>().settings().get("sound").bool_or(true);
        if let Ok(menu) = tray_menu(app, sound, "", false) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

#[cfg(not(feature = "checking-only"))]
fn journal_menu<R: tauri::Runtime, M: tauri::Manager<R>>(app: &M, sound: bool) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{CheckMenuItem, Menu, MenuItem};
    let en = english(app);
    let show = MenuItem::with_id(app, "show", text(en, "Открыть журнал", "Open gradebook"), true, None::<&str>)?;
    let sound = CheckMenuItem::with_id(app, "sound", text(en, "Звуки", "Sounds"), true, sound, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", text(en, "Выход", "Quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&show, &sound, &quit])
}

#[cfg(feature = "journal-only")]
fn tray_menu<R: tauri::Runtime, M: tauri::Manager<R>>(app: &M, sound: bool, _: &str, _: bool) -> tauri::Result<tauri::menu::Menu<R>> {
    journal_menu(app, sound)
}

#[cfg(not(feature = "journal-only"))]
/// Меню значка: ход проверки, «Остановить», звук, как показывать прогресс, выход.
fn tray_menu<R: tauri::Runtime, M: tauri::Manager<R>>(app: &M, sound: bool, mode: &str, running: bool) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
    #[cfg(not(feature = "checking-only"))]
    if app.try_state::<Arc<Core>>().is_some_and(|core| !core.checking_enabled()) {
        return journal_menu(app, sound);
    }
    let en = english(app);
    let show = MenuItem::with_id(app, "show", text(en, "Открыть Evalvium", "Open Evalvium"), true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", tray_status(mode, true, en), false, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", text(en, "Остановить проверку", "Stop grading"), running, None::<&str>)?;
    let snd = CheckMenuItem::with_id(app, "sound", text(en, "Звуки", "Sounds"), true, sound, None::<&str>)?;
    let pm_count = CheckMenuItem::with_id(app, "pm_count", text(en, "Количеством: «проверено 5 из 12»", "Count: “5 of 12 graded”"), true, mode != "percent" && mode != "left", None::<&str>)?;
    let pm_percent = CheckMenuItem::with_id(app, "pm_percent", text(en, "Процентами: «проверено 42 %»", "Percent: “42% graded”"), true, mode == "percent", None::<&str>)?;
    let pm_left = CheckMenuItem::with_id(app, "pm_left", text(en, "Сколько осталось: «осталось 7 из 12»", "Remaining: “7 of 12 left”"), true, mode == "left", None::<&str>)?;
    let progress = Submenu::with_items(app, text(en, "Ход проверки в подсказке", "Grading progress"), true, &[&pm_count, &pm_percent, &pm_left])?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", text(en, "Выход", "Quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&show, &sep1, &status, &stop, &sep2, &snd, &progress, &sep3, &quit])
}

/// Команда меню трея меняет настройку так же, как интерфейс, и сообщает об этом окну.
fn tray_setting(app: &tauri::AppHandle, patch: engine::json::Json) {
    use tauri::Manager;
    if let Some(core) = app.try_state::<Arc<Core>>() {
        let core = core.inner().clone();
        let payload = engine::json::Json::obj().with("settings", patch).to_string();
        let _ = engine::api::dispatch(&core, "set_settings", &payload);
        let _ = app.emit("settings_changed", "{}".to_string());
    }
    refresh_tray(app);
}

/// Значок в трее: щелчок — открыть окно; меню — ход проверки, звук, выход.
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::Manager;
    let (sound, mode) = match app.try_state::<Arc<Core>>() {
        Some(c) => {
            let st = c.settings();
            (st.get("sound").bool_or(true), st.get("tray").get("progress").str_or("count"))
        }
        None => (true, "count".to_string()),
    };
    let menu = tray_menu(app, sound, &mode, false)?;
    let title = desktop_ui::title(english(app));
    let mut b = TrayIconBuilder::with_id("main").tooltip(title).menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.on_menu_event(|app, ev| match ev.id().as_ref() {
        "show" => show_main(app),
        #[cfg(not(feature = "journal-only"))]
        "stop" => {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                let core = core.inner().clone();
                let run_id = TRAY.lock().unwrap_or_else(|e| e.into_inner()).run_id;
                let payload = engine::json::Json::obj().with("run_id", run_id).to_string();
                let _ = tauri::async_runtime::spawn_blocking(move || engine::api::dispatch(&core, "cancel_check", &payload));
            }
        }
        "sound" => {
            let on = app.try_state::<Arc<Core>>().map(|c| c.settings().get("sound").bool_or(true)).unwrap_or(true);
            tray_setting(app, engine::json::Json::obj().with("sound", !on));
        }
        #[cfg(not(feature = "journal-only"))]
        "pm_count" | "pm_percent" | "pm_left" => {
            let m = ev.id().as_ref().trim_start_matches("pm_").to_string();
            tray_setting(app, engine::json::Json::obj().with("tray", engine::json::Json::obj().with("progress", m)));
        }
        "quit" => {
            QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
            #[cfg(not(feature = "journal-only"))]
            engine::llamacpp::stop_all();
            app.exit(0);
        }
        _ => {}
    })
    .on_tray_icon_event(|tray, ev| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            show_main(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}
