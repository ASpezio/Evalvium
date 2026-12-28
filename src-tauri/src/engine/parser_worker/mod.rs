//! Один документ, одна ограниченная задача. Профиль, путь студента и сеть
//! не входят в протокол. Родитель проверяет размер и статус перед разбором ответа.
use super::{
    core, docview,
    docx::Extracted,
    json::{self, Json},
};
use std::{
    io::{Read, Write},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

#[cfg(not(feature = "journal-only"))]
mod pdf_prepare;
mod pdfium;
#[cfg(not(feature = "journal-only"))]
pub(super) use pdf_prepare::prepare as prepare_pdf;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

const INPUT: usize = 64 << 20;
const OUTPUT: usize = 48 << 20;
const TIME: Duration = Duration::from_secs(30);
pub(super) const HEAP_MB: usize = 768;
pub const ARG: &str = "--evalvium-document-worker-v1";
pub const PDF_ARG: &str = "--evalvium-pdf-reader-v1";
pub const PDF_SELF_TEST_ARG: &str = "--evalvium-native-pdf-self-test";
const BAD: &str = "Некорректный ответ процесса чтения документа";
const ENV: &str = "Защищённое чтение недоступно. Файл не обрабатывался в основном процессе";
const LARGE: &str = "Документ превышает лимит защищённого просмотра";
const MAX_ACTIVE: usize = 4;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[derive(Copy, Clone, PartialEq)]
enum Op {
    Text = 1,
    View = 2,
    WordFacts = 3,
    FileFacts = 5,
    Metadata = 6,
    Pictures = 7,
    Edit = 8,
    PdfText = 9,
    PdfPage = 10,
    Tiff = 12,
    #[cfg(not(feature = "journal-only"))]
    Archive = 4,
    #[cfg(not(feature = "journal-only"))]
    OfficePreflight = 11,
}

fn extension(path: &str) -> Result<String, String> {
    let ext = core::ext_of(path);
    if ext.len() > 16 || !ext.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Неизвестный формат документа".into());
    }
    Ok(ext)
}

fn encode(v: &Extracted) -> Json {
    Json::obj()
        .with("marked", v.marked.as_str())
        .with("notes", v.notes.as_slice())
        .with("images", v.images)
        .with("pdf", v.needs_pdf)
        .with("image", v.needs_images)
}
fn decode(v: &Json) -> Result<Extracted, String> {
    let notes = match v.get("notes") {
        Json::Arr(a) if a.len() <= 65536 => a
            .iter()
            .map(|n| n.as_str().map(str::to_owned).ok_or(BAD))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(BAD.into()),
    };
    let images = match v.get("images") {
        Json::Num(n) if *n >= 0. && *n <= INPUT as f64 && n.fract() == 0. => *n as usize,
        _ => return Err(BAD.into()),
    };
    let (Json::Bool(pdf), Json::Bool(image)) = (v.get("pdf"), v.get("image")) else {
        return Err(BAD.into());
    };
    Ok(Extracted {
        marked: v.get("marked").as_str().ok_or(BAD)?.to_owned(),
        notes,
        images,
        needs_pdf: *pdf,
        needs_images: *image,
    })
}

// Открыт лишь для раннего диспетчера собственного бинарника. Аргументы
// процесса не выбирают команды ОС, адреса или произвольные файлы.
pub fn entry() -> ! {
    let code = match serve(false) {
        Ok(()) => 0,
        Err(_) => 46,
    };
    std::process::exit(code)
}

pub fn pdf_entry() -> ! {
    std::process::exit(if serve(true).is_ok() { 0 } else { 46 })
}
#[cfg(windows)]
pub(super) use pdfium::parent_pdf_bytes as pdf_bundle;
fn serve(native_pdf: bool) -> Result<(), ()> {
    // Only the pinned library is loaded before sealing the Linux test worker.
    // No bytes from stdin have been read. LPAC exists before process start on Windows.
    #[cfg(windows)]
    if let Err(code) = windows::verify() {
        // Fixed fail-closed stage, surfaced by the parent even when stderr is NUL.
        std::process::exit(code as i32);
    }
    let pdf = if native_pdf {
        Some(pdfium::Pdfium::load().map_err(|_| ())?)
    } else {
        None
    };
    // Изоляция устанавливается ДО первого байта, переданного вызывающим процессом.
    #[cfg(unix)]
    unix::restrict().map_err(|_| ())?;
    #[cfg(windows)]
    if let Err(code) = windows::verify() {
        // Fixed fail-closed stage, surfaced by the parent even when stderr is NUL.
        std::process::exit(code as i32);
    }
    #[cfg(not(any(unix, windows)))]
    return Err(());
    let mut r = std::io::stdin().lock();
    let mut header = [0; 10];
    r.read_exact(&mut header).map_err(|_| ())?;
    if &header[..4] != b"EVP1" || header[5] > 16 {
        return Err(());
    }
    let op = match header[4] {
        1 => Op::Text,
        2 => Op::View,
        3 => Op::WordFacts,
        5 => Op::FileFacts,
        6 => Op::Metadata,
        7 => Op::Pictures,
        8 => Op::Edit,
        9 => Op::PdfText,
        10 => Op::PdfPage,
        12 => Op::Tiff,
        #[cfg(not(feature = "journal-only"))]
        4 => Op::Archive,
        #[cfg(not(feature = "journal-only"))]
        11 => Op::OfficePreflight,
        _ => return Err(()),
    };
    if native_pdf != matches!(op, Op::PdfText | Op::PdfPage) {
        return Err(());
    }
    let n = u32::from_le_bytes(header[6..10].try_into().unwrap()) as usize;
    if n > op.limit() {
        return Err(());
    }
    let mut ext = vec![0; header[5] as usize];
    r.read_exact(&mut ext).map_err(|_| ())?;
    if !ext.iter().all(u8::is_ascii_alphanumeric) {
        return Err(());
    }
    let name = format!("document.{}", std::str::from_utf8(&ext).map_err(|_| ())?);
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes).map_err(|_| ())?;
    if r.read(&mut [0u8]).map_err(|_| ())? != 0 {
        return Err(());
    }
    let result = match op {
        Op::PdfText => pdf.as_ref().ok_or(())?.read(&bytes, None),
        Op::PdfPage => {
            let head = bytes.get(..4).ok_or(())?;
            let page = i32::from_le_bytes(head.try_into().map_err(|_| ())?);
            pdf.as_ref().ok_or(())?.read(&bytes[4..], Some(page))
        }
        Op::Tiff => {
            if ext != b"tiff" {
                return Err(());
            }
            return match super::raster_import::decode_tiff(&bytes) {
                Ok(pages) => {
                    let mut data = vec![pages.len() as u8];
                    for page in pages {
                        data.extend_from_slice(&(page.len() as u32).to_le_bytes());
                        data.extend_from_slice(&page);
                    }
                    write_frame(0, &data, TIFF_OUTPUT)
                }
                Err(message) => write_frame(1, message.as_bytes(), 2000),
            };
        }
        Op::Edit => {
            let result = (|| -> Result<Vec<u8>, String> {
                let h = bytes.get(..4).ok_or(BAD)?;
                let k = u32::from_le_bytes(h.try_into().map_err(|_| BAD)?) as usize;
                if k > EDIT_LIMIT || 4 + k > bytes.len() || bytes.len() - 4 - k > INPUT {
                    return Err(LARGE.into());
                }
                let edits = json::parse(std::str::from_utf8(&bytes[4..4 + k]).map_err(|_| BAD)?)
                    .map_err(|_| BAD)?;
                docview::save(&name, &bytes[4 + k..], &edits)
            })();
            return match result {
                Ok(data) => write_frame(0, &data, INPUT),
                Err(message) => write_frame(
                    1,
                    message.chars().take(500).collect::<String>().as_bytes(),
                    2000,
                ),
            };
        }

        #[cfg(not(feature = "journal-only"))]
        Op::Archive => {
            if ext != b"project" && ext != b"lms" {
                return Err(());
            }
            return super::intake::lms_archive::write_stream(
                &bytes,
                ext == b"project",
                &mut std::io::stdout().lock(),
            )
            .map_err(|_| ());
        }
        #[cfg(not(feature = "journal-only"))]
        Op::OfficePreflight => {
            super::office_reference::inspect(&bytes, core::ext_of(&name).as_str())
                .map(|()| Json::from(true))
        }
        Op::FileFacts => Ok(details::inspect(&name, &bytes)),
        Op::Metadata => Ok(details::metadata(&name, &bytes)),
        Op::Pictures => details::pictures(&name, &bytes),
        Op::Text => core::extract_document(&name, &bytes).map(|v| encode(&v)),
        Op::View => docview::model(&name, &bytes),
        Op::WordFacts => super::document_review::docx_facts_inner(&bytes),
    };
    let (status, data) = match result {
        Ok(v) => (0, v.to_string()),
        Err(e) => (1, e.chars().take(500).collect()),
    };
    write_frame(status, data.as_bytes(), OUTPUT)
}
fn write_frame(status: u8, data: &[u8], limit: usize) -> Result<(), ()> {
    if data.len() > limit {
        return Err(());
    }
    let mut w = std::io::stdout().lock();
    w.write_all(b"EVR1")
        .and_then(|_| w.write_all(&[status]))
        .and_then(|_| w.write_all(&(data.len() as u32).to_le_bytes()))
        .and_then(|_| w.write_all(data))
        .and_then(|_| w.flush())
        .map_err(|_| ())
}

#[cfg(unix)]
use unix::{spawn, Child};
#[cfg(windows)]
use windows::{spawn, Child};

const EDIT_LIMIT: usize = 4 << 20;
const TIFF_OUTPUT: usize =
    super::raster_import::MAX_OUTPUT + 1 + 4 * super::raster_import::MAX_PAGES;
impl Op {
    fn limit(self) -> usize {
        if self == Op::Tiff {
            return super::raster_import::MAX_BYTES;
        }
        if self == Op::PdfPage {
            return INPUT + 4;
        }
        if self == Op::Edit {
            return INPUT + EDIT_LIMIT + 4;
        }
        #[cfg(not(feature = "journal-only"))]
        if self == Op::Archive {
            return 256 << 20;
        }
        INPUT
    }
}
#[cfg(not(feature = "journal-only"))]
pub(super) fn archive<T: Send>(
    bytes: &[u8],
    project: bool,
    read: impl FnOnce(&mut dyn Read) -> Result<T, String> + Send,
) -> Result<T, String> {
    transact(
        Op::Archive,
        if project { "project" } else { "lms" },
        bytes,
        read,
    )
}

fn transact<T: Send>(
    op: Op,
    ext: &str,
    bytes: &[u8],
    read: impl FnOnce(&mut dyn Read) -> Result<T, String> + Send,
) -> Result<T, String> {
    if bytes.len() > op.limit() {
        return Err(LARGE.into());
    }
    let mut count = ACTIVE.load(Ordering::Acquire);
    loop {
        if count >= MAX_ACTIVE {
            return Err("Уже читаются четыре документа. Повторите после завершения.".into());
        }
        match ACTIVE.compare_exchange_weak(count, count + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(n) => count = n,
        }
    }
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Ordering::Release);
        }
    }
    let _slot = Slot;
    let native = matches!(op, Op::PdfText | Op::PdfPage);
    if native {
        pdfium::verify_parent_bundle()?;
    }
    let (mut child, mut sender, mut receiver) = spawn(native).map_err(|_| ENV.to_owned())?;
    let started = Instant::now();
    std::thread::scope(|scope| {
        let input = scope.spawn(move || {
            sender
                .write_all(b"EVP1")
                .and_then(|_| sender.write_all(&[op as u8, ext.len() as u8]))
                .and_then(|_| sender.write_all(&(bytes.len() as u32).to_le_bytes()))
                .and_then(|_| sender.write_all(ext.as_bytes()))
                .and_then(|_| sender.write_all(bytes))
        });
        let output = scope.spawn(move || read(&mut receiver));
        // Дождаться до дедлайна даже при застрявшей записи запроса или ответа.
        let result = wait_or_terminate(&mut child, started, TIME);
        let sent = input.join();
        let out = output.join();
        result?;
        sent.map_err(|_| BAD)?.map_err(|_| BAD)?;
        out.map_err(|_| BAD)?
    })
}

fn read_frame(receiver: &mut dyn Read, ceiling: usize) -> Result<(u8, Vec<u8>), String> {
    let mut h = [0; 9];
    receiver.read_exact(&mut h).map_err(|_| BAD)?;
    if &h[..4] != b"EVR1" || h[4] > 1 {
        return Err(BAD.into());
    }
    let n = u32::from_le_bytes(h[5..9].try_into().unwrap()) as usize;
    if n > ceiling || (h[4] == 1 && n > 2000) {
        return Err(BAD.into());
    }
    // Нельзя выделять весь объявленный объём без фактически полученных данных.
    let mut b = Vec::new();
    receiver
        .take((n + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| BAD)?;
    if b.len() != n {
        return Err(BAD.into());
    }
    Ok((h[4], b))
}

fn exchange(op: Op, ext: &str, bytes: &[u8]) -> Result<Json, String> {
    let (status, b) = transact(op, ext, bytes, |r| read_frame(r, OUTPUT))?;
    let value = std::str::from_utf8(&b).map_err(|_| BAD)?;
    if status != 0 {
        return Err(value.to_owned());
    }
    let mut quoted = false;
    let mut escaped = false;
    let mut punctuation = 0u32;
    for c in value.bytes() {
        if quoted {
            if escaped {
                escaped = false
            } else if c == b'\\' {
                escaped = true
            } else if c == b'"' {
                quoted = false
            }
        } else if c == b'"' {
            quoted = true
        } else if matches!(c, b'[' | b'{' | b',' | b':') {
            punctuation += 1;
            if punctuation > 500_000 {
                return Err(LARGE.into());
            }
        }
    }
    json::parse(value).map_err(|_| BAD.to_owned())
}

fn wait_or_terminate(child: &mut Child, started: Instant, budget: Duration) -> Result<(), String> {
    let result = wait(child, started, budget);
    if result.is_err() {
        child.terminate();
    }
    result
}

fn wait(child: &mut Child, started: Instant, budget: Duration) -> Result<(), String> {
    // Лимиты памяти и процессора обеспечивает Job Object. Ждём сигнал
    // завершения процесса, не добавляя короткому разбору целый такт sleep.
    #[cfg(windows)]
    let status = child
        .wait_status(budget.saturating_sub(started.elapsed()))
        .map_err(|_| ENV)?;
    #[cfg(not(windows))]
    let status = loop {
        if let Some(ok) = child.status().map_err(|_| ENV)? {
            break Some(ok);
        }
        if started.elapsed() >= budget {
            break None;
        }
        // На Darwin функция status также проверяет фактический расход памяти.
        std::thread::sleep(Duration::from_millis(8));
    };
    match status {
        Some(true) => Ok(()),
        None => Err("Время чтения документа истекло. Остальные работы не изменены.".into()),
        Some(false) => {
            let message = "Защищённое чтение остановлено: изоляция недоступна, превышен лимит или файл не читается. Остальные работы не изменены.";
            #[cfg(windows)]
            return Err(format!("{message} {}", child.failure_reason()));
            #[cfg(not(windows))]
            Err(message.into())
        }
    }
}

pub(super) fn extract(path: &str, bytes: &[u8]) -> Result<Extracted, String> {
    decode(&exchange(Op::Text, &extension(path)?, bytes)?)
}
pub(super) fn preview(path: &str, bytes: &[u8]) -> Result<Json, String> {
    #[cfg(test)]
    {
        docview::model(path, bytes)
    }
    #[cfg(not(test))]
    {
        exchange(Op::View, &extension(path)?, bytes)
    }
}
#[cfg(all(windows, not(feature = "journal-only")))]
pub(super) fn office_preflight(kind: &str, bytes: &[u8]) -> Result<(), String> {
    let verified = exchange(Op::OfficePreflight, kind, bytes)?;
    if verified.as_bool() == Some(true) {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
// Dedicated binary result (no JSON/base64 overhead) for preparation, assignment
// images and student roster photographs. The document preview uses the same decoder
// in Op::View. The parent sees only size-bounded, newly encoded PNGs.
pub(super) fn tiff_pages(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let (status, data) = transact(Op::Tiff, "tiff", bytes, |r| read_frame(r, TIFF_OUTPUT))?;
    if status != 0 {
        return Err(std::str::from_utf8(&data).map_err(|_| BAD)?.to_owned());
    }
    decode_tiff_reply(&data)
}
fn decode_tiff_reply(data: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let (&count, mut remain) = data.split_first().ok_or(BAD)?;
    if count == 0 || count as usize > super::raster_import::MAX_PAGES || data.len() > TIFF_OUTPUT {
        return Err(BAD.into());
    }
    let mut pages = Vec::with_capacity(count as usize);
    let mut total = 0usize;
    for _ in 0..count {
        let n =
            u32::from_le_bytes(remain.get(..4).ok_or(BAD)?.try_into().map_err(|_| BAD)?) as usize;
        remain = &remain[4..];
        let page = remain.get(..n).ok_or(BAD)?;
        let (w, h) = super::imgfit::dims(page).ok_or(BAD)?;
        if !page.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || page.get(24..29) != Some(&[8, 2, 0, 0, 0])
            || !page.ends_with(b"\0\0\0\0IEND\xaeB`\x82")
            || w == 0
            || h == 0
            || w.max(h) > 2000
        {
            return Err(BAD.into());
        }
        total = total.checked_add(n).ok_or(BAD)?;
        if total > super::raster_import::MAX_OUTPUT {
            return Err(BAD.into());
        }
        pages.push(page.to_vec());
        remain = &remain[n..];
    }
    if !remain.is_empty() {
        return Err(BAD.into());
    }
    Ok(pages)
}

pub(super) fn word_facts(bytes: &[u8]) -> Result<Json, String> {
    exchange(Op::WordFacts, "docx", bytes)
}

/// Exercised by the native devserver contract on each architecture. Fixed,
/// tiny, synthetic inputs only; no profile, user paths, Office or model.
#[allow(
    dead_code,
    reason = "devserver-only cross-platform self-test entry point shared with desktop"
)]
pub fn synthetic_self_test() -> Result<(), String> {
    #[cfg(windows)]
    {
        // Настоящий изолированный ридер ожидает заголовок в открытом пустом
        // канале. Дедлайн должен завершить его даже при ожидающем вводе.
        let (mut child, _input, _output) = spawn(false).map_err(|_| ENV)?;
        let result = wait_or_terminate(&mut child, Instant::now(), Duration::from_millis(100));
        if !matches!(result, Err(ref e) if e.starts_with("Время чтения документа истекло"))
            || child.wait_status(Duration::ZERO).map_err(|_| ENV)? != Some(false)
        {
            return Err("Document reader: timeout did not terminate the child".into());
        }
        // Досрочный выход с ошибкой не должен превращаться в таймаут.
        let (mut child, input, _output) = spawn(false).map_err(|_| ENV)?;
        drop(input);
        let reason = wait_or_terminate(&mut child, Instant::now(), TIME)
            .err()
            .ok_or("Document reader unexpectedly accepted EOF")?;
        if !reason.contains("0x0000002E") {
            return Err(format!(
                "Document reader: unexpected early-exit reason: {reason}"
            ));
        }
    }
    let marker = "Visible course example";
    let hidden = "SYNTHETIC_ANNOTATION";
    let comment = "User metadata sample";
    let mut z = super::zip::ZipWriter::new();
    z.add("word/document.xml",format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{marker}</w:t></w:r><w:r><w:rPr><w:color w:val="FFFFFF"/></w:rPr><w:t>{hidden}</w:t></w:r></w:p></w:body></w:document>"#).as_bytes());
    z.add("word/comments.xml",format!(r#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0"><w:p><w:r><w:t>{comment}</w:t></w:r></w:p></w:comment></w:comments>"#).as_bytes());
    let bytes = z.finish();
    let document =
        extract("fixture.docx", &bytes).map_err(|e| format!("DOCX extraction fixture: {e}"))?;
    if !document.visible().contains(marker)
        || document.visible().contains(hidden)
        || document.visible().contains(comment)
        || !document.hidden().iter().any(|h| h.contains(hidden))
    {
        return Err("DOCX visible/hidden boundary".into());
    }
    #[cfg(not(feature = "journal-only"))]
    {
        let edits = Json::Arr(vec![Json::obj().with("text", "Changed code example")]);
        if save_edits("fixture.py", b"Example", &edits)? != b"Changed code example" {
            return Err("save-edits reply".into());
        }
    }
    let docx_preview = preview("fixture.docx", &bytes)?;
    if !docx_preview.to_string().contains(marker) {
        return Err("DOCX preview".into());
    }
    word_facts(&bytes)?;
    const TIFF: &[u8] = include_bytes!("../../../../tools/fixtures/raster/two-pages.tiff");
    let pages = tiff_pages(TIFF).map_err(|e| format!("TIFF fixture: {e}"))?;
    let tiff_preview = preview("fixture.tiff", TIFF)?;
    if tiff_preview.get("frames").as_arr().len() != 2
        || pages.len() != 2
        || pages[0] == pages[1]
        || pages
            .iter()
            .any(|p| super::imgfit::dims(p) != Some((120, 80)))
        || tiff_pages(b"malformed TIFF").is_ok()
    {
        return Err("TIFF worker result".into());
    }
    let mut oversized = TIFF.to_vec();
    let ifd = u32::from_le_bytes(oversized[4..8].try_into().unwrap()) as usize;
    // The pinned synthetic file's first IFD includes the width as a SHORT.
    let count = u16::from_le_bytes(oversized[ifd..ifd + 2].try_into().unwrap()) as usize;
    for i in 0..count {
        let pos = ifd + 2 + i * 12;
        if oversized[pos..pos + 2] == 256u16.to_le_bytes() {
            oversized[pos + 8..pos + 10].copy_from_slice(&u16::MAX.to_le_bytes());
        }
    }
    if tiff_pages(&oversized).is_ok() || tiff_pages(TIFF)? != pages {
        return Err("TIFF limit or isolated recovery".into());
    }
    for size in [1, 8, 64, 128, 255, 512] {
        let marker = "R".repeat(size);
        let sample = format!("{{\\rtf1 {marker}}}");
        let d = extract("fixture.rtf", sample.as_bytes())?;
        if d.visible().trim() != marker {
            return Err("RTF output did not match synthetic input".into());
        }
    }
    #[cfg(not(feature = "journal-only"))]
    {
        let mut z = super::zip::ZipWriter::new();
        z.add_deflate("group/submission.txt", b"normal text");
        z.add("thumbnail.bin", b"unused");
        let archive = z.finish();
        let data = self::archive(&archive, false, |r| {
            let mut b = Vec::new();
            r.take(4096)
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            Ok(b)
        })?;
        if !data.starts_with(b"EVA1") || !data.windows(11).any(|s| s == b"normal text") {
            return Err("LMS synthetic payload".into());
        }
    }
    Ok(())
}
#[cfg(all(test, target_os = "linux"))]
mod linux_policy_tests {
    #[test]
    fn confined_copy_cannot_open_an_os_file_or_loopback_socket() {
        const NAME: &str = "confined_copy_cannot_open_an_os_file_or_loopback_socket";
        const KEY: &str = "EVALVIUM_PARSER_POLICY_FIXTURE";
        if std::env::var_os(KEY).is_some() {
            if super::unix::restrict().is_err() {
                std::process::exit(42)
            }
            let file = std::fs::File::open("/etc/os-release")
                .err()
                .and_then(|e| e.raw_os_error());
            let udp = std::net::UdpSocket::bind("127.0.0.1:0")
                .err()
                .and_then(|e| e.raw_os_error());
            std::process::exit(if file == Some(libc::EPERM) && udp == Some(libc::EPERM) {
                0
            } else {
                43
            });
        }
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(NAME)
            .arg("--nocapture")
            .env(KEY, "1")
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
    }
}

mod details;
pub(super) use details::{file_facts, file_meta, media};

#[cfg(not(feature = "journal-only"))]
pub(super) fn save_edits(path: &str, bytes: &[u8], edits: &Json) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    {
        docview::save(path, bytes, edits)
    }
    #[cfg(not(test))]
    {
        let changes = edits.to_string();
        if bytes.len() > INPUT || changes.len() > EDIT_LIMIT {
            return Err(LARGE.into());
        }
        let mut input = Vec::with_capacity(4 + changes.len() + bytes.len());
        input.extend_from_slice(&(changes.len() as u32).to_le_bytes());
        input.extend_from_slice(changes.as_bytes());
        input.extend_from_slice(bytes);
        let (status, out) = transact(Op::Edit, &extension(path)?, &input, |r| {
            read_frame(r, INPUT)
        })?;
        if status == 0 {
            Ok(out)
        } else {
            Err(std::str::from_utf8(&out).map_err(|_| BAD)?.to_owned())
        }
    }
}

/// Both routes receive only caller-authorized in-memory PDF bytes; no model or network.
/// A missing/unsupported bundle is an error; no PDF.js fallback for grading.
pub fn pdf_text(bytes: &[u8]) -> Result<Json, String> {
    exchange(Op::PdfText, "pdf", bytes)
}
pub fn pdf_render(bytes: &[u8], page: i32) -> Result<Json, String> {
    if bytes.len() > INPUT || !(1..=600).contains(&page) {
        return Err(LARGE.into());
    }
    let mut input = Vec::with_capacity(bytes.len() + 4);
    input.extend_from_slice(&page.to_le_bytes());
    input.extend_from_slice(bytes);
    exchange(Op::PdfPage, "pdf", &input)
}
/// This verifies actual execution using a fixed synthetic one-page document.
pub fn pdf_status() -> Json {
    match pdf_self_test() {
        Ok(()) => Json::obj()
            .with("available", true)
            .with("backend", "pdfium-8216-confined"),
        Err(e) => Json::obj().with("available", false).with("reason", e),
    }
}
/// Native package gate. The host starts the same transport and OS-constrained
/// reader that grading uses; no user profile, no student material, no network.
pub fn pdf_self_test() -> Result<(), String> {
    #[cfg(windows)]
    let _image_batch = super::subject_windows::document_batch();
    let data = synthetic_pdf();
    let v = pdf_text(&data)?;
    if v.get("backend").as_str() != Some("pdfium-8216-confined")
        || v.get("page_count").as_f64() != Some(1.)
        || v.get("pages").idx(0).get("text").as_str() != Some("Native PDF readiness")
        || v.get("pages").idx(0).get("visual").as_bool() != Some(false)
    {
        return Err(BAD.into());
    }
    let image = pdf_render(&data, 1)?;
    if image.get("mime").as_str() != Some("image/png")
        || image.get("width").as_f64() != Some(600.)
        || image.get("height").as_f64() != Some(400.)
        || !image
            .get("b64")
            .as_str()
            .is_some_and(|s| s.starts_with("iVBORw0KGgo"))
    {
        return Err(BAD.into());
    }
    if pdf_render(&data, 2).is_ok() {
        return Err(BAD.into());
    }
    Ok(())
}
pub fn pdf_self_test_entry() -> ! {
    match pdf_self_test() {
        Ok(()) => {
            let _ = writeln!(std::io::stdout(), "native-pdf: OK");
            std::process::exit(0)
        }
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "native-pdf: {}", e);
            std::process::exit(46)
        }
    }
}
fn synthetic_pdf() -> Vec<u8> {
    let stream = "BT /F1 14 Tf 50 150 Td (Native PDF readiness) Tj ET";
    let objects=["<< /Type /Catalog /Pages 2 0 R >>".to_owned(),"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),format!("<< /Length {} >>\nstream\n{stream}\nendstream",stream.len()),"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned()];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = vec![];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    pdf.into_bytes()
}

pub(super) fn pdf_notices() -> Result<Json, String> {
    Ok(Json::obj().with("text", pdfium::notices()?))
}
