//! Optional, read-only view. Never called by grading, import, startup or model transport.
//! Input and output use a short-lived private directory; originals never enter an editor.
#[cfg(windows)]
use super::{
    core::ext_of,
    ipc::{OfficeBackend, OfficeKind},
    operations,
};
use super::{
    core::Core,
    ipc::{OfficeRendered, OfficeView},
    zip::ZipArchive,
};
#[cfg(windows)]
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    sync::Mutex,
};
#[cfg(windows)]
static BUSY: Mutex<()> = Mutex::new(());
#[cfg(windows)]
const MAX: usize = 32 << 20;
const UNAVAILABLE: &str =
    "Этот способ просмотра недоступен. Встроенный просмотр остался без изменений.";
#[cfg(windows)]
const CHANGED: &str = "Файл или профиль изменился. Откройте актуальную работу заново.";
const ACTIVE:&str="Внешние ссылки, активные объекты либо неподдерживаемые части. Используйте встроенный просмотр.";
#[cfg(windows)]
fn bounded(path: &Path, cap: usize) -> Result<Vec<u8>, String> {
    let m = fs::symlink_metadata(path).map_err(|_| CHANGED)?;
    if !m.is_file() || m.len() > cap as u64 {
        return Err(CHANGED.into());
    }
    let mut out = Vec::new();
    File::open(path)
        .map_err(|_| CHANGED)?
        .take(cap as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| CHANGED)?;
    if out.len() > cap {
        return Err(CHANGED.into());
    }
    Ok(out)
}
fn input_kind(k: &str) -> Option<(&'static str, &'static str)> {
    match k {
        "doc" => Some(("WordDocument", "Writer")),
        "xls" => Some(("Workbook", "Calc")),
        "ppt" => Some(("PowerPoint Document", "Impress")),
        "docx" => Some(("word/document.xml", "Writer")),
        "xlsx" => Some(("xl/workbook.xml", "Calc")),
        "pptx" => Some(("ppt/presentation.xml", "Impress")),
        _ => None,
    }
}
/// Conservative preflight. It complements (does not replace) OS network/filesystem isolation.
pub(super) fn inspect(bytes: &[u8], kind: &str) -> Result<(), String> {
    if matches!(kind, "doc" | "xls" | "ppt") {
        return super::legacy::inspect_reference(bytes, kind);
    }
    let mut budget = 64usize << 20;
    inspect_package(bytes, kind, 0, &mut budget)
}
fn inspect_package(bytes: &[u8], kind: &str, depth: u8, budget: &mut usize) -> Result<(), String> {
    let (main, _) = input_kind(kind).ok_or(ACTIVE)?;
    let zip = ZipArchive::open(bytes).map_err(|_| ACTIVE)?;
    if zip.entries.len() > 6000 || !zip.entries.iter().any(|e| e.name == main) {
        return Err(ACTIVE.into());
    }
    *budget = budget.checked_sub(zip.unpacked_size).ok_or(ACTIVE)?;
    let expected = match kind {
        "docx" => "wordprocessingml.document.main+xml",
        "xlsx" => "spreadsheetml.sheet.main+xml",
        _ => "presentationml.presentation.main+xml",
    };
    let mut declared = false;
    let mut names = std::collections::BTreeSet::new();
    for e in &zip.entries {
        let n = e.name.to_ascii_lowercase();
        if e.special
            || !names.insert(n.clone())
            || e.name.chars().any(|c| c.is_control())
            || n.contains('\\')
            || n.starts_with('/')
            || n.split('/').any(|p| p == "..")
            || [
                "activex/",
                "externallinks/",
                "macrosheets/",
                "webextensions/",
                "vbaproject",
                "oleobject",
                "customui/",
                "connections.xml",
                "querytables/",
            ]
            .iter()
            .any(|s| n.contains(s))
            || n.ends_with(".bin")
            || n.ends_with(".svg")
            || n.ends_with(".html")
        {
            return Err(ACTIVE.into());
        }
        if n.contains("/embeddings/") {
            // A chart can contain a passive embedded XLSX. Never allow nested OLE or unbounded recursion.
            if depth != 0 || !n.ends_with(".xlsx") {
                return Err(ACTIVE.into());
            }
            inspect_package(
                &zip.read_exact_bounded(&e.name, 4 << 20).ok_or(ACTIVE)?,
                "xlsx",
                depth + 1,
                budget,
            )?;
        }
        let types = n == "[content_types].xml";
        if types || n.ends_with(".rels") {
            let b = zip.read_exact_bounded(&e.name, 1 << 20).ok_or(ACTIVE)?;
            let xml = super::drawio::xml::parse(std::str::from_utf8(&b).map_err(|_| ACTIVE)?)
                .map_err(|_| ACTIVE)?;
            if xml.name != if types { "Types" } else { "Relationships" } {
                return Err(ACTIVE.into());
            }
            for el in &xml.kids {
                if !el.kids.is_empty() {
                    return Err(ACTIVE.into());
                }
                if types {
                    let t = el.a("ContentType").to_ascii_lowercase();
                    if !matches!(el.name.as_str(), "Default" | "Override")
                        || t.is_empty()
                        || [
                            "macroenabled",
                            "vbaproject",
                            "activex",
                            "oleobject",
                            "webextension",
                        ]
                        .iter()
                        .any(|v| t.contains(v))
                    {
                        return Err(ACTIVE.into());
                    }
                    if el.name == "Override"
                        && el.a("PartName") == format!("/{main}")
                        && t == format!("application/vnd.openxmlformats-officedocument.{expected}")
                    {
                        declared = true;
                    }
                } else {
                    let target = el.a("Target");
                    if el.name != "Relationship"
                        || !matches!(el.a("TargetMode"), "" | "Internal")
                        || target.is_empty()
                        || target.starts_with("//")
                        || target.contains([':', '\\', '%'])
                        || target.chars().any(char::is_control)
                    {
                        return Err(ACTIVE.into());
                    }
                }
            }
        }
        if n.starts_with("word/") && n.ends_with(".xml") {
            let b = zip.read_exact_bounded(&e.name, 8 << 20).ok_or(ACTIVE)?;
            let text = std::str::from_utf8(&b)
                .map_err(|_| ACTIVE)?
                .to_ascii_lowercase();
            // Field refresh at print time is an external-document feature. Refuse rather than changing Office options.
            if ["instrtext", "fldsimple", "fldchar", "altchunk"]
                .iter()
                .any(|v| text.contains(v))
            {
                return Err(ACTIVE.into());
            }
        }
    }
    if !declared {
        return Err(ACTIVE.into());
    }
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn dispatch(_: &Core, _: OfficeView) -> Result<OfficeRendered, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(windows)]
pub(super) fn dispatch(core: &Core, request: OfficeView) -> Result<OfficeRendered, String> {
    if !crate::native_desktop_host() || !request.confirmed {
        return Err(UNAVAILABLE.into());
    }
    let _guard = BUSY
        .try_lock()
        .map_err(|_| "Дождитесь завершения предыдущего просмотра.")?;
    let raw = request.path.as_str();
    let path = Path::new(raw);
    let kind = ext_of(raw);
    let _ = input_kind(&kind).ok_or(UNAVAILABLE)?;
    let version = Some(request.source_revision.as_str())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(CHANGED)?;
    let allowed = || {
        if !core.checking_enabled()
            || super::vault::is_locked_in(&core.data_dir)
            || super::vault::is_on_in(&core.data_dir)
        {
            return false;
        }
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.works.iter().any(|w| w.contains_path(raw)) || ws.tasks.iter().any(|t| t.path == raw)
    };
    if !allowed() || !path.is_absolute() || raw.len() > 4096 || raw.chars().any(char::is_control) {
        return Err(CHANGED.into());
    }
    if !super::ppt_native::windows::local(path) {
        return Err(CHANGED.into());
    }
    let bytes = bounded(path, MAX)?;
    if operations::digest(&bytes) != version {
        return Err(CHANGED.into());
    }
    if request.backend == OfficeBackend::Microsoft {
        let window = matches!(kind.as_str(), "doc" | "xls" | "ppt");
        // Legacy Office is a passive single-window capture only. Never invoke
        // print/export, a file opener, an embedded object, or a macro.
        if !window {
            super::parser_worker::office_preflight(&kind, &bytes)?;
        }
        let pdf = win_export::read(path, &kind, version)?;
        if !allowed() || operations::digest(&bounded(path, MAX)?) != version {
            return Err(CHANGED.into());
        }
        return Ok(OfficeRendered {
            kind: if window {
                OfficeKind::Image
            } else {
                OfficeKind::Pdf
            },
            app: (match kind.as_str() {
                "doc" | "docx" => "Microsoft Word",
                "ppt" => "Microsoft PowerPoint",
                _ => "Microsoft Excel",
            })
            .into(),
            b64: super::api::b64(&pdf),
        });
    }
    Err(UNAVAILABLE.into())
}

#[cfg(any(windows, test))]
fn valid_pdf(pdf: &[u8]) -> bool {
    pdf.starts_with(b"%PDF-")
        && pdf[pdf.len().saturating_sub(100)..]
            .windows(5)
            .any(|s| s == b"%%EOF")
}
#[cfg(windows)]
#[path = "office_windows.rs"]
mod win_export;

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(kind: &str, rel: &str, extra: Option<(&str, &[u8])>) -> Vec<u8> {
        let mut z = super::super::zip::ZipWriter::new();
        let main = input_kind(kind).unwrap().0;
        let t = match kind {
            "docx" => "wordprocessingml.document",
            "pptx" => "presentationml.presentation",
            _ => "spreadsheetml.sheet",
        };
        z.add("[Content_Types].xml", format!(r#"<Types><Override PartName="/{main}" ContentType="application/vnd.openxmlformats-officedocument.{t}.main+xml"/></Types>"#).as_bytes());
        z.add(main, b"<root/>");
        z.add(
            "_rels/.rels",
            format!(r#"<Relationships><Relationship Target="{rel}"/></Relationships>"#).as_bytes(),
        );
        if let Some((name, b)) = extra {
            z.add(name, b);
        }
        z.finish()
    }
    #[test]
    fn synthetic_legacy_reference_inputs() {
        for (kind, b) in [
            (
                "doc",
                include_bytes!("../../../tools/fixtures/legacy-office/assignment.doc").as_slice(),
            ),
            (
                "xls",
                include_bytes!("../../../tools/fixtures/legacy-office/calculation.xls").as_slice(),
            ),
            (
                "ppt",
                include_bytes!("../../../tools/fixtures/legacy-office/conclusion.ppt").as_slice(),
            ),
        ] {
            assert!(inspect(b, kind).is_ok(), "refused synthetic {kind}");
            assert!(inspect(b, if kind == "doc" { "xls" } else { "doc" }).is_err());
        }
        assert!(inspect(
            include_bytes!("../../../tools/fixtures/legacy-office/locked.doc"),
            "doc"
        )
        .is_err());
        assert!(inspect(
            include_bytes!("../../../tools/fixtures/legacy-office/locked.xls"),
            "xls"
        )
        .is_err());
    }
    #[test]
    fn passive_templates_and_chart_workbook() {
        for kind in ["docx", "xlsx", "pptx"] {
            assert!(inspect(&fixture(kind, input_kind(kind).unwrap().0, None), kind).is_ok())
        }
        let nested = fixture("xlsx", "xl/workbook.xml", None);
        assert!(inspect(
            &fixture(
                "pptx",
                "ppt/presentation.xml",
                Some(("ppt/embeddings/chart.xlsx", &nested))
            ),
            "pptx"
        )
        .is_ok());
    }
    #[test]
    fn refuses_external_target_active_parts_and_wrong_document_kind() {
        let doc = fixture("docx", "word/document.xml", None);
        assert!(inspect(&doc, "xlsx").is_err());
        assert!(inspect(&fixture("docx", "https://example.invalid", None), "docx").is_err());
        assert!(inspect(
            &fixture(
                "docx",
                "word/document.xml",
                Some(("word/vbaProject.bin", b"fixture"))
            ),
            "docx"
        )
        .is_err());
        assert!(inspect(
            &fixture(
                "pptx",
                "ppt/presentation.xml",
                Some(("ppt/embeddings/unknown.bin", b"fixture"))
            ),
            "pptx"
        )
        .is_err());
        assert!(!valid_pdf(b"Office failed"));
        assert!(!valid_pdf(b"%PDF-1.6 incomplete"));
    }
}
