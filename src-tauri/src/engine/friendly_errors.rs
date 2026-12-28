//! Per-profile, in-memory troubleshooting journal. Only stable categories,
//! timestamps and occurrence counts are retained; never inputs or error payloads.
use super::{
    core::{now_s, Core},
    json::Json,
};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Access,
    Missing,
    LockedFile,
    Disk,
    Document,
    PdfTaskNoText,
    ModelConnection,
    Model,
    Storage,
    Internal,
}
impl Kind {
    fn code(self) -> &'static str {
        match self {
            Self::Access => "access",
            Self::Missing => "missing",
            Self::LockedFile => "locked_file",
            Self::Disk => "disk",
            Self::Document => "document",
            Self::PdfTaskNoText => "pdf_task_no_text",
            Self::ModelConnection => "model_connection",
            Self::Model => "model",
            Self::Storage => "storage",
            Self::Internal => "internal",
        }
    }
}
#[derive(Default)]
pub(super) struct History {
    rows: VecDeque<(Kind, u64, u64)>,
}
impl History {
    pub(super) fn note(&mut self, kind: Kind, now: u64) {
        if let Some((k, t, count)) = self.rows.back_mut() {
            if *k == kind && now.saturating_sub(*t) <= 60 {
                *t = now;
                *count = count.saturating_add(1);
                return;
            }
        }
        if self.rows.len() >= 100 {
            self.rows.pop_front();
        }
        self.rows.push_back((kind, now, 1));
    }
    pub(super) fn clear(&mut self) {
        self.rows.clear();
    }
    fn json(&self) -> Json {
        Json::obj().with(
            "events",
            Json::Arr(
                self.rows
                    .iter()
                    .rev()
                    .map(|(k, t, c)| {
                        Json::obj()
                            .with("code", k.code())
                            .with("time", *t as i64)
                            .with("count", *c as i64)
                    })
                    .collect(),
            ),
        )
    }
}
pub(super) fn classify(method: &str, msg: &str) -> Option<Kind> {
    let v = msg.to_lowercase();
    let any = |terms: &[&str]| terms.iter().any(|t| v.contains(t));
    if any(&[
        "permission denied",
        "access is denied",
        "access denied",
        "отказано в доступе",
        "нет прав доступа",
        "не хватает прав",
        "os error 13",
        "os error 5",
    ]) {
        return Some(Kind::Access);
    }
    if any(&[
        "sharing violation",
        "being used by another process",
        "файл занят",
        "используется другим процессом",
        "os error 32",
    ]) {
        return Some(Kind::LockedFile);
    }
    if any(&[
        "no space left",
        "disk full",
        "not enough space",
        "недостаточно места",
        "нет места на диске",
        "os error 28",
        "os error 112",
    ]) {
        return Some(Kind::Disk);
    }
    let model = method == "grading"
        || method.starts_with("chat_")
        || matches!(
            method,
            "test_provider"
                | "list_models"
                | "local_pull"
                | "local_start"
                | "semantic_compare"
                | "semantic_models"
        );
    if model
        && any(&[
            "connection refused",
            "connection reset",
            "timed out",
            "timeout",
            "не удалось подключиться",
            "не отвечает",
            "соединение",
            "соединиться",
            "connection failed",
            "не запущен",
            "недоступен",
            "failed to connect",
        ])
    {
        return Some(Kind::ModelConnection);
    }
    if model
        && any(&[
            "model not found",
            "модель не найдена",
            "model is not",
            "ollama",
            "http 5",
            "не удалось получить ответ",
            "не удалось запустить модель",
            "out of memory",
            "не хватает памяти",
        ])
    {
        return Some(Kind::Model);
    }
    if any(&[
        "no such file",
        "file not found",
        "системе не удается найти",
        "файл не найден",
        "верните исходный файл",
        "os error 2",
    ]) {
        return Some(Kind::Missing);
    }
    if any(&[
        "не удалось сохранить журнал",
        "не удалось открыть журнал",
        "не удалось восстановить сессию",
        "не удалось сохранить сессию",
        "сохранение сессии приостановлено",
        "файл настроек повреждён",
        "sqlite",
        "database is locked",
    ]) {
        return Some(Kind::Storage);
    }
    if method == "pdf_native_prepare" && v.starts_with("задание pdf без читаемого текстового слоя")
    {
        return Some(Kind::PdfTaskNoText);
    }
    if any(&[
        "не удалось прочитать",
        "не удалось открыть файл",
        "не удалось открыть excel-файл",
        "не удалось открыть презентацию",
        "не является zip-архивом",
        "повреждён",
        "invalid pdf",
        "неверный формат pdf",
        "неверный формат",
        "invalid zip",
        "not a zip",
        "не zip",
        "failed to read",
        "failed to parse",
    ]) {
        return Some(Kind::Document);
    }
    if any(&[
        "внутренняя ошибка",
        "stack backtrace",
        "thread panicked",
        "traceback (most recent call last)",
    ]) {
        return Some(Kind::Internal);
    }
    None
}
pub(super) fn record(core: &Core, method: &str, msg: &str) {
    if core.preview_only
        || super::vault::is_locked_in(&core.data_dir)
        || method.starts_with("friendly_errors")
    {
        return;
    }
    if let Some(kind) = classify(method, msg) {
        core.friendly_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .note(kind, now_s());
    }
}
pub(super) fn handle(core: &Core, method: &str, p: &Json) -> Result<Json, String> {
    let mut h = core
        .friendly_errors
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if method == "friendly_errors_clear" {
        if !p.get("confirmed").bool_or(false) {
            return Err("Очистка не подтверждена.".into());
        }
        h.clear();
    }
    Ok(h.json())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_only_and_bounded() {
        let mut h = History::default();
        for msg in [
            "Permission denied /private/Student Smith api-key=SECRET",
            "Permission denied /tmp/other",
        ] {
            h.note(classify("add_paths", msg).unwrap(), 5);
        }
        assert_eq!(h.rows.len(), 1);
        assert_eq!(h.rows[0].2, 2);
        let s = h.json().to_string();
        assert!(!s.contains("SECRET") && !s.contains("Smith") && !s.contains("/private"));
        assert_eq!(
            classify("test_provider", "Connection refused"),
            Some(Kind::ModelConnection)
        );
        assert_eq!(classify("docview", "Файл повреждён"), Some(Kind::Document));
        assert_eq!(classify("add_paths", "Выберите группу."), None);
        let no_text = "Задание PDF без читаемого текстового слоя.";
        assert_eq!(
            classify("pdf_native_prepare", no_text),
            Some(Kind::PdfTaskNoText)
        );
        assert_eq!(classify("add_paths", no_text), None);
        for i in 1..=140 {
            h.note(Kind::Missing, 100 * i);
        }
        assert_eq!(h.rows.len(), 100);
        h.clear();
        assert!(h.rows.is_empty());
    }
}
