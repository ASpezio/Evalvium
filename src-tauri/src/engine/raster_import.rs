//! Bounded TIFF decoding inside the document worker; still AVIF header validation.
//! TIFF bytes never reach a third-party process, a temporary file, or the renderer.
use std::io::Cursor;
use tiff::{
    decoder::{Decoder, DecodingResult, Limits},
    tags::Tag,
    ColorType,
};

const BAD: &str = "Повреждённый или неподдерживаемый заголовок изображения";
const LIMIT: &str =
    "Изображение превышает лимит: 24 МБ, 16 страниц, 20 Мп на страницу и 48 Мп суммарно";
pub(super) const MAX_BYTES: usize = 24 * 1024 * 1024;
pub(super) const MAX_OUTPUT: usize = 32 * 1024 * 1024;
pub(super) const MAX_PAGES: usize = 16;
fn pixels(w: u32, h: u32) -> Result<u64, String> {
    let n = u64::from(w) * u64::from(h);
    if n == 0 || w.max(h) > 16000 || n > 20_000_000 {
        Err(LIMIT.into())
    } else {
        Ok(n)
    }
}
pub fn is_tiff(path: &str) -> bool {
    matches!(super::core::ext_of(path).as_str(), "tif" | "tiff")
}
pub fn is_avif(path: &str) -> bool {
    super::core::ext_of(path) == "avif"
}

pub fn tiff_dimensions(b: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    if b.len() > MAX_BYTES {
        return Err(LIMIT.into());
    }
    let le = match b.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        Some(b"II+\0" | b"MM\0+") => {
            return Err("BigTIFF не поддерживается. Сохраните обычный TIFF или PNG.".into())
        }
        _ => return Err(BAD.into()),
    };
    let u16at = |i: usize| -> Result<u16, String> {
        let v = b.get(i..i + 2).ok_or(BAD)?.try_into().unwrap();
        Ok(if le {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        })
    };
    let u32at = |i: usize| -> Result<u32, String> {
        let v = b.get(i..i + 4).ok_or(BAD)?.try_into().unwrap();
        Ok(if le {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        })
    };
    let mut pos = u32at(4)? as usize;
    let mut seen = Vec::new();
    let mut dims = Vec::new();
    let mut total = 0;
    while pos != 0 {
        if pos < 8 || pos >= b.len() || seen.contains(&pos) {
            return Err(BAD.into());
        }
        if dims.len() >= MAX_PAGES {
            return Err(LIMIT.into());
        }
        seen.push(pos);
        let count = u16at(pos)? as usize;
        if count > 512 {
            return Err(BAD.into());
        }
        let mut wh = [None, None];
        for i in 0..count {
            let at = pos + 2 + i * 12;
            let tag = u16at(at)?;
            if tag == 256 || tag == 257 {
                let idx = (tag - 256) as usize;
                if wh[idx].is_some() || u32at(at + 4)? != 1 {
                    return Err(BAD.into());
                }
                wh[idx] = Some(match u16at(at + 2)? {
                    3 => u16at(at + 8)? as u32,
                    4 => u32at(at + 8)?,
                    _ => return Err(BAD.into()),
                });
            }
            // Avoid hidden secondary image trees that are not in the primary page chain.
            if tag == 330 {
                return Err("Пирамидальный TIFF с вложенными страницами не поддерживается. Сохраните плоский TIFF или отдельные PNG.".into());
            }
        }
        let (w, h) = (wh[0].ok_or(BAD)?, wh[1].ok_or(BAD)?);
        total += pixels(w, h)?;
        if total > 48_000_000 {
            return Err(LIMIT.into());
        }
        dims.push((w, h));
        pos = u32at(pos + 2 + count * 12)? as usize;
    }
    if dims.is_empty() {
        Err(BAD.into())
    } else {
        Ok(dims)
    }
}

struct BoxCursor<'a> {
    data: &'a [u8],
}
impl<'a> BoxCursor<'a> {
    fn next(&mut self, budget: &mut usize) -> Result<Option<(&'a [u8], &'a [u8])>, String> {
        if self.data.is_empty() {
            return Ok(None);
        }
        *budget = budget.checked_sub(1).ok_or(BAD)?;
        let b = self.data;
        let typ = b.get(4..8).ok_or(BAD)?;
        let n = u32::from_be_bytes(b[0..4].try_into().unwrap());
        let (head, len) = match n {
            0 => (8, b.len()),
            1 => (
                16,
                usize::try_from(u64::from_be_bytes(
                    b.get(8..16).ok_or(BAD)?.try_into().unwrap(),
                ))
                .map_err(|_| BAD)?,
            ),
            _ => (8, n as usize),
        };
        let body = b.get(head..len).ok_or(BAD)?;
        self.data = &b[len..];
        Ok(Some((typ, body)))
    }
}
// Only still AVIF. Every declared image dimension (including grid tiles and alpha)
// must fit the budget before the WebView receives the file for decoding.
pub fn avif_dimensions(b: &[u8]) -> Result<(), String> {
    if b.len() > MAX_BYTES {
        return Err(LIMIT.into());
    }
    if b.get(4..8) != Some(b"ftyp") {
        return Err(BAD.into());
    }
    let mut boxes = BoxCursor { data: b };
    let mut budget = 4096;
    let mut brand = false;
    let mut total = 0u64;
    let mut sizes = 0;
    while let Some((kind, body)) = boxes.next(&mut budget)? {
        match kind {
            b"ftyp" => {
                if body.len() < 8 || body.len() % 4 != 0 {
                    return Err(BAD.into());
                }
                for v in std::iter::once(&body[..4]).chain(body[8..].chunks_exact(4)) {
                    if v == b"avis" {
                        return Err(
                            "Анимированный AVIF не поддерживается. Сохраните отдельный кадр."
                                .into(),
                        );
                    }
                    brand |= v == b"avif";
                }
            }
            b"moov" => {
                return Err(
                    "Анимированный AVIF не поддерживается. Сохраните отдельный кадр.".into(),
                )
            }
            b"meta" => {
                let mut m = BoxCursor {
                    data: body.get(4..).ok_or(BAD)?,
                };
                while let Some((k, x)) = m.next(&mut budget)? {
                    if k != b"iprp" {
                        continue;
                    }
                    let mut r = BoxCursor { data: x };
                    while let Some((k, y)) = r.next(&mut budget)? {
                        if k != b"ipco" {
                            continue;
                        }
                        let mut c = BoxCursor { data: y };
                        while let Some((k, s)) = c.next(&mut budget)? {
                            if k == b"ispe" {
                                if s.len() != 12 {
                                    return Err(BAD.into());
                                }
                                let w = u32::from_be_bytes(s[4..8].try_into().unwrap());
                                let h = u32::from_be_bytes(s[8..12].try_into().unwrap());
                                total += pixels(w, h)?;
                                sizes += 1;
                                if sizes > 64 || total > 48_000_000 {
                                    return Err(LIMIT.into());
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if sizes == 0 || !brand {
        Err(BAD.into())
    } else {
        Ok(())
    }
}

// Use the worker transport at every host-side call site. Only docview inside
// the worker and the worker dispatcher may use decode_tiff directly.
pub fn tiff_pages(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    #[cfg(test)]
    {
        decode_tiff(bytes)
    }
    #[cfg(not(test))]
    {
        super::parser_worker::tiff_pages(bytes)
    }
}

const DECODE: &str = "Не удалось декодировать страницу TIFF. Проверьте кодек и целостность файла; можно пересохранить его в PNG.";
const COLOR: &str = "Цветовой формат TIFF не поддерживается. Сохраните обычный TIFF RGB или PNG.";
const MAX_DECODED: usize = 192 * 1024 * 1024;
const MAX_SIDE: usize = 2000;

pub(super) fn decode_tiff(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let dims = tiff_dimensions(bytes)?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = MAX_DECODED;
    limits.intermediate_buffer_size = 64 * 1024 * 1024;
    // Default IFD limit (1 MiB) also applies when opening the first page.
    let mut decoder = Decoder::new(Cursor::new(bytes))
        .map_err(|_| DECODE)?
        .with_limits(limits);
    let mut pages = Vec::with_capacity(dims.len());
    let mut total = 0usize;
    for (i, &(w, h)) in dims.iter().enumerate() {
        if decoder.dimensions().map_err(|_| DECODE)? != (w, h) {
            return Err(BAD.into());
        }
        let color = decoder.colortype().map_err(|_| COLOR)?;
        let orientation = decoder
            .find_tag_unsigned::<u16>(Tag::Orientation)
            .map_err(|_| DECODE)?
            .unwrap_or(1);
        if !(1..=8).contains(&orientation) {
            return Err(BAD.into());
        }
        let extras = decoder
            .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
            .map_err(|_| DECODE)?;
        let gray_alpha = matches!(color, ColorType::Multiband { num_samples: 2, .. })
            && decoder
                .find_tag_unsigned::<u16>(Tag::PhotometricInterpretation)
                .map_err(|_| DECODE)?
                == Some(1)
            && extras.as_deref().is_some_and(|s| matches!(s, [1] | [2]));
        let (kind, alpha) = match color {
            ColorType::Gray(_) => (Color::Gray, false),
            ColorType::GrayA(_) => (Color::Gray, true),
            ColorType::Multiband { .. } if gray_alpha => (Color::Gray, true),
            ColorType::RGB(_) => (Color::Rgb, false),
            ColorType::RGBA(_) => (Color::Rgb, true),
            ColorType::CMYK(_) => (Color::Cmyk, false),
            ColorType::CMYKA(_) => (Color::Cmyk, true),
            ColorType::YCbCr(_) => (Color::YCbCr, false),
            _ => return Err(COLOR.into()),
        };
        let premultiplied = alpha && extras.as_deref() == Some(&[1]);
        if premultiplied && matches!(kind, Color::Cmyk) {
            return Err(COLOR.into());
        }
        let depth = usize::from(color.bit_depth());
        if !matches!(depth, 1 | 2 | 4 | 8 | 16)
            || (depth < 8 && (!matches!(kind, Color::Gray) || alpha))
        {
            return Err(COLOR.into());
        }
        let channels = usize::from(color.num_samples());
        let layout = decoder.image_buffer_layout().map_err(|_| DECODE)?;
        let stride = layout.row_stride.ok_or(BAD)?.get();
        let plane_stride = layout.plane_stride.ok_or(BAD)?.get();
        let planes = layout.planes;
        let w = w as usize;
        let h = h as usize;
        let chunky = planes == 1;
        if (!chunky && planes != channels)
            || stride != (w * (if chunky { channels } else { 1 }) * depth).div_ceil(8)
            || plane_stride != stride * h
            || layout.complete_len != plane_stride * planes
            || layout.complete_len > MAX_DECODED
        {
            return Err(LIMIT.into());
        }
        let mut data = DecodingResult::U8(Vec::new());
        let read = decoder
            .read_image_to_buffer(&mut data)
            .map_err(|_| DECODE)?;
        // Unlike read_image, the complete-layout API can return all planar channels.
        // It is permitted to return only plane one when over budget; never render that
        // as a complete colour image.
        if read.complete_len != layout.complete_len
            || data.as_buffer(0).byte_len() != layout.complete_len
            || !matches!(
                (&data, depth),
                (DecodingResult::U8(_), 1 | 2 | 4 | 8) | (DecodingResult::U16(_), 16)
            )
        {
            return Err(COLOR.into());
        }
        let sample = |x: usize, y: usize, c: usize| -> u32 {
            let plane = if chunky { 0 } else { c };
            let at = if chunky { x * channels + c } else { x };
            let row = plane * plane_stride + y * stride;
            match &data {
                DecodingResult::U8(data) if depth < 8 => {
                    let bit = at * depth;
                    let value = (data[row + bit / 8] >> (8 - depth - bit % 8)) & ((1 << depth) - 1);
                    u32::from(value) * 255 / ((1 << depth) - 1)
                }
                DecodingResult::U8(data) => u32::from(data[row + at]),
                DecodingResult::U16(data) => (u32::from(data[row / 2 + at]) + 128) / 257,
                _ => unreachable!("sample type checked above"),
            }
        };
        let rgb = |x, y| {
            let a = |c| sample(x, y, c);
            let mut rgb = match kind {
                Color::Gray => [a(0); 3],
                Color::Rgb => [a(0), a(1), a(2)],
                Color::Cmyk => [a(0), a(1), a(2)].map(|v| (255 - v) * (255 - a(3)) / 255),
                Color::YCbCr => {
                    // TIFF default YCbCr coefficients, chroma centred at 128; preview, not colour management.
                    let y = f64::from(a(0));
                    let cb = f64::from(a(1)) - 128.;
                    let cr = f64::from(a(2)) - 128.;
                    [
                        y + 1.402 * cr,
                        y - 0.344136 * cb - 0.714136 * cr,
                        y + 1.772 * cb,
                    ]
                    .map(|v| v.round().clamp(0., 255.) as u32)
                }
            };
            if alpha {
                let a = a(channels - 1);
                for c in &mut rgb {
                    *c = if premultiplied {
                        (*c + 255 - a).min(255)
                    } else {
                        (*c * a + 255 * (255 - a) + 127) / 255
                    };
                }
            }
            rgb
        };
        let (sw, sh) = if orientation >= 5 { (h, w) } else { (w, h) };
        let scale = sw.max(sh).max(MAX_SIDE);
        let ow = (sw * MAX_SIDE / scale).max(1);
        let oh = (sh * MAX_SIDE / scale).max(1);
        let mut pixels = Vec::with_capacity(ow * oh * 3);
        // Area average keeps thin scan strokes readable when reducing to 2000 pixels.
        // Each source pixel is visited once, so work is bounded by the validated pixel count.
        for dy in 0..oh {
            for dx in 0..ow {
                let mut sum = [0u64; 3];
                let mut n = 0u64;
                for y in dy * sh / oh..(dy + 1) * sh / oh {
                    for x in dx * sw / ow..(dx + 1) * sw / ow {
                        let (x, y) = match orientation {
                            2 => (w - 1 - x, y),
                            3 => (w - 1 - x, h - 1 - y),
                            4 => (x, h - 1 - y),
                            5 => (y, x),
                            6 => (y, h - 1 - x),
                            7 => (w - 1 - y, h - 1 - x),
                            8 => (w - 1 - y, x),
                            _ => (x, y),
                        };
                        for (s, v) in sum.iter_mut().zip(rgb(x, y)) {
                            *s += u64::from(v);
                        }
                        n += 1;
                    }
                }
                pixels.extend(sum.map(|v| ((v + n / 2) / n) as u8));
            }
        }
        let mut page = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut page, ow as u32, oh as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            enc.write_header()
                .map_err(|_| DECODE)?
                .write_image_data(&pixels)
                .map_err(|_| DECODE)?;
        }
        total = total.checked_add(page.len()).ok_or(LIMIT)?;
        if total > MAX_OUTPUT {
            return Err("Страницы TIFF после преобразования больше 32 МБ".into());
        }
        pages.push(page);
        if decoder.more_images() != (i + 1 < dims.len()) {
            return Err(BAD.into());
        }
        if i + 1 < dims.len() {
            decoder.next_image().map_err(|_| DECODE)?;
        }
    }
    Ok(pages)
}

#[derive(Clone, Copy)]
enum Color {
    Gray,
    Rgb,
    Cmyk,
    YCbCr,
}

#[cfg(test)]
mod tests {
    use super::*;
    const TIFF: &[u8] = include_bytes!("../../../tools/fixtures/raster/two-pages.tiff");
    const AVIF: &[u8] = include_bytes!("../../../tools/fixtures/raster/still.avif");
    #[test]
    fn raster_import_validates_input_before_decoder() {
        assert_eq!(tiff_dimensions(TIFF).unwrap(), vec![(120, 80), (120, 80)]);
        avif_dimensions(AVIF).unwrap();
        assert!(tiff_dimensions(AVIF).is_err());
        assert!(avif_dimensions(TIFF).is_err());
        assert!(tiff_dimensions(b"II+\0").unwrap_err().contains("BigTIFF"));
        let mut b = AVIF.to_vec();
        let i = b.windows(4).position(|v| v == b"ispe").unwrap() + 8;
        b[i..i + 4].copy_from_slice(&0xffff_ffffu32.to_be_bytes());
        assert!(avif_dimensions(&b).unwrap_err().contains("лимит"));
        let mut b = AVIF.to_vec();
        b[8..12].copy_from_slice(b"avis");
        assert!(avif_dimensions(&b).unwrap_err().contains("Анимированный"));
        let mut b = TIFF.to_vec();
        let ifd = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        let count = u16::from_le_bytes(b[ifd..ifd + 2].try_into().unwrap()) as usize;
        let next = ifd + 2 + 12 * count;
        b[next..next + 4].copy_from_slice(&(ifd as u32).to_le_bytes());
        assert!(tiff_dimensions(&b).is_err());
    }
    #[test]
    fn raster_import_packed_scan_and_orientation() {
        // 3 x 2 one-bit scan, byte-aligned rows and clockwise EXIF orientation.
        // This exercises actual grayscale decoding and unpacking, not a thumbnail.
        let tags = [
            (256, 3),
            (257, 2),
            (258, 1),
            (259, 1),
            (262, 1),
            (273, 8 + 2 + 11 * 12 + 4),
            (274, 6),
            (277, 1),
            (278, 2),
            (279, 2),
            (284, 1),
        ];
        let mut b = b"II*\0\x08\0\0\0".to_vec();
        b.extend_from_slice(&(tags.len() as u16).to_le_bytes());
        for (tag, value) in tags {
            b.extend_from_slice(&(tag as u16).to_le_bytes());
            b.extend_from_slice(&3u16.to_le_bytes());
            b.extend_from_slice(&1u32.to_le_bytes());
            b.extend_from_slice(&(value as u16).to_le_bytes());
            b.extend_from_slice(&[0, 0]);
        }
        b.extend_from_slice(&[0, 0, 0, 0, 0b1010_0000, 0b0100_0000]);
        let pages = tiff_pages(&b).unwrap();
        assert_eq!(pages.len(), 1);
        let mut reader = png::Decoder::new(Cursor::new(&pages[0]))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (2, 3));
        assert_eq!(
            pixels,
            [0, 0, 0, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 255, 255, 255]
        );
    }

    #[test]
    fn raster_import_converts_two_pages_not_just_thumbnail() {
        let pages = tiff_pages(TIFF).unwrap();
        assert_eq!(pages.len(), 2);
        assert_ne!(pages[0], pages[1]);
        for im in pages {
            assert!(im.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(super::super::imgfit::dims(&im), Some((120, 80)));
        }
        let doc = super::super::docview::model("image.TIF", TIFF).unwrap();
        assert_eq!(doc.get("frames").as_arr().len(), 2);
        let av = super::super::docview::model("sample.AVIF", AVIF).unwrap();
        assert!(av
            .get("src")
            .str_or("")
            .starts_with("data:image/avif;base64,"));
    }
}
