use super::{core, Json, BAD};
#[cfg(not(test))]
use super::{exchange, extension, Op};
use crate::engine::{api, docx, legacy, links, meta, office, raster_import, zip};
pub(crate) struct Facts {
    pub urls: Vec<String>,
    pub kinds: Vec<(String, String)>,
    pub excel: Option<office::XlsxFacts>,
    pub may_have_pictures: bool,
}
fn pairs(v: &[(String, String)]) -> Json {
    Json::Arr(
        v.iter()
            .map(|(a, b)| Json::Arr(vec![a.as_str().into(), b.as_str().into()]))
            .collect(),
    )
}
fn strings(v: &Json) -> Result<Vec<String>, String> {
    let Json::Arr(items) = v else {
        return Err(BAD.into());
    };
    items
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| BAD.to_owned()))
        .collect()
}
fn read_pairs(v: &Json) -> Result<Vec<(String, String)>, String> {
    let Json::Arr(items) = v else {
        return Err(BAD.into());
    };
    items
        .iter()
        .map(|i| {
            if i.as_arr().len() != 2 {
                return Err(BAD.into());
            }
            Ok((
                i.idx(0).as_str().ok_or(BAD)?.into(),
                i.idx(1).as_str().ok_or(BAD)?.into(),
            ))
        })
        .collect()
}
pub(super) fn inspect(name: &str, b: &[u8]) -> Json {
    let x = office::xlsx_facts(b)
        .map(|f| {
            Json::obj()
                .with("mixed", f.mixed.as_slice())
                .with("totals", f.totals.as_slice())
                .with("charts", f.charts.as_slice())
                .with("places", f.places.as_slice())
                .with("funcs", f.funcs.as_slice())
                .with("formulas", f.formulas)
                .with("constants", f.constants)
        })
        .unwrap_or(Json::Null);
    // Пропускаем отдельное защищённое чтение картинок, только если его же
    // список кандидатов точно пуст. Ошибка чтения ZIP и старый PPT идут как прежде.
    let may_have_pictures = !b.starts_with(b"PK")
        || zip::ZipArchive::open(b)
            .map(|z| z.names().into_iter().any(media_candidate))
            .unwrap_or(true);
    Json::obj()
        .with("may_have_pictures", may_have_pictures)
        .with("urls", links::find_in_file(name, b, "").as_slice())
        .with("kinds", pairs(&core::embedded_kinds(b)))
        .with("excel", x)
}
pub(in crate::engine) fn file_facts(p: &str, b: &[u8]) -> Result<Facts, String> {
    #[cfg(test)]
    let j = inspect(p, b);
    #[cfg(not(test))]
    let j = exchange(Op::FileFacts, &extension(p)?, b)?;
    let v = j.get("excel");
    let excel = if v.is_null() {
        None
    } else {
        fn count(v: &Json) -> Result<usize, String> {
            match v {
                Json::Num(x) if *x >= 0.0 && *x <= 1e9 && x.fract() == 0.0 => Ok(*x as usize),
                _ => Err(BAD.into()),
            }
        }
        Some(office::XlsxFacts {
            formulas: count(v.get("formulas"))?,
            constants: count(v.get("constants"))?,
            mixed: strings(v.get("mixed"))?,
            totals: strings(v.get("totals"))?,
            charts: strings(v.get("charts"))?,
            places: strings(v.get("places"))?,
            funcs: strings(v.get("funcs"))?,
        })
    };
    Ok(Facts {
        urls: strings(j.get("urls"))?,
        kinds: read_pairs(j.get("kinds"))?,
        excel,
        may_have_pictures: j.get("may_have_pictures").as_bool().ok_or(BAD)?,
    })
}
pub(super) fn metadata(n: &str, b: &[u8]) -> Json {
    meta::parse(b, n)
        .map(|m| {
            let mut j = Json::obj()
                .with("creator", m.creator)
                .with("last_by", m.last_by)
                .with("title", m.title)
                .with("subject", m.subject)
                .with("description", m.description)
                .with("keywords", m.keywords)
                .with("created", m.created)
                .with("modified", m.modified)
                .with("revision", m.revision)
                .with("application", m.application)
                .with("company", m.company)
                .with("template", m.template)
                .with("custom", m.custom.as_slice())
                .with("comments", pairs(&m.comments))
                .with(
                    "revision_ids",
                    Json::Arr(
                        m.revision_ids
                            .iter()
                            .map(|id| Json::Str(id.clone()))
                            .collect(),
                    ),
                );
            if let Some(t) = m.total_time {
                j.set("minutes", t);
            }
            j
        })
        .unwrap_or(Json::Null)
}
pub(in crate::engine) fn file_meta(name: &str, b: &[u8]) -> Option<meta::FileMeta> {
    #[cfg(test)]
    let j = metadata(name, b);
    #[cfg(not(test))]
    let j = exchange(Op::Metadata, &extension(name).ok()?, b).ok()?;
    if j.is_null() {
        return None;
    }
    let values = j.get("revision_ids").as_arr();
    if values.len() > 256 {
        return None;
    }
    let mut revision_ids = std::collections::BTreeSet::new();
    for value in values {
        let id = value.as_str()?;
        if id.len() != 8 || id == "00000000" || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        revision_ids.insert(id.to_ascii_uppercase());
    }
    Some(meta::FileMeta {
        revision_ids,
        file: name.into(),
        custom: strings(j.get("custom")).ok()?,
        comments: read_pairs(j.get("comments")).ok()?,
        total_time: if j.get("minutes").is_null() {
            None
        } else {
            Some(j.get("minutes").i64_or(0))
        },
        creator: j.get("creator").as_str()?.into(),
        last_by: j.get("last_by").as_str()?.into(),
        title: j.get("title").as_str()?.into(),
        subject: j.get("subject").as_str()?.into(),
        description: j.get("description").as_str()?.into(),
        keywords: j.get("keywords").as_str()?.into(),
        created: j.get("created").as_str()?.into(),
        modified: j.get("modified").as_str()?.into(),
        revision: j.get("revision").as_str()?.into(),
        application: j.get("application").as_str()?.into(),
        company: j.get("company").as_str()?.into(),
        template: j.get("template").as_str()?.into(),
    })
}
fn media_candidate(n: &str) -> bool {
    (n.starts_with("word/media/")
        || n.starts_with("ppt/media/")
        || n.starts_with("xl/media/")
        || n.starts_with("Pictures/"))
        && docx::is_image(n)
        && !raster_import::is_tiff(n)
        && !raster_import::is_avif(n)
}
pub(super) fn pictures(name: &str, b: &[u8]) -> Result<Json, String> {
    const MEDIA: usize = 32 << 20;
    let mut result = Json::arr();
    let mut total = 0;
    let mut push = |ext: &str, img: &[u8]| -> Result<(), String> {
        total += img.len();
        if total > MEDIA {
            return Err("Объём иллюстраций превышает лимит защищённого просмотра".into());
        }
        result.push(Json::obj().with("ext", ext).with("bytes", api::b64(img)));
        Ok(())
    };
    if core::ext_of(name) == "ppt" && !b.starts_with(b"PK") {
        for img in legacy::ppt_work_pictures(b)?.into_iter().take(60) {
            push(
                if img.starts_with(b"\x89PNG") {
                    "png"
                } else {
                    "jpg"
                },
                &img,
            )?;
        }
    } else {
        let z = zip::ZipArchive::open(b)?;
        let mut names: Vec<_> = z
            .names()
            .into_iter()
            .filter(|n| media_candidate(n))
            .collect();
        names.sort_by_key(|n| core::natural_key(n));
        for n in names.into_iter().take(60) {
            let Some(img) = z.read(n) else { continue };
            if img.len() >= 8000 {
                push(&core::ext_of(n), &img)?
            }
        }
    }
    Ok(result)
}
pub(in crate::engine) fn media(name: &str, b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    #[cfg(test)]
    let j = pictures(name, b)?;
    #[cfg(not(test))]
    let j = exchange(Op::Pictures, &extension(name)?, b)?;
    let Json::Arr(items) = j else {
        return Err(BAD.into());
    };
    if items.len() > 60 {
        return Err(BAD.into());
    }
    items
        .iter()
        .map(|item| {
            let ext = item.get("ext").as_str().ok_or(BAD)?;
            if !matches!(ext, "png" | "jpeg" | "jpg" | "webp" | "bmp" | "gif") {
                return Err(BAD.into());
            }
            let b64 = item.get("bytes").as_str().ok_or(BAD)?;
            if b64.len() > 44 * 1024 * 1024 {
                return Err(BAD.into());
            }
            Ok((ext.to_owned(), api::b64_decode(b64)))
        })
        .collect()
}
