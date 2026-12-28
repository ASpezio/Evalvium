//! Additional fail-closed eligibility check for isolated LibreOffice import.
//! This is not a general Office antivirus. The operating-system sandbox and
//! no-macros profile are mandatory even for inputs passing these restrictions.
use super::cfb::Cfb;
const DENY:&str="Файл содержит неподдерживаемые структуры, связи или активные элементы. Встроенный просмотр остался доступен.";
fn u16le(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(p..p + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}
pub(crate) fn inspect(b: &[u8], kind: &str) -> Result<(), String> {
    let c = Cfb::open(b)?;
    let names = match kind {
        "doc" => vec!["WordDocument", "0Table", "1Table", "Data"],
        "xls" => vec!["Workbook", "Book"],
        "ppt" => vec!["PowerPoint Document", "Current User", "Pictures"],
        _ => return Err(DENY.into()),
    };
    if c.has_stream("\u{1}Ole") {
        // Only the standard, link-free empty OLE descriptor (version + 16 zeros).
        let descriptor = c.stream("\u{1}Ole")?;
        if descriptor.len() != 20
            || descriptor[..4] != [1, 0, 0, 2]
            || descriptor[4..].iter().any(|b| *b != 0)
        {
            return Err(DENY.into());
        }
    }
    let mut allowed = names;
    allowed.extend([
        "\u{1}CompObj",
        "\u{1}Ole",
        "\u{5}SummaryInformation",
        "\u{5}DocumentSummaryInformation",
    ]);
    if !c.simple_root(&allowed) {
        return Err(DENY.into());
    }
    let ok = match kind {
        "doc" => {
            let wd = c.stream("WordDocument")?;
            // FIB flags + every field table (main, header, footnote, annotation,
            // macro, endnote, text box and header text box); external templates
            // and external filename tables are not rendered either. MS-DOC §2.5.6.
            let flags = u16le(&wd, 10).ok_or(DENY)?;
            let n = u16le(&wd, 152).ok_or(DENY)? as usize;
            u16le(&wd, 0) == Some(0xa5ec)
                && flags & (0x8101 | 0x0002) == 0
                && c.has_stream(if flags & 0x0200 == 0 {
                    "0Table"
                } else {
                    "1Table"
                })
                && n >= 0x5d
                && [16, 17, 18, 19, 20, 24, 26, 48, 57, 59, 72]
                    .iter()
                    .all(|i| u32le(&wd, 154 + 8 * i + 4) == Some(0))
        }
        "xls" => {
            let wb = c.stream(if c.has_stream("Workbook") {
                "Workbook"
            } else {
                "Book"
            })?;
            let mut rest = wb.as_slice();
            let mut valid = u16le(rest, 0) == Some(0x0809);
            let mut n = 0usize;
            while valid && !rest.is_empty() {
                n += 1;
                if n > 250_000 {
                    return Err(DENY.into());
                }
                let typ = u16le(rest, 0).ok_or(DENY)?;
                let len = u16le(rest, 2).ok_or(DENY)? as usize;
                let data = rest.get(4..4 + len).ok_or(DENY)?;
                valid = match typ {
                    // External workbook/DDE/OLE sources, links, web queries,
                    // macros, ActiveX controls and embedded object records.
                    0x002f | 0x00d3 | 0x0023 | 0x005d | 0x01b8 | 0x0059 | 0x0803 | 0x0804
                    | 0x01ad => false,
                    0x01ae => data.len() == 4 && u16le(data, 2) == Some(0x0401),
                    0x0085 => matches!(data.get(5), Some(0 | 2)),
                    0x0809 => matches!(u16le(data, 2), Some(0x0005 | 0x0010 | 0x0020)),
                    // Unknown formula bytecode is not sent to another office engine.
                    0x0006 => u16le(data, 20)
                        .and_then(|v| data.get(22..22 + v as usize))
                        .is_some_and(super::xls::passive_formula),
                    _ => true,
                };
                rest = &rest[4 + len..];
            }
            valid
        }
        "ppt" => {
            if !c.has_stream("Current User") {
                return Err(DENY.into());
            }
            let stream = c.stream("PowerPoint Document")?;
            let mut budget = 250_000;
            ppt(&stream, 0, &mut budget).unwrap_or(false)
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(DENY.into())
    }
}
fn ppt(mut b: &[u8], depth: usize, budget: &mut usize) -> Option<bool> {
    if depth > 40 {
        return None;
    }
    while !b.is_empty() {
        *budget = budget.checked_sub(1)?;
        let ver = u16le(b, 0)? & 15;
        let t = u16le(b, 2)?;
        let n = u32le(b, 4)? as usize;
        let d = b.get(8..8usize.checked_add(n)?)?;
        // Never hand external object/media/hyperlink or stored OLE data to Impress.
        if matches!(t, 0x0bc1|0x0fc3|0x0fcc..=0x0fce|0x0fd1|0x0fd3|0x0fd7|0x0fdf|0x0fe4|0x0fee|0x0ff2|0x0ff3|0x0ffb|0x1004..=0x1007|0x100d..=0x1013|0x1018)
            || (t == 1024 && (d.len() < 8 || u32le(d, 4)? != 0))
        {
            return Some(false);
        }
        if ver == 15 && !ppt(d, depth + 1, budget)? {
            return Some(false);
        }
        b = &b[8 + n..];
    }
    Some(true)
}
