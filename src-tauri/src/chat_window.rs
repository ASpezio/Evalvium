use crate::engine::{
    self,
    core::Core,
    json::{self, Json},
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use tauri::{webview::WebviewBuilder, window::WindowBuilder, AppHandle, Emitter, Manager, PhysicalPosition, State, Webview, WebviewUrl};
use tauri_plugin_dialog::DialogExt;

#[cfg_attr(not(windows), allow(dead_code))]
#[path = "chat_mic_permission.rs"]
mod mic_permission;
#[cfg(windows)]
use mic_permission::{trusted_origin, Decision};
use mic_permission::{mic_action, Gate, Preference};

// Store only a DPAPI-protected fixed marker in the *local application* profile,
// outside the journal/transfer/backup database. Neither audio nor device IDs go here.
fn mic_preference_path(window: &Webview) -> Result<std::path::PathBuf, String> {
    window
        .path()
        .app_local_data_dir()
        .map(|p| p.join("chat-microphone-v1.dpapi"))
        .map_err(|_| "Недоступны локальные настройки микрофона".into())
}
fn mic_preference(window: &Webview) -> Preference {
    use std::io::Read;
    if !cfg!(windows) || engine::enterprise::portable() {
        return Preference::Ask;
    }
    let Ok(path) = mic_preference_path(window) else {
        return Preference::Ask;
    };
    let Ok(file) = std::fs::File::open(path) else {
        return Preference::Ask;
    };
    let mut blob = Vec::new();
    if file.take(8193).read_to_end(&mut blob).is_err() || blob.len() > 8192 {
        return Preference::Ask;
    }
    match engine::crypto::unprotect_key(&blob).as_deref() {
        Some(b"pv.chat.microphone:pending:v1") => Preference::Pending,
        Some(b"pv.chat.microphone:granted:v1") => Preference::Remembered,
        _ => Preference::Ask,
    }
}
fn save_mic_preference(window: &Webview, pref: Preference) -> Result<(), String> {
    if !cfg!(windows) || engine::enterprise::portable() {
        return Err("Сохранение разрешения доступно в приложении Windows".into());
    }
    let path = mic_preference_path(window)?;
    if pref == Preference::Ask {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Не удалось удалить сохранённое разрешение".into()),
        };
    }
    let marker: &[u8] = if pref == Preference::Pending {
        b"pv.chat.microphone:pending:v1"
    } else {
        b"pv.chat.microphone:granted:v1"
    };
    let protected =
        engine::crypto::protect_key(marker).ok_or("Windows не удалось защитить настройку")?;
    std::fs::create_dir_all(path.parent().ok_or("Нет папки настроек")?)
        .and_then(|_| std::fs::write(path, protected))
        .map_err(|_| "Не удалось сохранить разрешение микрофона".into())
}

#[path = "chat_layout.rs"]
mod layout;
use layout::{current,visible,raw_generation,present,resume_main,destroy_locked};
pub(crate) use layout::{host_hidden,host_shown,host_focus_lost,request_close,shutdown_main};

const LABEL: &str = "assistant-chat";
pub const FLOAT: &str = "assistant-chat-window";
const METHODS: &[&str] = &[
    "chat_history_new",
    "chat_history_get",
    "chat_history_list",
    "chat_history_rename",
    "chat_history_fork",
    "chat_history_delete",
    "chat_history_clear",
    "chat_prefs_get",
    "chat_send_trust_reset",
    "chat_prefs_set",
    "chat_stt_get",
    "chat_stt_set",
    "chat_entities_search",
    "chat_attach_remove",
    "chat_attachment_preview",
    "chat_attachment_pdf_text",
    "chat_prepare_send",
    "chat_send",
    "chat_cancel",
    "chat_run_get",
    "chat_action_confirm",
    "chat_action_edit",
    "chat_action_from_message",
    "chat_plan_cancel",
    "chat_action_reject",
];
#[derive(Default)]
pub struct Shell {
    placement: Mutex<()>,
    showing: AtomicBool,
    presented: AtomicBool,
    host_main: AtomicBool,
    close_requested: AtomicU64,
    closing: AtomicBool,
    generation: AtomicU64,
    capture_epoch: AtomicU64,
    contexts: Mutex<Vec<Json>>,
    theme: Mutex<Json>,
    drop_paths: Mutex<Vec<String>>,
    mic_gate: Mutex<Arc<Mutex<Gate>>>,
    // One readiness token per WebView. A delayed callback from an old window cannot arm a new one.
    mic_ready: Mutex<Arc<AtomicU8>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mic_consent: AtomicBool,
    stt_busy: Mutex<bool>,
    import_path: Mutex<Option<String>>,
    review_voice: Mutex<Option<(String,bool)>>,
}
#[cfg(target_os = "linux")]
static CHAT_CONTEXT: Mutex<Option<tempfile::TempDir>> = Mutex::new(None);
#[cfg(target_os = "linux")]
fn chat_context_dir() -> Result<std::path::PathBuf, String> {
    let mut slot = CHAT_CONTEXT.lock().map_err(|e|e.to_string())?;
    if slot.is_none() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::Builder::new().prefix("pv-chat-")
            .permissions(std::fs::Permissions::from_mode(0o700)).tempdir().map_err(|e|e.to_string())?;
        *slot = Some(temp);
    }
    Ok(slot.as_ref().unwrap().path().to_owned())
}
#[cfg(target_os = "linux")]
pub(crate) fn clean_context() {
    if let Ok(mut slot) = CHAT_CONTEXT.lock() { slot.take(); }
}

fn access(core: &Core) -> Result<(), String> {
    if !core.checking_enabled() {
        return Err("Чат недоступен в режиме журнала".into());
    }
    if engine::vault::is_locked() {
        return Err("Данные заблокированы".into());
    }
    Ok(())
}
fn from(window: &Webview, label: &str) -> Result<(), String> {
    if window.label() != label || (label=="main" && !crate::main_caller(window)) {
        return Err("Команда недоступна в этом окне".into());
    }
    let url = window.url().map_err(|e| e.to_string())?;
    let trusted = crate::local_app_origin(&url);
    if !trusted || (label == LABEL && url.path() != "/chat.html") {
        return Err("Недоверенная страница".into());
    }
    Ok(())
}
// A review comment is a separate, one-use delivery and must use the
// existing local speech service only. No Web Speech, external consent, redirects,
// or key exposure are allowed for this route.
fn review_voice_local(url:&str)->bool {
    engine::llm::http_origin(url).is_some_and(|(scheme,host,_)|
        scheme=="http" && matches!(host.as_str(),"localhost"|"127.0.0.1"|"::1"))
        && ["http://localhost:","http://127.0.0.1:","http://[::1]:"].iter().any(|prefix|url.starts_with(*prefix))
        && url.ends_with("/audio/transcriptions") && !url.contains(['@','?','#','\r','\n','\0'])
}
fn review_ticket(s:&str)->bool {s.len()==32 && s.bytes().all(|b|b.is_ascii_hexdigit())}
fn local_page(url: &tauri::Url) -> bool {
    crate::local_app_origin(url) && url.path() == "/chat.html"
}

#[tauri::command]
pub async fn chat_open(
    window: Webview,
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    shell: State<'_, Arc<Shell>>,
    context: String,
) -> Result<(), String> {
    from(&window, "main")?;
    access(&core)?;
    let c = json::parse(&context)?;
    let mode = c.get("mode").str_or("global");
    let section = c.get("section").str_or("");
    if !matches!(mode.as_str(), "global" | "prepare" | "review")
        || !matches!(section.as_str(), "" | "history" | "stt" | "review_voice")
        || context.len() > 16_384
    {
        return Err("Недопустимый контекст".into());
    }
    if section=="review_voice" && (mode!="global" || !c.get("refs").as_arr().is_empty() || !review_ticket(&c.get("ticket").str_or(""))) {
        return Err("Недопустимый запрос голосового комментария".into());
    }
    let _placement=shell.placement.lock().unwrap();access(&core)?;
    if shell.closing.load(Ordering::Acquire){return Err("Приложение закрывается".into());}
    if section=="review_voice" {
        *shell.review_voice.lock().unwrap()=Some((c.get("ticket").str_or(""),false));
    }
    {
        let mut q = shell.contexts.lock().unwrap();
        if q.len() >= 8 {
            q.remove(0);
        }
        q.push(c);
    }
    let dock=core.settings().get("chat_layout").as_str()!=Some("window");
    if let Some(w)=app.get_webview(LABEL){
        let dock=if shell.presented.load(Ordering::Acquire){w.window().label()=="main"}else{dock};
        return present(&w,dock,&shell);
    }
    let builder=WindowBuilder::new(&app,FLOAT)
        .title(crate::desktop_ui::chat_title(crate::english(&app)))
        .inner_size(900.,720.).min_inner_size(420.,440.).center().visible(false);
    #[cfg(windows)]
    let builder=builder.transparent(true);
    let host=builder.build().map_err(|e|e.to_string())?;
    let session=shell.generation.fetch_add(1,Ordering::AcqRel)+1;
    let gate = Arc::new(Mutex::new(Gate::default()));
    let ready = Arc::new(AtomicU8::new(0));
    let builder=WebviewBuilder::new(LABEL,WebviewUrl::App("chat.html".into()))
        .initialization_script(format!("Object.defineProperty(window,'__PV_CHAT_SESSION',{{value:{session}}});"))
        .on_navigation(local_page)
        .on_new_window(|_,_|tauri::webview::NewWindowResponse::Deny);
    #[cfg(windows)]
    let builder=builder.transparent(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let builder = {
        use tauri::webview::{PermissionKind, PermissionResponse};
        let permit = gate.clone();
        let core = core.inner().clone();
        shell.mic_consent.store(false, Ordering::Release);
        // No iframe or remote content in chat CSP; single local navigation,
        // new windows denied. The callback belongs only to THIS WebView.
        #[cfg(target_os = "macos")]
        let builder = builder.incognito(true);
        // Linux custom schemes belong to the shared GTK WebContext. Wry
        // incognito() replaces that context after Tauri registers tauri://
        // and ipc://, leaving later chat views blank. Isolate chat in its own
        // private per-process context; reuse it for dock/undock/reopen.
        #[cfg(target_os = "linux")]
        let builder = builder.data_directory(chat_context_dir()?);
        builder.on_permission_request(move |view, kind| {
            if view.label() != LABEL || !matches!(kind, PermissionKind::Microphone) || access(&core).is_err() {
                return PermissionResponse::Deny;
            }
            if permit.lock().is_ok_and(|mut g| g.request(Instant::now(), true, true) == mic_permission::Decision::AllowOnce) {
                PermissionResponse::Allow
            } else {
                PermissionResponse::Deny
            }
        })
    };
    #[cfg(windows)]
    let builder = if let Some(browser)=engine::enterprise::browser(){builder.data_directory(browser.join("chat"))}else{builder};
    let size=match host.inner_size(){Ok(s)=>s,Err(e)=>{let _=host.destroy();return Err(e.to_string());}};
    let w=match host.add_child(builder,PhysicalPosition::new(0,0),size){
        Ok(w)=>w,Err(e)=>{let _=host.destroy();return Err(e.to_string());}
    };
    if let Err(e)=access(&core){destroy_locked(&app,&shell);return Err(e);}
    // Bind the permit to this particular WebView, not just its reusable label.
    *shell.mic_gate.lock().unwrap() = gate.clone();
    *shell.mic_ready.lock().unwrap() = ready.clone();
    #[cfg(windows)]
    {
        mic_handler(&w, gate, ready.clone(), core.inner().clone());
        // A callback that never executes is also a registration failure.
        let watchdog = ready.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            let _ = watchdog.compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire);
        });
    }
    #[cfg(target_os = "macos")]
    ready.store(1, Ordering::Release);
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{SettingsExt, WebViewExt};
        let installed = ready.clone();
        if w.with_webview(move |platform| {
            if let Some(settings) = WebViewExt::settings(&platform.inner()) {
                settings.set_enable_media_stream(true);
                installed.store(1, Ordering::Release);
            } else { installed.store(2, Ordering::Release); }
        }).is_err() { ready.store(2, Ordering::Release); }
    }
    let owner = app.clone();
    w.on_webview_event(move |event| {
        if let tauri::WebviewEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
            let state = owner.state::<Arc<Shell>>();
            if current(&state,session).is_err(){return;}
            let mut list = state.drop_paths.lock().unwrap();
            list.clear();
            list.extend(
                paths
                    .iter()
                    .take(24)
                    .filter(|p| p.is_file())
                    .map(|p| p.to_string_lossy().to_string()),
            );
        }
    });
    present(&w,dock,&shell)
}

#[cfg(windows)]
fn mic_handler(
    window: &Webview,
    permit: Arc<Mutex<Gate>>,
    ready: Arc<AtomicU8>,
    core: Arc<Core>,
) {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, PermissionRequestedEventHandler};
    use windows::core::Interface;
    let callback_ready = ready.clone();
    // with_webview schedules work on the UI thread; it does not prove that the COM handler was installed.
    // The UI can keep using text while waiting; only the callback is allowed to mark the microphone ready.
    let queued = window.with_webview(move |platform| unsafe {
        let installed = if let Ok(view) = platform.controller().CoreWebView2() {
            let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    // Default-deny even if retrieving type or origin fails below.
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    // Older WebViews that cannot promise no profile persistence stay denied.
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND(0);
                    args.PermissionKind(&mut kind)?;
                    let mut uri = windows::core::PWSTR::null();
                    args.Uri(&mut uri)?;
                    let origin = webview2_com::take_pwstr(uri);
                    if access(&core).is_ok() {
                        // Wry IPC and choosing a speech mode can consume Chromium's
                        // transient user gesture. The verified control arms before
                        // getUserMedia; native focus loss cancels that one-shot.
                        let decision = permit
                            .lock()
                            .map(|mut g| {
                                g.request(
                                    Instant::now(),
                                    kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
                                    trusted_origin(&origin),
                                )
                            })
                            .unwrap_or(Decision::Deny);
                        match decision {
                            Decision::Deny => (),
                            Decision::Prompt => {
                                args.SetState(COREWEBVIEW2_PERMISSION_STATE_DEFAULT)?
                            }
                            // Only THIS permission event. Windows/user policy and device availability still apply.
                            Decision::AllowOnce => {
                                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?
                            }
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            view.add_PermissionRequested(&handler, &mut token).is_ok()
        } else {
            false
        };
        let _ = callback_ready.compare_exchange(
            0,
            if installed { 1 } else { 2 },
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    });
    if queued.is_err() {
        ready.store(2, Ordering::Release);
    }
}

// Main-window cancellation is ticket-specific: moving to another submission
// does not cancel unrelated chat speech or keep recording into a stale grade.
#[tauri::command]
pub async fn chat_review_voice_cancel(window: Webview,shell: State<'_,Arc<Shell>>,ticket:String)->Result<(),String> {
    from(&window,"main")?;
    if !review_ticket(&ticket){return Err("Недопустимый код запроса".into());}
    let canceled={
        let mut pending=shell.review_voice.lock().unwrap();
        if pending.as_ref().is_some_and(|(id,_)|id==&ticket){*pending=None;true}else{false}
    };
    if canceled {
        shell.contexts.lock().unwrap().retain(|c|c.get("ticket").as_str()!=Some(ticket.as_str()));
        shell.capture_epoch.fetch_add(1,Ordering::AcqRel);
        let app=window.app_handle().clone();
        let _=tauri::async_runtime::spawn_blocking(move||{
            if let Some(chat)=app.get_webview(LABEL){let _=chat.eval(&format!("window.PvChatHost?.cancelReviewVoice('{}')",ticket));}
        }).await;
    }
    Ok(())
}

#[tauri::command]
pub fn chat_theme(
    window: Webview,
    shell: State<'_, Arc<Shell>>,
    theme: String,
) -> Result<(), String> {
    from(&window, "main")?;
    if theme.len() > 12000 {
        return Err("Слишком большая тема".into());
    }
    *shell.theme.lock().unwrap() = json::parse(&theme)?;
    Ok(())
}

// A whitelist rather than the profile: provider keys and unrelated student
// settings must never enter the chat's secondary webview.
fn chat_sound_settings(core: &Core) -> Json {
    let st = core.settings();
    let mut result = Json::obj();
    for key in ["sound", "sound_volume", "sound_pack", "sound_scheme", "sound_events", "sound_bindings", "sound_library"] {
        let v = st.get(key);
        if !matches!(v, Json::Null) { result.set(key, v.clone()); }
    }
    result
}

#[tauri::command]
pub async fn chat_bridge(
    window: Webview,
    core: State<'_, Arc<Core>>,
    shell: State<'_, Arc<Shell>>,
    method: String,
    payload: String,
    session:u64,
) -> Result<String, String> {
    from(&window, LABEL)?;
    current(&shell,session)?;
    if method == "close" {
        let _p=shell.placement.lock().unwrap();current(&shell,session)?;
        destroy_locked(window.app_handle(),&shell);
        return Ok("{}".into());
    }
    access(&core)?;
    if payload.len() > 1024 * 1024 {
        return Err("Слишком большой запрос чата".into());
    }
    let p = json::parse(&payload)?;
    if method=="review_voice_begin" || method=="review_voice_cancel" || method=="review_voice_return" {
        let ticket=p.get("ticket").str_or("");
        let _placement=shell.placement.lock().unwrap();current(&shell,session)?;access(&core)?;
        let mut pending=shell.review_voice.lock().unwrap();
        if pending.as_ref().map(|(x,_)|x.as_str())!=Some(ticket.as_str()) {
            return Err("Запрос голосового комментария устарел".into());
        }
        if method=="review_voice_begin" {
            let settings=core.settings();
            let stt=settings.get("chat_stt");let url=stt.get("url").str_or("");let model=stt.get("model").str_or("");
            if stt.get("mode").as_str()!=Some("api") || !review_voice_local(&url) || model.is_empty() || model.len()>256 {
                return Ok(Json::obj().with("configured",false).to_string());
            }
            if let Some((_,active))=pending.as_mut(){*active=true;}
            return Ok(Json::obj().with("configured",true).with("url",url).with("model",model).to_string());
        }
        if method=="review_voice_return" {
            if !pending.as_ref().is_some_and(|(_,active)|*active){return Err("Распознавание не запущено".into());}
            let text=p.get("text").str_or("");
            if !p.get("confirmed").bool_or(false) || text.trim().is_empty() || text.len()>80_000 {return Err("Комментарий не подтверждён".into());}
            let event=Json::obj().with("ticket",ticket).with("text",text);
            window.app_handle().emit_to("main","review_voice_result",event.to_string()).map_err(|e|e.to_string())?;
        }
        *pending=None;drop(pending);
        shell.capture_epoch.fetch_add(1,Ordering::AcqRel);
        if !p.get("keep_chat").bool_or(false) {
            if window.window().label()=="main" {resume_main(&window,&shell)?;}
            else if let Some(main)=window.app_handle().get_window("main"){let _=main.set_focus();}
        }
        return Ok("{}".into());
    }
    if method == "place" {
        let mode=p.get("layout").as_str().ok_or("Выберите расположение чата")?;
        if !matches!(mode,"docked"|"window"){return Err("Неизвестное расположение чата".into());}
        let _placement=shell.placement.lock().unwrap();current(&shell,session)?;access(&core)?;
        let was_docked=window.window().label()=="main";
        present(&window,mode=="docked",&shell)?;
        if let Err(e)=engine::chat::set_layout(&core,mode){let _=present(&window,was_docked,&shell);return Err(e);}
        let _=window.app_handle().emit_to("main","assistant_layout",Json::from(mode).to_string());
        return Ok(Json::obj().with("layout",mode).to_string());
    }
    if method=="back" {
        if window.window().label()!="main"{return Err("Диалог уже в отдельном окне".into());}
        let _placement=shell.placement.lock().unwrap();current(&shell,session)?;access(&core)?;
        resume_main(&window,&shell)?;
        return Ok("{}".into());
    }
    if method == "shell" {
        return Ok(Json::obj()
            .with(
                "contexts",
                Json::Arr(std::mem::take(&mut *shell.contexts.lock().unwrap())),
            )
            .with("close_requested",shell.close_requested.swap(0,Ordering::AcqRel)==session && window.window().label()==FLOAT)
            .with("layout", if window.window().label()=="main"{"docked"}else{"window"})
            // Только одноразовый UIA-прогон GitHub: запрос без данных не даёт прав и не меняет профиль.
            .with("probe_isolation",cfg!(windows) &&
                std::env::var("PV_QA_CHAT_PRINCIPAL").as_deref()==Ok("1") &&
                std::env::var("GITHUB_ACTIONS").as_deref()==Ok("true") &&
                std::env::var("RUNNER_ENVIRONMENT").as_deref()==Ok("github-hosted"))
            .with("platform", std::env::consts::OS)
            .with("mic_can_remember", cfg!(windows) && !engine::enterprise::portable())
            .with("ui_language", if core.settings().get("ui_language").as_str()==Some("en") { "en" } else { "ru" })
            .with("theme", shell.theme.lock().unwrap().clone())
            .with("sound", chat_sound_settings(&core))
            .with("has_drop", !shell.drop_paths.lock().unwrap().is_empty())
            .with(
                "mic_state",
                shell.mic_ready.lock().unwrap().load(Ordering::Acquire) as i64,
            )
            .to_string());
    }
    if method == "chat_sound_settings" {
        return Ok(chat_sound_settings(&core).to_string());
    }
    if method == "sound_read" {
        // Only current sound bindings used by the chat. No generic settings,
        // filesystem paths, uploaded data or sound generation are exposed.
        let event = p.get("event").str_or("");
        let ext = p.get("ext").str_or("");
        let st = core.settings();
        if !matches!(event.as_str(), "batch" | "error")
            || !matches!(ext.as_str(), "wav" | "mp3" | "ogg")
            || st.get("sound_bindings").get(&event).str_or("") != format!("file:{ext}")
        {
            return Err("Звук не назначен текущему событию".into());
        }
        let sound = Json::obj().with("event", event).with("ext", ext);
        return engine::api::dispatch(core.inner(), "sound_read", &sound.to_string());
    }
    if method == "theme_font" {
        // This read-only endpoint accepts a role, never a caller-selected file.
        // Return only an imported font currently selected in the main window.
        use std::{fs, io::Read, path::Path};
        let settings = core.settings();
        let field = match p.get("role").str_or("").as_str() {
            "ui" => "font_ui",
            "head" => "font_head",
            _ => return Err("Неизвестное назначение шрифта".into()),
        };
        let name = settings.get(field).str_or("");
        let file = settings
            .get("custom_fonts")
            .as_arr()
            .iter()
            .find(|f| !name.is_empty() && f.get("id").str_or("") == name)
            .map(|f| f.get("file").str_or(""))
            .unwrap_or_default();
        let ext = Path::new(&file)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if file.is_empty()
            || file.contains(['/', '\\', ':'])
            || file.contains("..")
            || !matches!(ext.as_str(), "woff" | "woff2" | "ttf" | "otf")
        {
            return Err("Шрифт не выбран".into());
        }
        let dir = fs::canonicalize(core.data_dir.join("fonts")).map_err(|e| e.to_string())?;
        let path = dir.join(file);
        if !fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_file()
            || fs::canonicalize(&path).map_err(|e| e.to_string())?.parent() != Some(dir.as_path())
        {
            return Err("Недоступный шрифт".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(25_000_001)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() > 25_000_000 {
            return Err("Неверный размер шрифта".into());
        }
        return Ok(Json::obj()
            .with("name", name)
            .with("b64", engine::api::b64(&bytes))
            .to_string());
    }
    if method == "mic_permission_get" {
        let pref = mic_preference(&window);
        return Ok(Json::obj()
            .with("can_remember", cfg!(windows)&&!engine::enterprise::portable())
            .with("remember", pref != Preference::Ask)
            .with("granted", pref == Preference::Remembered)
            .to_string());
    }
    if method == "mic_permission_set" {
        let remember = p
            .get("remember")
            .as_bool()
            .ok_or("Не указан режим разрешения микрофона")?;
        let owner = shell.mic_gate.lock().unwrap();
        let mut gate = owner.lock().unwrap();
        gate.clear();
        // A checkbox alone is not consent from Windows. Only mic_acquired can promote Pending.
        if !remember {
            save_mic_preference(&window, Preference::Ask)?;
        } else if mic_preference(&window) == Preference::Ask {
            save_mic_preference(&window, Preference::Pending)?;
        }
        return Ok("{}".into());
    }
    if method == "mic_acquired" {
        let id =
            u32::try_from(p.get("ticket").i64_or(-1)).map_err(|_| "Нет запроса к микрофону")?;
        let owner = shell.mic_gate.lock().unwrap();
        let mut gate = owner.lock().unwrap();
        if gate.acquired(id, Instant::now()) && mic_preference(&window) == Preference::Pending {
            save_mic_preference(&window, Preference::Remembered)?;
        }
        return Ok("{}".into());
    }
    if method == "mic_arm" {
        if shell.mic_ready.lock().unwrap().load(Ordering::Acquire) != 1 {
            return Err("Микрофон недоступен: не удалось установить защиту окна".into());
        }
        let owner = shell.mic_gate.lock().unwrap().clone();
        let epoch = owner.lock().unwrap().focus_epoch();
        if !mic_action(&p.get("action").str_or(""))
            || !shell.showing.load(Ordering::Acquire)
            || window.window().is_minimized().unwrap_or(true)
            || !window.window().is_visible().unwrap_or(false)
            || !window.window().is_focused().unwrap_or(false)
        {
            return Err("Нажмите микрофон в активном окне диалога".into());
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let (epoch, choice) = {
            if !shell.mic_consent.load(Ordering::Acquire) {
                use tauri_plugin_dialog::MessageDialogButtons;
                let en = crate::english(window.app_handle());
                let prompt = window.dialog().message(crate::text(en,
                    "Разрешить микрофон для диктовки и проверки устройства в этом диалоге? Запись начнётся только по вашему действию.",
                    "Allow the microphone for dictation and device testing in this chat? Recording starts only when you request it."))
                    .title(crate::text(en, "Микрофон", "Microphone")).parent(&window.window())
                    .buttons(MessageDialogButtons::OkCancelCustom(crate::text(en,"Разрешить","Allow").into(),crate::text(en,"Отмена","Cancel").into()));
                if !tauri::async_runtime::spawn_blocking(move || prompt.blocking_show()).await.map_err(|e|e.to_string())? {
                    return Err(crate::text(en,"Доступ к микрофону не разрешён","Microphone access was not allowed").into());
                }
                current(&shell,session)?;
                access(&core)?;
                // GTK or AppKit may not have restored focus yet. Preserve consent
                // for this chat, never the unconsumed request to start recording.
                shell.mic_consent.store(true, Ordering::Release);
                if !visible(&window,&shell) || !window.window().is_focused().unwrap_or(false) {
                    return Err(crate::text(en,"Нажмите микрофон в активном диалоге","Click the microphone in the active chat").into());
                }
                (owner.lock().unwrap().focus_epoch(), Preference::Remembered)
            } else { (epoch, Preference::Remembered) }
        };
        #[cfg(windows)]
        let choice = mic_preference(&window);
        let mut gate = owner.lock().unwrap();
        if gate.focus_epoch() != epoch {
            return Err("Окно потеряло фокус: нажмите микрофон ещё раз".into());
        }
        let id = gate.arm(choice, Instant::now());
        return Ok(Json::obj().with("ticket", i64::from(id)).with("capture_epoch",shell.capture_epoch.load(Ordering::Acquire) as i64).to_string());
    }
    let core = core.inner().clone();
    let worker=shell.inner().clone();
    if method == "confirm_import" {
        let path = shell
            .import_path
            .lock()
            .unwrap()
            .take()
            .ok_or("Сначала выберите файл истории")?;
        let p = Json::obj()
            .with("path", path)
            .with("confirmed", p.get("confirmed").clone())
            .with("mode", p.get("mode").clone())
            .with("preview_token", p.get("preview_token").clone());
        return tauri::async_runtime::spawn_blocking(move || {
            let _p=worker.placement.lock().unwrap();current(&worker,session)?;access(&core)?;
            engine::chat::dispatch(&core, "chat_import_apply", &p.to_string())
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if method == "pick_files"
        || method == "take_drop"
        || method == "pick_export"
        || method == "pick_import"
    {
        let paths = if method == "take_drop" {
            std::mem::take(&mut *shell.drop_paths.lock().unwrap())
        } else if method == "pick_export" {
            let ext = p.get("format").str_or("md");
            if !matches!(ext.as_str(), "json" | "md" | "docx") {
                return Err("Неизвестный формат".into());
            }
            let en = crate::english(window.app_handle());
            let picker = window
                .dialog()
                .file()
                .set_title(crate::text(en,"Сохранить диалог","Save chat"))
                .set_file_name(format!("{}.{ext}",crate::text(en,"Диалог","Chat")))
                .add_filter(&ext, &[ext.as_str()]);
            tauri::async_runtime::spawn_blocking(move || picker.blocking_save_file())
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter_map(|x| x.into_path().ok())
                .map(|x| x.to_string_lossy().to_string())
                .collect()
        } else {
            let en = crate::english(window.app_handle());
            let picker = window
                .dialog()
                .file()
                .set_title(if method == "pick_import" {
                    crate::text(en,"Выберите архив истории","Choose a chat history archive")
                } else {
                    crate::text(en,"Прикрепить файлы к диалогу","Attach files to chat")
                });
            let single = method == "pick_import";
            tauri::async_runtime::spawn_blocking(move || {
                if single {
                    picker.blocking_pick_file().into_iter().collect()
                } else {
                    picker.blocking_pick_files().unwrap_or_default()
                }
            })
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter_map(|x| x.into_path().ok())
            .map(|x| x.to_string_lossy().to_string())
            .collect()
        };
        current(&shell,session)?;
        if paths.is_empty() {
            return Ok("{}".into());
        }
        access(&core)?;
        let (m, p) = if method == "pick_export" {
            (
                "chat_export",
                Json::obj()
                    .with("thread_id", p.get("thread_id").clone())
                    .with("format", p.get("format").clone())
                    .with("include_files", p.get("include_files").clone())
                    .with("path", paths[0].as_str()),
            )
        } else if method == "pick_import" {
            // Path held on the native side until a distinct confirmation.
            let query = Json::obj().with("path", paths[0].as_str()).to_string();
            let r = tauri::async_runtime::spawn_blocking(move || {
                let _p=worker.placement.lock().unwrap();current(&worker,session)?;access(&core)?;
            engine::chat::dispatch(&core, "chat_import_preview", &query)
            })
            .await
            .map_err(|e| e.to_string())??;
            let mut selected=shell.import_path.lock().unwrap();current(&shell,session)?;*selected=Some(paths[0].clone());
            return Ok(r);
        } else {
            (
                "chat_attach",
                Json::obj()
                    .with("thread_id", p.get("thread_id").clone())
                    .with("paths", paths),
            )
        };
        return tauri::async_runtime::spawn_blocking(move || {
            let _p=worker.placement.lock().unwrap();current(&worker,session)?;access(&core)?;
            engine::chat::dispatch(&core, m, &p.to_string())
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if !METHODS.contains(&method.as_str()) {
        return Err("Команда не входит в API чата".into());
    }
    tauri::async_runtime::spawn_blocking(move || {let _p=worker.placement.lock().unwrap();current(&worker,session)?;access(&core)?;engine::chat::dispatch(&core,&method,&payload)})
        .await
        .map_err(|e| e.to_string())?
}

// Raw binary IPC: no multi-megabyte JSON/base64 in the transport.
// Credentials are supplied per recording rather than being persisted in WebView storage.
#[tauri::command]
pub async fn chat_transcribe(
    window: Webview,
    core: State<'_, Arc<Core>>,
    shell: State<'_, Arc<Shell>>,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    from(&window, LABEL)?;
    access(&core)?;
    if shell.mic_ready.lock().unwrap().load(Ordering::Acquire) != 1 {
        return Err("Микрофон недоступен".into());
    }
    let session=raw_generation(&request);current(&shell,session)?;
    if !visible(&window,&shell){return Err("Диктовка закрыта вместе с окном чата".into());}
    let epoch=request.headers().get("x-chat-capture").and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<u64>().ok()).ok_or("Запись не подтверждена")?;
    if epoch!=shell.capture_epoch.load(Ordering::Acquire){return Err("Запись остановлена".into());}
    let worker_shell=shell.inner().clone();let worker_chat=window.clone();
    let body = match request.body() {
        tauri::ipc::InvokeBody::Raw(b) if b.len() <= 10 * 1024 * 1024 => b.clone(),
        _ => return Err("Ожидается аудиофайл до 10 МиБ".into()),
    };
    let get = |key: &str| {
        request
            .headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    let settings = core.settings();
    let stt = settings.get("chat_stt");
    let endpoint = stt.get("url").str_or("");
    let model = stt.get("model").str_or("");
    let key = stt.get("api_key").str_or("");
    if stt.get("mode").str_or("api") != "api"
        || endpoint != get("x-stt-url")
        || model != get("x-stt-model")
    {
        return Err("Настройки диктовки изменились: повторите запись".into());
    }
    let review_id=get("x-review-ticket");
    {
        let review=shell.review_voice.lock().unwrap();
        if !review_id.is_empty() || review.as_ref().is_some_and(|(_,active)|*active) {
            if !review.as_ref().is_some_and(|(id,active)|*active && id==&review_id) || !review_voice_local(&endpoint) {
                return Err("Для голосового комментария нужен подтверждённый локальный сервис распознавания".into());
            }
        }
    }
    let mime = get("x-stt-mime");
    let consent = get("x-stt-consent") == "yes";
    if body.is_empty() || body.len() > 10 * 1024 * 1024 {
        return Err("Аудиозапись пуста или превышает 10 МиБ".into());
    }
    let Some((scheme, host, _)) = engine::llm::http_origin(&endpoint) else {
        return Err("Некорректный адрес распознавания".into());
    };
    let loopback = host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !loopback && (!consent || scheme != "https") {
        return Err("Внешнее распознавание требует HTTPS и отдельного согласия".into());
    }
    if model.is_empty()
        || model.len() > 256
        || model.contains(['\r', '\n'])
        || key.len() > 8192
        || endpoint.len() > 2048
        || !endpoint.ends_with("/audio/transcriptions")
    {
        return Err("Проверьте адрес и модель STT".into());
    }
    let ext = match mime.split(';').next().unwrap_or("") {
        "audio/webm" => "webm",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/mp4" => "m4a",
        _ => return Err("Неподдерживаемый тип аудио".into()),
    };
    {
        let mut b = shell.stt_busy.lock().unwrap();
        if *b {
            return Err("Распознавание уже выполняется".into());
        }
        *b = true;
    }
    let result=tauri::async_runtime::spawn_blocking(move || -> Result<String,String> {
        use std::{io::Read,time::{SystemTime,UNIX_EPOCH}};
        let boundary=format!("proverka-{:x}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
        let mut multipart=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.{ext}\"\r\nContent-Type: {}\r\n\r\n",mime.split(';').next().unwrap_or("")).into_bytes();
        multipart.extend_from_slice(&body); multipart.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let agent=crate::model_transport::agent(!loopback, 10, None, None, 120);
        let mut url=endpoint;
        if url.starts_with("http://localhost:") {url=url.replacen("http://localhost:","http://127.0.0.1:",1);}
        let mut headers=vec![("Content-Type".into(),format!("multipart/form-data; boundary={boundary}"))];
        if !key.is_empty() { headers.push(("Authorization".into(),format!("Bearer {key}"))); }
        current(&worker_shell,session)?;
        if worker_shell.capture_epoch.load(Ordering::Acquire)!=epoch || !visible(&worker_chat,&worker_shell){return Err("Запись остановлена".into());}
        let response=crate::model_transport::send(&agent,"POST",&url,&[],&headers,Some(&multipart)).map_err(|_|"Сервис распознавания недоступен или отверг аудиозапись")?;
        if !response.status().is_success() {return Err("Распознавание не удалось".into());}
        let mut text=String::new(); response.into_body().into_reader().take(1024*1024+1).read_to_string(&mut text).map_err(|_|"Некорректный ответ STT")?;
        if text.len()>1024*1024 {return Err("Ответ STT слишком велик".into());}
        let transcript=json::parse(&text)?.get("text").str_or("");
        Ok(Json::obj().with("text",transcript).to_string())
    }).await;
    *shell.stt_busy.lock().unwrap() = false;
    access(&core)?;
    current(&shell,session)?;
    if shell.capture_epoch.load(Ordering::Acquire)!=epoch{return Err("Запись остановлена".into());}
    if !review_id.is_empty() && !shell.review_voice.lock().unwrap().as_ref().is_some_and(|(id,active)|*active && id==&review_id){
        return Err("Запрос голосового комментария устарел".into());
    }
    result.map_err(|e| e.to_string())?
}

pub fn invalidate(app: &AppHandle, core: &Core) {
    if access(core).is_ok() {
        return;
    }
    if let Some(shell)=app.try_state::<Arc<Shell>>(){
        let _p=shell.placement.lock().unwrap();
        if access(core).is_err() {destroy_locked(app,&shell);}
    }
}

#[tauri::command]
pub async fn chat_paste_image(
    window: Webview,
    shell:State<'_,Arc<Shell>>,
    core: State<'_, Arc<Core>>,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    from(&window, LABEL)?;
    access(&core)?;
    let session=raw_generation(&request);current(&shell,session)?;
    let worker=shell.inner().clone();
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(b) if b.len() <= 8 * 1024 * 1024 => b.clone(),
        _ => return Err("Ожидается изображение до 8 МиБ".into()),
    };
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return Err("Изображение превышает 8 МиБ".into());
    }
    let id = request
        .headers()
        .get("x-thread-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Из буфера поддерживается PNG; другие файлы прикрепите скрепкой".into());
    }
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        access(&core)?;
        let _p=worker.placement.lock().unwrap();current(&worker,session)?;
        engine::chat::store::stage_image(&core, &id, &bytes).map(|j| j.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod review_voice_tests {
    use super::*;
    #[test] fn review_comments_require_explicit_loopback_http() {
        for url in ["http://127.0.0.1:8000/v1/audio/transcriptions","http://localhost:9000/v1/audio/transcriptions","http://[::1]:8000/v1/audio/transcriptions"]{assert!(review_voice_local(url),"{url}");}
        for url in ["https://service.example/v1/audio/transcriptions","http://192.168.1.1:8000/v1/audio/transcriptions","http://localhost.evil:8000/v1/audio/transcriptions","http://localhost/v1/audio/transcriptions","http://localhost:8000/v1/audio/transcriptions?x","http://127.0.0.1:8000/other"]{assert!(!review_voice_local(url),"{url}");}
    }
}
