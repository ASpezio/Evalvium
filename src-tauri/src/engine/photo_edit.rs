//! A prepared photograph is an OCR input, never a replacement submission.
//! The session stores only an immutable content reference, not JPEG data or a path from JS.
#[cfg(not(feature = "journal-only"))]
use super::vault;
use super::{
    core::{self, Core, Page, Work},
    json::Json,
};
use super::{imgfit, operations::digest};
use std::path::Path;
#[cfg(not(feature = "journal-only"))]
use std::sync::atomic::Ordering;

const MAX_BYTES: usize = 3 << 20;
pub(super) fn valid_ref(name: &str) -> bool {
    let Some((short, tail)) = name.split_once("-prepared-") else {
        return false;
    };
    let Some(full) = tail.strip_suffix(".jpg") else {
        return false;
    };
    short.len() == 16
        && full.len() == 64
        && short
            .bytes()
            .chain(full.bytes())
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn reference(p: &Page) -> Option<&str> {
    let n = Path::new(&p.file).file_name()?.to_str()?;
    (p.original.is_some() && valid_ref(n)).then_some(n)
}
pub(super) fn editable(p: &Page) -> bool {
    matches!(
        core::ext_of(&p.src).as_str(),
        "jpg" | "jpeg" | "png" | "webp"
    )
}
pub(super) fn save_refs(w: &Work, out: &mut Json) {
    // PDF pages can be regenerated in a different order. Bind a photograph
    // to its submitted source (main file or attachment), never gallery position.
    let list: Vec<_> = w
        .pages
        .iter()
        .filter_map(|p| {
            let name = reference(p)?;
            let slot = std::iter::once(&w.path)
                .chain(&w.sources)
                .position(|src| src == &p.src)?;
            Some(Json::obj().with("source", slot).with("file", name))
        })
        .collect();
    if !list.is_empty() {
        out.set("prepared_photos", Json::Arr(list));
    }
}
pub(super) fn restore(core: &Core, w: &mut Work, record: &Json) {
    if record.get("source_revision").as_str() != Some(w.revision.as_str()) {
        return;
    }
    for item in record.get("prepared_photos").as_arr() {
        let Some(i) = usize::try_from(item.get("source").i64_or(-1)).ok() else {
            continue;
        };
        let name = item.get("file").as_str().unwrap_or("");
        if !valid_ref(name) {
            continue;
        }
        let Some(src) = std::iter::once(&w.path).chain(&w.sources).nth(i) else {
            continue;
        };
        let Some(p) = w.pages.iter_mut().find(|p| editable(p) && &p.src == src) else {
            continue;
        };
        p.original = Some(p.src.clone());
        p.file = core
            .data_dir
            .join("pages")
            .join(name)
            .to_string_lossy()
            .into_owned();
        p.hash = u64::from_str_radix(&name[..16], 16).unwrap_or(0);
        p.ready = true;
        core.reset_transcript(w);
    }
}
pub(super) fn verify(name: &str, b: &[u8]) -> Result<(), String> {
    if !valid_ref(name)
        || b.len() > MAX_BYTES
        || !b.starts_with(&[0xff, 0xd8, 0xff])
        || !b.ends_with(&[0xff, 0xd9])
        || !imgfit::dims(b).is_some_and(|(x, y)| x > 0 && y > 0 && x.max(y) <= 2048)
        || digest(b) != name[26..90]
        || format!("{:016x}", core::fnv(b)) != name[..16]
    {
        return Err("Подготовленное фото повреждено. Создайте копию заново.".into());
    }
    Ok(())
}
pub(super) fn refs(session: &Json) -> Result<std::collections::BTreeSet<&str>, String> {
    let mut list = std::collections::BTreeSet::new();
    for row in session.get("works").as_arr() {
        for item in row.get("prepared_photos").as_arr() {
            let name = item
                .get("file")
                .as_str()
                .filter(|s| valid_ref(s))
                .ok_or("Недопустимая ссылка на подготовленное фото.")?;
            list.insert(name);
        }
    }
    Ok(list)
}
#[cfg(not(feature = "journal-only"))]
pub(super) fn read_prepared(p: &Page) -> Result<Vec<u8>, String> {
    let name = reference(p).ok_or("Нет подготовленной копии")?;
    let bytes=vault::read(&p.file).map_err(|_|"Подготовленное фото отсутствует. Откройте редактор фото и подготовьте копию повторно. Оригинал вместо неё не отправлен.")?;
    verify(name, &bytes)?;
    Ok(bytes)
}
#[cfg(not(feature = "journal-only"))]
pub(super) fn apply(core: &Core, p: &Json) -> Result<Json, String> {
    if vault::is_locked_in(&core.data_dir) {
        return Err("Сначала откройте хранилище.".into());
    }
    let id = p.get("id").as_str().ok_or("Выберите работу")?;
    let idx = usize::try_from(p.get("page").i64_or(-1)).map_err(|_| "Выберите страницу")?;
    let reset = p.get("reset").bool_or(false);
    let bytes = if !reset {
        let text = p.get("b64").as_str().ok_or("Нет подготовленной копии")?;
        if text.len() > MAX_BYTES.div_ceil(3) * 4 {
            return Err("Подготовленное фото больше 3 МиБ.".into());
        }
        let b = super::api::b64_decode(text);
        if b.len() > MAX_BYTES
            || !b.starts_with(&[0xff, 0xd8, 0xff])
            || !b.ends_with(&[0xff, 0xd9])
            || !imgfit::dims(&b).is_some_and(|(x, y)| x > 0 && y > 0 && x.max(y) <= 2048)
        {
            return Err("Нужен JPEG размером до 2048 пикселей и 3 МиБ.".into());
        }
        Some(b)
    } else {
        None
    };
    // The dispatcher already holds run_transition for this mutating operation.
    if core.running.load(Ordering::SeqCst) || super::grader::TRIAL.load(Ordering::SeqCst) {
        return Err("Дождитесь окончания проверки.".into());
    }
    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    if ws.paused.contains(&id.to_owned())
        || ws.outcomes.get(id).is_some_and(|o| o.has_review_data())
    {
        return Err(
            "Фото можно подготовить до проверки. Уже сохранённый разбор не изменён.".into(),
        );
    }
    let pos = ws
        .works
        .iter()
        .position(|w| w.id == id)
        .ok_or("Работа отсутствует")?;
    let w = &mut ws.works[pos];
    w.require_current()?;
    let page = w.pages.get(idx).filter(|p| editable(p)).ok_or(
        "Редактор предназначен для фотографий JPEG, PNG и WebP, добавленных отдельными файлами.",
    )?;
    if Some(w.revision.as_str()) != p.get("revision").as_str()
        || p.get("page_key").as_str() != Some(&format!("{:016x}", page.hash))
    {
        return Err("Страница изменилась. Откройте её заново.".into());
    }
    let new_page = if let Some(b) = bytes {
        let dir = core.data_dir.join("pages");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let hash = core::fnv(&b);
        let path = dir.join(format!("{hash:016x}-prepared-{}.jpg", digest(&b)));
        vault::write_sealed_atomic(&path, &b)
            .map_err(|e| format!("Не удалось сохранить копию: {e}"))?;
        Page {
            src: page.src.clone(),
            file: path.to_string_lossy().into_owned(),
            original: Some(page.src.clone()),
            hash,
            ready: true,
        }
    } else {
        core.page_for(
            &page.src,
            &vault::read_document(&page.src).map_err(|e| e.to_string())?,
        )
    };
    let previous = w.clone();
    core.reset_transcript(w);
    w.pages[idx] = new_page;
    if let Err(e) = core.write_session_locked(&ws) {
        ws.works[pos] = previous;
        return Err(e);
    }
    drop(ws);
    core.compute_plagiarism();
    Ok(Json::obj().with("ok", true))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn source(core: &Core, args: &Json) -> Result<Json, String> {
    if vault::is_locked_in(&core.data_dir) {
        return Err("Сначала откройте хранилище.".into());
    }
    let id = args.get("id").as_str().ok_or("Нет работы")?;
    let i = usize::try_from(args.get("page").i64_or(-1)).map_err(|_| "Выберите страницу")?;
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = ws
        .works
        .iter()
        .find(|w| w.id == id)
        .ok_or("Работа отсутствует")?;
    let p = w
        .pages
        .get(i)
        .filter(|p| editable(p))
        .ok_or("Выберите отдельное фото JPEG, PNG или WebP.")?;
    if std::fs::metadata(&p.src).map_err(|e| e.to_string())?.len() > 21 << 20 {
        return Err("Редактор принимает фото до 20 МиБ.".into());
    }
    let b = vault::read_document(&p.src).map_err(|e| e.to_string())?;
    if b.len() > 20 << 20
        || !imgfit::dims(&b).is_some_and(|(x, y)| {
            x > 0 && y > 0 && x.max(y) <= 16000 && u64::from(x) * u64::from(y) <= 32_000_000
        })
    {
        return Err("Фото слишком велико или имеет неподдерживаемый заголовок. Для редактора нужно не более 32 мегапикселей.".into());
    }
    Ok(Json::obj()
        .with("src", super::docview::raster_url(&b)?)
        .with("revision", &w.revision)
        .with("page_key", format!("{:016x}", p.hash))
        .with("prepared", reference(p).is_some()))
}

// A teacher's markup is a new, explicit PNG export, not an OCR page. Do not
// attach it to Work, alter a grade, touch the prepared-photo references, or
// write unencrypted bytes into an application profile.
#[cfg(not(feature = "journal-only"))]
const ANNOTATION_MAX: usize = 16 * 1024 * 1024;
#[cfg(not(feature = "journal-only"))]
fn annotation_png(bytes: &[u8]) -> bool {
    if bytes.len() < 57
        || bytes.len() > ANNOTATION_MAX
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
    {
        return false;
    }
    let Some((w, h)) = imgfit::dims(bytes) else {
        return false;
    };
    if w == 0 || h == 0 || w.max(h) > 4096 || u64::from(w) * u64::from(h) > 12_000_000 {
        return false;
    }
    // Canvas encodes 8-bit RGB/RGBA, non-interlaced. Verify every chunk,
    // complete IDAT/IEND and CRC without inflating untrusted compressed data.
    if bytes[24] != 8 || !matches!(bytes[25], 2 | 6) || bytes[26..29] != [0, 0, 0] {
        return false;
    }
    let mut at = 8;
    let mut image = false;
    let mut chunks = 0;
    while at + 12 <= bytes.len() {
        chunks += 1;
        if chunks > 8192 {
            return false;
        }
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if len > bytes.len() - at - 12 {
            return false;
        }
        let end = at + 8 + len;
        let tag = &bytes[at + 4..at + 8];
        let crc = u32::from_be_bytes(bytes[end..end + 4].try_into().unwrap());
        if super::zip::crc32(&bytes[at + 4..end]) != crc {
            return false;
        }
        if tag == b"IHDR" && at != 8 {
            return false;
        }
        if tag == b"IDAT" && len > 0 {
            image = true;
        }
        at = end + 4;
        if tag == b"IEND" {
            return image && len == 0 && at == bytes.len();
        }
    }
    false
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn export_annotation(core: &Core, p: &Json) -> Result<Json, String> {
    use std::{io::Write, path::PathBuf};
    let en = core.settings().get("ui_language").as_str() == Some("en");
    let t = |ru: &str, en_text: &str| {
        if en {
            en_text.to_owned()
        } else {
            ru.to_owned()
        }
    };
    if vault::is_locked_in(&core.data_dir) {
        return Err(t(
            "Сначала откройте хранилище.",
            "Unlock the storage first.",
        ));
    }
    let malformed = || {
        t(
            "Нужен целый PNG изображения до 4096 пикселей, 12 мегапикселей и 16 МиБ.",
            "A complete PNG is required: at most 4096 pixels per side, 12 megapixels and 16 MiB.",
        )
    };
    let b64 = p
        .get("data")
        .as_str()
        .and_then(|v| v.strip_prefix("data:image/png;base64,"))
        .ok_or_else(malformed)?;
    if b64.len() > ANNOTATION_MAX.div_ceil(3) * 4
        || b64.len() % 4 != 0
        || !b64
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
    {
        return Err(malformed());
    }
    let bytes = super::api::b64_decode(b64);
    if !annotation_png(&bytes) {
        return Err(malformed());
    }
    let path = p.get("path").as_str().unwrap_or("");
    let proposed = Path::new(path);
    let bad_path = || {
        t(
            "Выберите новый локальный файл PNG вне папки данных приложения.",
            "Choose a new local PNG outside the application profile.",
        )
    };
    if !proposed.is_absolute()
        || path.starts_with("//")
        || path.starts_with("\\\\")
        || !proposed
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.eq_ignore_ascii_case("png"))
    {
        return Err(bad_path());
    }
    let parent = proposed
        .parent()
        .and_then(|x| x.canonicalize().ok())
        .filter(|x| x.is_dir())
        .ok_or_else(bad_path)?;
    let profile = core.data_dir.canonicalize().map_err(|_| bad_path())?;
    let inside = parent.starts_with(&profile)
        || (cfg!(windows) && {
            let a = parent.to_string_lossy().to_lowercase();
            let b = profile.to_string_lossy().to_lowercase();
            a == b || a.starts_with(&(b + "\\"))
        });
    if inside {
        return Err(bad_path());
    }
    let target = parent.join(proposed.file_name().ok_or_else(bad_path)?);
    // Reject even a missing registered submission/task path: creating a new
    // annotation there must not silently become the student's new source.
    let same_target = |name: &str| -> bool {
        let original = Path::new(name);
        let resolved = original.canonicalize().ok().or_else(|| {
            Some(
                original
                    .parent()?
                    .canonicalize()
                    .ok()?
                    .join(original.file_name()?),
            )
        });
        resolved.is_some_and(|x: PathBuf| core::same_profile_path(&x, &target))
    };
    {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        if ws.tasks.iter().any(|x| same_target(&x.path))
            || ws
                .works
                .iter()
                .any(|x| same_target(&x.path) || x.sources.iter().any(|x| same_target(x)))
        {
            return Err(t(
                "Это исходник задания или работы. Укажите новое имя.",
                "This is an original assignment or submission. Choose a new name.",
            ));
        }
    }
    // The target may be a symlink, hardlink, or racing writer. A private temp
    // file in the selected directory + atomic no-clobber publication avoids
    // overwriting any destination, even if a save dialog offered replacement.
    let existing = || {
        t(
            "Файл уже существует. Разметка сохраняется только под новым именем.",
            "The file already exists. Save the annotation under a new name.",
        )
    };
    if std::fs::symlink_metadata(&target).is_ok() {
        return Err(existing());
    }
    let failure = || {
        t(
            "Не удалось записать новый файл PNG. Проверьте папку и свободное место.",
            "Could not write a new PNG. Check the folder and available space.",
        )
    };
    let mut tmp = tempfile::NamedTempFile::new_in(&parent).map_err(|_| failure())?;
    tmp.write_all(&bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| failure())?;
    tmp.persist_noclobber(&target).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            existing()
        } else {
            failure()
        }
    })?;
    Ok(Json::obj().with("path", path).with("ok", true))
}
