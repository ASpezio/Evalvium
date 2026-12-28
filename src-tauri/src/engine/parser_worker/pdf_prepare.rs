//! The grading preparation route owns PDF text and raster bytes on the server.
//! Legacy frontend setters are not authority for PDF evidence.
use crate::engine::{
    api,
    assign::TaskDoc,
    core::{self, Core, Page, Work},
    json::Json,
    operations, parser_worker, vault,
};
use std::sync::{atomic::Ordering, Arc};
enum Input {
    Main(Box<Work>),
    Source(Box<Work>, usize),
    Task(Box<TaskDoc>),
}
impl Input {
    fn path(&self) -> &str {
        match self {
            Self::Main(w) => &w.path,
            Self::Source(w, i) => &w.pending_pdf[*i],
            Self::Task(t) => &t.path,
        }
    }
}
pub(in crate::engine) fn prepare(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    core.ensure_loaded()?;
    if !core.checking_enabled() {
        return Err("Подготовка работ недоступна в режиме журнала".into());
    }
    #[cfg(windows)]
    let _image_batch = super::super::subject_windows::document_batch();
    let id = p.get("id").str_or("");
    let source = p.get("source").as_f64();
    let snapshot = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = ws.works.iter().find(|w| w.id == id) {
            if let Some(i) = source {
                if i < 0. || i.fract() != 0. || i >= w.pending_pdf.len() as f64 {
                    return Err("PDF-вложение изменилось".into());
                }
                Input::Source(Box::new(w.clone()), i as usize)
            } else {
                if !w.needs_pdf {
                    return Err("PDF-работа уже подготовлена".into());
                }
                Input::Main(Box::new(w.clone()))
            }
        } else if source.is_none() {
            Input::Task(Box::new(
                ws.tasks
                    .iter()
                    .find(|t| t.id == id && t.needs_pdf)
                    .ok_or("PDF-задание не найдено")?
                    .clone(),
            ))
        } else {
            return Err("PDF-работа не найдена".into());
        }
    };
    if core::ext_of(snapshot.path()) != "pdf" {
        return Err("Ожидается PDF".into());
    }
    let path = snapshot.path().to_owned();
    let bytes = read_bounded(&path)?;
    if bytes.len() > 64 << 20 || !bytes.starts_with(b"%PDF-") {
        return Err("PDF неверного формата или больше 64 МиБ".into());
    }
    let digest = operations::digest(&bytes);
    let facts = parser_worker::pdf_text(&bytes)?;
    if facts.get("backend").as_str() != Some("pdfium-8216-confined") {
        return Err("Защищённое чтение PDF не подтверждено".into());
    }
    let n = facts.get("page_count").i64_or(0);
    let rows = facts.get("pages").as_arr();
    if !(1..=600).contains(&n) || rows.len() != n as usize {
        return Err("Не получены все страницы PDF".into());
    }
    let mut text = String::new();
    let mut chars = 0usize;
    for (i, page) in rows.iter().enumerate() {
        if page.get("page").i64_or(0) != i as i64 + 1 {
            return Err("Неверный порядок страниц PDF".into());
        }
        let t = page
            .get("text")
            .as_str()
            .ok_or("Текст страницы недоступен")?;
        chars += t.chars().filter(|ch| !ch.is_whitespace()).count();
        text.push_str(&format!("\n[Страница {}]\n{}", i + 1, t));
    }
    let is_task = matches!(snapshot, Input::Task(_));
    // A short real text page is not a scan. OCR only pages with no decoded text
    // and actual/unknown visual objects; sample other visual pages as optional.
    let mut required = Vec::new();
    let mut optional = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if row.get("visual").bool_or(true) {
            let page = (i + 1) as i64;
            let has_text = row
                .get("text")
                .as_str()
                .is_some_and(|t| !t.trim().is_empty());
            if has_text {
                optional.push(page)
            } else {
                required.push(page)
            }
        }
    }
    if is_task && chars == 0 {
        return Err("Задание PDF без читаемого текстового слоя. Предоставьте распознанный текст или DOCX: проверка не запущена.".into());
    }
    if !is_task && chars == 0 && required.is_empty() {
        return Err(
            "В PDF нет читаемого текста или видимых объектов. Нужна ручная проверка.".into(),
        );
    }
    if !is_task && required.len() > 20 {
        return Err("PDF содержит больше 20 страниц без текстового слоя. Разделите его; оценка не запущена.".into());
    }
    let scan = !required.is_empty();
    let visual_total = required.len() + optional.len();
    let limit = p.get("max_visual_pages").i64_or(20).clamp(1, 20) as usize;
    let mut selected = Vec::new();
    if !is_task {
        selected.extend(required.into_iter().map(|i| (i, true)));
        let extra = limit.saturating_sub(selected.len());
        selected.extend(optional.into_iter().take(extra).map(|i| (i, false)));
    }
    let sample = selected.len();
    let mut pages = Vec::new();
    // Do not write document paths into the reader. Each page reply is a bounded,
    // isolated PNG and is never substituted with output supplied by the UI.
    for (i, needs_ocr) in selected {
        let image = parser_worker::pdf_render(&bytes, i as i32)?;
        if image.get("backend").as_str() != Some("pdfium-8216-confined")
            || image.get("page").i64_or(0) != i
            || image.get("mime").as_str() != Some("image/png")
        {
            return Err("Защищённый рендер PDF не подтверждён".into());
        }
        let data = api::b64_decode(
            image
                .get("b64")
                .as_str()
                .ok_or("Нет изображения страницы PDF")?,
        );
        if !data.starts_with(b"\x89PNG\r\n\x1a\n") || data.len() > 12 << 20 {
            return Err("Некорректное изображение PDF".into());
        }
        let hash = core::fnv(&data);
        let variant = if needs_ocr { "scan" } else { "pdfimg" };
        let f = core.pages_dir().join(format!(
            "pdfium8216-{}-{}-{}-{:016x}.png",
            digest, variant, i, hash
        ));
        vault::write(&f, &data).map_err(|e| e.to_string())?;
        pages.push(Page {
            src: path.clone(),
            file: f.to_string_lossy().to_string(),
            original: None,
            hash,
            ready: true,
        });
    }
    let now = read_bounded(&path)?;
    if operations::digest(&now) != digest {
        return Err("PDF изменился во время подготовки; повторите".into());
    }
    let visual_note = format!(
        "Визуальные страницы PDFium: {sample} из {visual_total} страниц с нетекстовыми объектами (всего в документе {n}).{}",
        if sample < visual_total {
            " Изображения на неснятых страницах не проверены."
        } else {
            ""
        }
    );
    enum Update {
        Work(Box<Work>, Box<Work>),
        Task(Box<TaskDoc>),
    }
    let update = match snapshot {
        Input::Task(t) => Update::Task(t),
        Input::Main(old) => {
            let mut fresh = core.reread_work(&old, Some(if chars == 0 { "" } else { &text }))?;
            if fresh.revision != old.revision {
                return Err("PDF или вложения изменились; повторите подготовку".into());
            }
            fresh.pages.retain(|p| p.src != path);
            fresh.pages.extend(pages);
            fresh.images = fresh.images.max(fresh.pages.len());
            fresh.needs_pdf = false;
            fresh.notes.push(visual_note.clone());
            core.reset_transcript(&mut fresh);
            Update::Work(old, Box::new(fresh))
        }
        Input::Source(old, i) => {
            let mut fresh = (*old).clone();
            fresh.pending_pdf.remove(i);
            core.reset_transcript(&mut fresh);
            if chars > 0 {
                let t = super::super::text::tidy(&text);
                let head = format!("\n\n=== Файл «{}» ===\n", core::file_name(&path));
                fresh.marked.push_str(&head);
                fresh.marked.push_str(&t);
                fresh.visible.push_str(&head);
                fresh.visible.push_str(&t);
            }
            fresh.pages.retain(|p| p.src != path);
            fresh.pages.extend(pages);
            fresh.images = fresh.images.max(fresh.pages.len());
            fresh
                .notes
                .push(format!("{}: {}", core::file_name(&path), visual_note));
            Update::Work(old, Box::new(fresh))
        }
    };
    // The parser and all disk I/O above run outside the workspace/run locks.
    // Revalidate briefly before committing; the running check keeps its snapshot.
    let _transition = core
        .run_transition
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if core.running.load(Ordering::SeqCst) || super::super::grader::TRIAL.load(Ordering::SeqCst) {
        let allowed = !is_task
            && core
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .preparing
                .contains(&id);
        if !allowed {
            return Err(
                "Проверка уже запущена. Подготовленные страницы можно повторить после завершения."
                    .into(),
            );
        }
    }
    {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        match update {
            Update::Task(old) => {
                let t = ws
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == old.id && t.path == old.path && t.needs_pdf)
                    .ok_or("Задание PDF изменилось")?;
                t.marked = super::super::text::tidy(&text);
                t.needs_pdf = false;
                t.notes.retain(|n| !n.contains("PDF"));
                t.notes.push("Текст PDF получен изолированным PDFium; невидимые элементы требуют ручной проверки.".into());
                if visual_total > 0 {
                    t.notes.push("Нетекстовые объекты задания не входят в текстовый эталон; проверьте их вручную.".into());
                }
                core.rebuild_sets(&mut ws);
            }
            Update::Work(old, fresh) => {
                let w = ws
                    .works
                    .iter_mut()
                    .find(|w| {
                        w.id == id
                            && w.revision == old.revision
                            && w.pending_pdf == old.pending_pdf
                            && w.needs_pdf == old.needs_pdf
                    })
                    .ok_or("Работа PDF изменена во время чтения")?;
                // UI metadata (group, confirmed student and instructor tags) may have
                // been edited during the read; never overwrite it with an old clone.
                if w.group != old.group
                    || w.assignment != old.assignment
                    || w.student != old.student
                    || w.review_tags != old.review_tags
                    || w.free_note != old.free_note
                    || w.deadline != old.deadline
                    || w.marked != old.marked
                    || w.visible != old.visible
                    || w.notes != old.notes
                {
                    return Err("Работа изменена преподавателем; повторите подготовку".into());
                }
                w.marked = fresh.marked;
                w.visible = fresh.visible;
                w.hidden = fresh.hidden;
                w.notes = fresh.notes;
                w.images = fresh.images;
                w.needs_pdf = fresh.needs_pdf;
                w.pages = fresh.pages;
                w.pending_pdf = fresh.pending_pdf;
                w.transcript = fresh.transcript;
                w.transcribed = fresh.transcribed;
            }
        }
    }
    core.compute_plagiarism();
    core.try_save_session()?;
    Ok(Json::obj()
        .with("ok", true)
        .with("backend", "pdfium-8216-confined")
        .with("page_count", n as usize)
        .with("visual_pages", sample)
        .with("visual_total", visual_total)
        .with("scan", scan))
}

fn read_bounded(path: &str) -> Result<Vec<u8>, String> {
    let md = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !md.file_type().is_file() || md.len() > 65 << 20 {
        return Err("PDF недоступен или превышает ограничение".into());
    }
    let b = vault::read_document(path).map_err(|e| e.to_string())?;
    if b.len() > 64 << 20 {
        Err("PDF превышает 64 МиБ".into())
    } else {
        Ok(b)
    }
}
