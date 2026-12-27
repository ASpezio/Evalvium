//! Strings used by native desktop controls, outside the page's translation layer.
use crate::engine::core::Core;
use std::sync::Arc;
use tauri::{Manager, Runtime};

pub fn english<R: Runtime>(app: &impl Manager<R>) -> bool {
    app.try_state::<Arc<Core>>()
        .is_some_and(|c| c.settings().get("ui_language").as_str() == Some("en"))
}

pub fn text<'a>(en: bool, ru: &'a str, english: &'a str) -> &'a str {
    if en {
        english
    } else {
        ru
    }
}

pub fn title(en: bool) -> &'static str {
    if cfg!(feature = "journal-only") {
        text(en, "Evalvium — Журнал", "Evalvium — Gradebook")
    } else if cfg!(feature = "checking-only") {
        text(en, "Evalvium — Проверка", "Evalvium — Grading")
    } else {
        "Evalvium"
    }
}

#[cfg(not(feature = "journal-only"))]
pub fn chat_title(en: bool) -> &'static str {
    text(
        en,
        "Evalvium — Диалог с ИИ",
        "Evalvium — AI Chat",
    )
}

pub fn localize_windows(app: &tauri::AppHandle) {
    let en = english(app);
    if let Some(window) = app.get_window("main") {
        let _ = window.set_title(title(en));
    }
    #[cfg(not(feature = "journal-only"))]
    if let Some(window) = app.get_window(crate::chat_window::FLOAT) {
        let _ = window.set_title(chat_title(en));
    }
    #[cfg(target_os = "macos")]
    if let Ok(menu) = mac_menu(app, en) {
        let _ = app.set_menu(menu);
    }
}

#[cfg(target_os = "macos")]
fn mac_menu(app: &tauri::AppHandle, en: bool) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, PredefinedMenuItem as Item, Submenu};
    let label = |ru, english| Some(text(en, ru, english));
    let app_menu = Submenu::with_items(
        app,
        title(en),
        true,
        &[
            &Item::about(app, label("О программе", "About"), None)?,
            &Item::separator(app)?,
            &Item::hide(app, label("Скрыть", "Hide"))?,
            &Item::hide_others(app, label("Скрыть остальные", "Hide Others"))?,
            &Item::show_all(app, label("Показать все", "Show All"))?,
            &Item::separator(app)?,
            &Item::quit(app, label("Завершить", "Quit"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        text(en, "Правка", "Edit"),
        true,
        &[
            &Item::undo(app, label("Отменить", "Undo"))?,
            &Item::redo(app, label("Повторить", "Redo"))?,
            &Item::separator(app)?,
            &Item::cut(app, label("Вырезать", "Cut"))?,
            &Item::copy(app, label("Копировать", "Copy"))?,
            &Item::paste(app, label("Вставить", "Paste"))?,
            &Item::select_all(app, label("Выбрать всё", "Select All"))?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        text(en, "Окно", "Window"),
        true,
        &[
            &Item::minimize(app, label("Свернуть", "Minimize"))?,
            &Item::close_window(app, label("Закрыть", "Close"))?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &edit, &window])
}

// Some Linux desktops have no notification area. A successfully allocated
// AppIndicator is not proof that the desktop is actually displaying its icon.
#[cfg(target_os = "linux")]
pub fn tray_supported() -> bool {
    let watcher = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.NameHasOwner",
            "org.kde.StatusNotifierWatcher",
        ])
        .output()
        .is_ok_and(|r| r.status.success() && r.stdout == b"(true,)\n");
    if !watcher {
        return false;
    }
    // These are the same fixed system sonames used by tray-icon. Without
    // either library the dependency panics instead of returning an error.
    ["libayatana-appindicator3.so.1", "libappindicator3.so.1"]
        .iter()
        .any(|name| {
            // SAFETY: resolve only the standard desktop libraries from the OS loader.
            unsafe { libloading::Library::new(*name) }.is_ok()
        })
}
#[cfg(not(target_os = "linux"))]
pub fn tray_supported() -> bool {
    true
}
