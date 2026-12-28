//! Жизненный цикл единственного WebView чата.
use super::*;

pub(super) fn current(shell: &Shell, id: u64) -> Result<(), String> {
    if id == 0
        || shell.generation.load(Ordering::Acquire) != id
        || shell.closing.load(Ordering::Acquire)
    {
        Err("Сеанс диалога закрыт".into())
    } else {
        Ok(())
    }
}
pub(super) fn visible(chat: &Webview, shell: &Shell) -> bool {
    let host = chat.window();
    shell.presented.load(Ordering::Acquire)
        && shell.showing.load(Ordering::Acquire)
        && host.is_visible().unwrap_or(false)
        && !host.is_minimized().unwrap_or(true)
}
pub(super) fn raw_generation(request: &tauri::ipc::Request<'_>) -> u64 {
    request
        .headers()
        .get("x-chat-generation")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}
// Права принадлежат WebView, не окну-хозяину. Переносится существующая страница:
// нет перезагрузки, передачи ключей, вложений или черновика между окнами.
// A failed preflight has not moved the WebView; the current dialog and its draft
// remain available. Once the native reparent starts, a Wry failure can remove
// the view from its host's registry, so that path still fails closed.
#[cfg(windows)]
enum PlacementError {
    BeforeMove(String),
    Broken(String),
}

#[cfg(windows)]
fn place_ui(chat: &Webview, dock: bool, shell: &Shell) -> Result<(), PlacementError> {
    use PlacementError::{BeforeMove, Broken};
    let app = chat.app_handle();
    let main = app
        .get_webview("main")
        .ok_or_else(|| BeforeMove("Нет главного интерфейса".into()))?;
    let floating = app
        .get_window(FLOAT)
        .ok_or_else(|| BeforeMove("Нет окна диалога".into()))?;
    let host = if dock {
        main.window()
    } else {
        floating.clone()
    };
    let old = chat.window();
    let same_host = old.label() == host.label();
    if same_host && visible(chat, shell) {
        host.set_focus().map_err(|e| BeforeMove(e.to_string()))?;
        return chat.set_focus().map_err(|e| BeforeMove(e.to_string()));
    }

    // Restore the destination before reading its client bounds. On Windows a
    // minimized HWND has a zero-sized client, and Wry's auto-resize ratios divide
    // by the current parent size. Do not bind a live view to those empty bounds.
    let was_visible = host.is_visible().map_err(|e| BeforeMove(e.to_string()))?;
    let target_size = (|| -> Result<_, String> {
        host.show().map_err(|e| e.to_string())?;
        host.unminimize().map_err(|e| e.to_string())?;
        let size = host.inner_size().map_err(|e| e.to_string())?;
        if size.width == 0 || size.height == 0 {
            return Err("Окно диалога ещё не восстановилось".into());
        }
        Ok(size)
    })();
    let size = match target_size {
        Ok(size) => size,
        Err(e) => {
            if !same_host && !was_visible {
                let _ = host.hide();
            }
            return Err(BeforeMove(e));
        }
    };

    shell.capture_epoch.fetch_add(1, Ordering::AcqRel);
    shell.presented.store(false, Ordering::Release);
    shell.showing.store(false, Ordering::Release);
    shell.mic_gate.lock().unwrap().lock().unwrap().clear();
    (|| -> tauri::Result<()> {
        // Disable the old parent's proportional resize before reparenting;
        // a queued resize/minimize must not apply its geometry to the new host.
        chat.set_auto_resize(false)?;
        chat.hide()?;
        if !same_host {
            chat.reparent(&host)?;
        }
        // После reparent Wry 0.57 в Windows может вернуть координаты дочернего
        // окна относительно прежнего родителя. set_size() применил бы их уже в
        // новом окне. set_bounds() явно задаёт положение и размер и обновляет
        // пропорции для последующего изменения размеров окна.
        chat.set_auto_resize(true)?;
        chat.set_bounds(tauri::Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: size.into(),
        })?;
        if dock {
            main.hide()?;
            floating.hide()?;
        } else {
            main.show()?;
        }
        chat.show()?;
        host.set_focus()?;
        chat.set_focus()?;
        Ok(())
    })()
    .map_err(|e| Broken(e.to_string()))?;
    shell.host_main.store(dock, Ordering::Release);
    shell.presented.store(true, Ordering::Release);
    shell.showing.store(true, Ordering::Release);
    Ok(())
}

#[cfg(windows)]
pub(super) fn present(chat: &Webview, dock: bool, shell: &Arc<Shell>) -> Result<(), String> {
    let app = chat.app_handle();
    // Runtime-wry's reparent holds the WebView's window-id mutex while waiting
    // for the GUI thread. WebView2 IPC/eval and resize traffic can arrive on that
    // same GUI thread during the move. Execute the entire Windows placement on
    // the GUI thread instead: reparent, visibility, and sizing are ordered, and
    // no worker holds that runtime mutex while waiting for the GUI event loop.
    // The calling command retains the shell placement lock; GUI callbacks must
    // never acquire it (host_hidden/host_shown only update flags and queue work).
    let result = {
        let chat = chat.clone();
        let shell = Arc::clone(shell);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(place_ui(&chat, dock, &shell));
        })
        .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|_| "Не удалось завершить перенос диалога".to_owned())?
    };

    match result {
        Ok(()) => Ok(()),
        Err(PlacementError::BeforeMove(e)) => {
            Err(format!("Не удалось изменить расположение чата: {e}"))
        }
        Err(PlacementError::Broken(e)) => {
            // Wry may have removed the child after a failed native reparent.
            // Do not retry the damaged handle. Leave the main interface usable.
            destroy_locked(app, shell);
            if let Some(main) = app.get_webview("main") {
                let _ = main.window().show();
                let _ = main.window().unminimize();
                let _ = main.set_focus();
            }
            let _ = app.emit_to("main", "assistant_shell_error", "{}");
            Err(format!("Не удалось изменить расположение чата: {e}"))
        }
    }
}
#[cfg(not(windows))]
pub(super) fn present(chat: &Webview, dock: bool, shell: &Shell) -> Result<(), String> {
    let app = chat.app_handle();
    let main = app.get_webview("main").ok_or("Нет главного интерфейса")?;
    let floating = app.get_window(FLOAT).ok_or("Нет окна диалога")?;
    let host = if dock {
        main.window()
    } else {
        floating.clone()
    };
    let old = chat.window();
    if old.label() == host.label() && visible(chat, shell) {
        host.set_focus().map_err(|e| e.to_string())?;
        return chat.set_focus().map_err(|e| e.to_string());
    }
    shell.capture_epoch.fetch_add(1, Ordering::AcqRel);
    shell.presented.store(false, Ordering::Release);
    shell.showing.store(false, Ordering::Release);
    shell.mic_gate.lock().unwrap().lock().unwrap().clear();
    let result = (|| -> tauri::Result<()> {
        if old.label() != host.label() {
            chat.reparent(&host)?;
        }
        chat.set_position(PhysicalPosition::new(0, 0))?;
        chat.set_size(host.inner_size()?)?;
        chat.set_auto_resize(true)?;
        if dock {
            floating.hide()?;
            main.hide()?;
        } else {
            main.show()?;
        }
        host.unminimize()?;
        host.show()?;
        chat.show()?;
        host.set_focus()?;
        chat.set_focus()?;
        Ok(())
    })();
    if let Err(e) = result {
        // Если платформе не удалось перенести представление, оставляем приложение доступным.
        // Wry после неудачного reparent может снять child из списка. Повторять перенос
        // такого объекта нельзя: полностью закрываем его и создаём новый лишь по кнопке.
        destroy_locked(app, shell);
        let _ = main.set_focus();
        let _ = app.emit_to("main", "assistant_shell_error", "{}");
        return Err(format!("Не удалось изменить расположение чата: {e}"));
    }
    shell.host_main.store(dock, Ordering::Release);
    shell.presented.store(true, Ordering::Release);
    shell.showing.store(true, Ordering::Release);
    Ok(())
}
pub(super) fn resume_main(chat: &Webview, shell: &Shell) -> Result<(), String> {
    let app = chat.app_handle();
    shell.capture_epoch.fetch_add(1, Ordering::AcqRel);
    shell.presented.store(false, Ordering::Release);
    shell.showing.store(false, Ordering::Release);
    shell.mic_gate.lock().unwrap().lock().unwrap().clear();
    chat.hide().map_err(|e| e.to_string())?;
    if let Some(main) = app.get_webview("main") {
        main.show().map_err(|e| e.to_string())?;
        let _ = main.window().set_focus();
        let _ = main.set_focus();
        let _ = app.emit_to("main", "assistant_returned", "{}");
    }
    Ok(())
}
// Callback GUI только меняет флаги: eval и reparent используют один внутренний
// mutex runtime-wry. Никогда не ждать этот mutex на GUI-потоке.
fn active_host(shell: &Shell, host: &str) -> bool {
    shell.presented.load(Ordering::Acquire)
        && (if shell.host_main.load(Ordering::Acquire) {
            "main"
        } else {
            FLOAT
        }) == host
}
fn schedule_hook(app: &AppHandle, shell: &Arc<Shell>, session: u64, closing: bool) {
    let app = app.clone();
    let shell = shell.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _p = shell.placement.lock().unwrap();
        if current(&shell, session).is_err() {
            return;
        }
        if let Some(chat) = app.get_webview(LABEL) {
            if closing {
                if chat.window().label() == FLOAT {
                    let _ = chat.eval("window.PvChatHost?.close()");
                }
            } else {
                let _ = chat.eval("window.PvChatHost?.hidden()");
            }
        }
    });
}
pub(crate) fn host_hidden(app: &AppHandle, host: &str) {
    if let Some(s) = app.try_state::<Arc<Shell>>() {
        if !active_host(&s, host) {
            return;
        }
        s.capture_epoch.fetch_add(1, Ordering::AcqRel);
        s.showing.store(false, Ordering::Release);
        s.mic_gate.lock().unwrap().lock().unwrap().clear();
        schedule_hook(app, s.inner(), s.generation.load(Ordering::Acquire), false);
    }
}
pub(crate) fn request_close(app: &AppHandle) {
    if let Some(s) = app.try_state::<Arc<Shell>>() {
        if !active_host(&s, FLOAT) {
            return;
        }
        let id = s.generation.load(Ordering::Acquire);
        s.close_requested.store(id, Ordering::Release);
        schedule_hook(app, s.inner(), id, true);
    }
}
pub(crate) fn host_shown(app: &AppHandle, host: &str) {
    if let Some(s) = app.try_state::<Arc<Shell>>() {
        if active_host(&s, host) {
            s.showing.store(true, Ordering::Release);
        }
    }
}
pub(crate) fn host_focus_lost(app: &AppHandle, host: &str) {
    if let Some(s) = app.try_state::<Arc<Shell>>() {
        if active_host(&s, host) {
            s.mic_gate.lock().unwrap().lock().unwrap().lost_focus();
        }
    }
}
pub(super) fn destroy_locked(app: &AppHandle, shell: &Shell) {
    shell.generation.fetch_add(1, Ordering::AcqRel);
    shell.close_requested.store(0, Ordering::Release);
    shell.capture_epoch.fetch_add(1, Ordering::AcqRel);
    shell.presented.store(false, Ordering::Release);
    shell.showing.store(false, Ordering::Release);
    shell.contexts.lock().unwrap().clear();
    shell.drop_paths.lock().unwrap().clear();
    *shell.import_path.lock().unwrap() = None;
    *shell.review_voice.lock().unwrap() = None;
    shell.mic_gate.lock().unwrap().lock().unwrap().clear();
    engine::chat::invalidate(&app.state::<Arc<Core>>());
    if let Some(chat) = app.get_webview(LABEL) {
        let _ = chat.close();
    }
    if let Some(float) = app.get_window(FLOAT) {
        let _ = float.destroy();
    }
    if let Some(main) = app.get_webview("main") {
        let _ = main.show();
    }
}

// Из callback главного потока только ставим запрет и планируем завершение. Не ждём
// placement на UI-потоке: reparent/create на рабочем потоке могут ждать этот же UI.
pub(crate) fn shutdown_main(app: AppHandle) {
    let shell = app.state::<Arc<Shell>>().inner().clone();
    if shell.closing.swap(true, Ordering::AcqRel) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _p = shell.placement.lock().unwrap();
        destroy_locked(&app, &shell);
        if let Some(main) = app.get_window("main") {
            let _ = main.destroy();
        }
    });
}
