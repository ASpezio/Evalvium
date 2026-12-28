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
    text(en, "Evalvium — Диалог с ИИ", "Evalvium — AI Chat")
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
}

pub fn tray_supported() -> bool {
    true
}
