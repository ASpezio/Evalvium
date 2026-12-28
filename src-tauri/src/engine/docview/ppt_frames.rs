//! Saved table grids and passive OLE picture caches. Never open the embedded
//! package, follow links, or treat a rasterized table as cell-level evidence.
use super::*;
use std::collections::{HashMap, HashSet};

pub(super) fn image_rels(zip: &ZipArchive<'_>, rel: &str) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let mut seen = HashSet::new();
    let Some(bytes) = zip.read_exact_bounded(rel, 512 << 10) else {
        return result;
    };
    let Ok(xml) = std::str::from_utf8(&bytes) else {
        return result;
    };
    for tok in xml_iter(xml) {
        let Tok::Tag(t) = tok else { continue };
        if t.closing || ln(t.name) != "Relationship" {
            continue;
        }
        let Some(id) = t.attr("Id") else { continue };
        if !seen.insert(id.clone()) {
            result.remove(&id);
        } else if t
            .attr("TargetMode")
            .is_none_or(|m| m.eq_ignore_ascii_case("Internal"))
            && t.attr("Type").is_some_and(|ty| {
                matches!(
                    ty.as_str(),
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
                        | "http://purl.oclc.org/ooxml/officeDocument/relationships/image"
                )
            })
        {
            if let Some(target) = t.attr("Target") {
                result.insert(id, target);
            }
        }
    }
    result
}

fn on(el: &El, k: &str) -> bool {
    el.attr(k)
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "on"))
}

// Walk only the requested direct child or its MC representations, not an
// unrelated picture hidden in an extension, another shape or OLE payload.
fn variants<'a>(parent: &'a El, local: &str, out: &mut Vec<&'a El>) {
    for el in parent.els() {
        if out.len() >= 64 {
            return;
        }
        if el.local() == local {
            out.push(el)
        } else if el.local() == "AlternateContent" {
            for branch in el
                .els()
                .filter(|v| matches!(v.local(), "Choice" | "Fallback"))
            {
                variants(branch, local, out);
            }
        }
    }
}

pub(super) fn native_table(data: &El) -> Option<&El> {
    let mut tables = Vec::new();
    variants(data, "tbl", &mut tables);
    tables.into_iter().next()
}

pub(super) fn ole(ctx: &mut PCtx, data: &El) -> Option<Json> {
    let mut objects = Vec::new();
    variants(data, "oleObj", &mut objects);
    if objects.is_empty() {
        return None;
    }
    let mut note = "missing";
    for obj in objects {
        let mut pics = Vec::new();
        variants(obj, "pic", &mut pics);
        for pic in pics {
            let Some(id) = pic
                .path(&["blipFill", "blip"])
                .and_then(|b| b.attr("_pvEmbed"))
            else {
                continue;
            };
            let Some(part) = ctx
                .images
                .get(&id)
                .and_then(|t| super::super::office::ppt_part(&ctx.dir, t))
                .filter(|s| s.starts_with("ppt/media/"))
            else {
                continue;
            };
            let Some(raw) = ctx.media.zip.raw(&part) else {
                continue;
            };
            // Unsupported EMF/WMF (or an icon) is not evidence that a
            // student's table is empty. Expose a specific actionable reason.
            if raw.2 > ctx.media.budget.min(10 << 20) {
                note = "limit";
                continue;
            }
            // Charge failed/unknown formats too: repeated references to a damaged
            // compressed part must not repeatedly spend the whole document budget.
            ctx.media.budget -= raw.2;
            if let Some(src) = ctx
                .media
                .zip
                .read_exact_bounded(&part, raw.2)
                .and_then(|b| raster_url(&b).ok())
            {
                let icon = on(obj, "showAsIcon");
                return Some(Json::obj().with("t","pic").with("src",src)
                    .with("olePreview",if icon{"icon"}else{"cache"}).with("objectText",
                    if icon {"OLE: сохранённый значок. Содержимое вложения по значку не проверяется."}
                    else {"OLE: сохранённое изображение объекта. Текст и ячейки вложения по снимку не проверяются."}));
            }
            note = if part.to_ascii_lowercase().ends_with(".emf")
                || part.to_ascii_lowercase().ends_with(".wmf")
            {
                "metafile"
            } else {
                "unsupported"
            };
        }
    }
    Some(Json::obj().with("t","objectText").with("olePreview",note).with("objectText",match note{
        "metafile"=>"OLE: снимок в формате EMF/WMF. Для просмотра используйте «Вид PowerPoint» или оригинал.",
        "limit"=>"OLE: снимок превышает лимит предпросмотра. Для просмотра используйте «Вид PowerPoint» или оригинал.",
        "unsupported"=>"OLE: формат сохранённого снимка не поддерживается. Используйте «Вид PowerPoint» или оригинал.",
        _=>"OLE: нет доступного встроенного снимка. Используйте «Вид PowerPoint» или оригинал."
    }))
}

fn border(st: &El, colors: &HashMap<String, String>) -> Option<Json> {
    if st.kid("noFill").is_some() {
        return Some(Json::obj().with("none", true));
    }
    let color = dml_color(st.kid("solidFill"), colors)?;
    let dash = match st.kid("prstDash").and_then(|p| p.attr("val")).as_deref() {
        Some("dot" | "sysDot") => "dotted",
        Some("dash" | "dashDot" | "lgDash" | "lgDashDot" | "sysDash" | "sysDashDot") => "dashed",
        _ => "solid",
    };
    let width = st
        .attr("w")
        .and_then(|x| x.parse::<u32>().ok())
        .map_or(1., |x| f64::from(x) / 12700.)
        .min(256.);
    Some(
        Json::obj()
            .with("color", color)
            .with("width", width)
            .with("dash", dash),
    )
}

fn fill(c: &mut Json, st: &El, colors: &HashMap<String, String>) {
    if st.kid("noFill").is_some() {
        c.set("fill", "transparent");
    }
    if let Some(v) = dml_color(st.kid("solidFill"), colors) {
        c.set("fill", v);
    }
}

pub(super) fn table(ctx: &PCtx, tbl: &El) -> Json {
    let cols: Vec<_> = tbl
        .kid("tblGrid")
        .into_iter()
        .flat_map(|g| g.kids_named("gridCol"))
        .take(513)
        .map(|c| Json::Num(c.num("w")))
        .collect();
    let mut heights = Vec::new();
    let mut rows = Vec::new();
    let mut nc = 0;
    let prop = tbl.kid("tblPr");
    let styles = ctx.table_styles.and_then(|x| x.kid("tblStyleLst"));
    let style_id = prop
        .and_then(|p| p.kid("tableStyleId"))
        .map(El::text)
        .or_else(|| styles.and_then(|s| s.attr("def")));
    let style = styles.and_then(|s| {
        style_id.as_deref().and_then(|id| {
            s.kids_named("tblStyle")
                .find(|e| e.attr("styleId").as_deref() == Some(id.trim()))
        })
    });
    let limit = || {
        Json::obj().with("t", "objectText").with(
            "objectText",
            "Таблица превышает лимит встроенного просмотра. Сверьте оригинал.",
        )
    };
    let nr = tbl.kids_named("tr").take(1025).count();
    if nr > 1024 || cols.len() > 512 {
        return limit();
    }

    let nc_grid = cols.len();
    let flag = |k| prop.is_some_and(|p| on(p, k));
    for (i, tr) in tbl.kids_named("tr").enumerate() {
        heights.push(Json::Num(tr.num("h").max(0.)));
        let mut cells = Vec::new();
        for (j, tc) in tr.kids_named("tc").enumerate() {
            nc += 1;
            if nc > 8192 {
                return limit();
            }
            let mut cell = Json::obj();
            let mut lines = Json::obj();
            let mut text = Json::obj();
            for key in ["gridSpan", "rowSpan"] {
                if let Some(n) = tc
                    .attr(key)
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|n| *n > 1)
                {
                    cell.set(
                        if key == "gridSpan" { "span" } else { "rspan" },
                        n.min(if key == "gridSpan" {
                            nc_grid.max(1)
                        } else {
                            nr
                        }),
                    );
                }
            }
            if on(tc, "vMerge") || on(tc, "hMerge") {
                cell.set("merged", true)
            }
            let first_row = flag("firstRow") && i == 0;
            let last_row = flag("lastRow") && i + 1 == nr;
            let first_col = flag("firstCol") && j == 0;
            let last_col = flag("lastCol") && j + 1 == nc_grid;
            if let Some(s) = style {
                for (active, k) in [
                    (true, "wholeTbl"),
                    (
                        flag("bandCol"),
                        if (j + usize::from(flag("firstCol"))).is_multiple_of(2) {
                            "band1V"
                        } else {
                            "band2V"
                        },
                    ),
                    (
                        flag("bandRow"),
                        if (i + usize::from(flag("firstRow"))).is_multiple_of(2) {
                            "band1H"
                        } else {
                            "band2H"
                        },
                    ),
                    (first_col, "firstCol"),
                    (last_col, "lastCol"),
                    (first_row, "firstRow"),
                    (last_row, "lastRow"),
                    (first_row && first_col, "nwCell"),
                    (first_row && last_col, "neCell"),
                    (last_row && first_col, "swCell"),
                    (last_row && last_col, "seCell"),
                ] {
                    let Some(reg) = s.kid(k).filter(|_| active) else {
                        continue;
                    };
                    if let Some(tx) = reg.kid("tcTxStyle") {
                        if let Some(c) = dml_color(Some(tx), &ctx.colors) {
                            text.set("color", c);
                        }
                        for prop in ["b", "i"] {
                            if let Some(v) = tx.attr(prop) {
                                if v != "def" {
                                    text.set(prop, matches!(v.as_str(), "1" | "on" | "true"));
                                }
                            }
                        }
                        if let Some(f) =
                            tx.path(&["font", "latin"]).and_then(|e| e.attr("typeface"))
                        {
                            text.set("font", ppt_design::tx_font(ctx.theme, &f));
                        }
                    }
                    if let Some(st) = reg.kid("tcStyle") {
                        if let Some(f) = st.kid("fill") {
                            fill(&mut cell, f, &ctx.colors);
                        }
                        for (side, name) in
                            [("t", "top"), ("l", "left"), ("b", "bottom"), ("r", "right")]
                        {
                            if let Some(b) = st
                                .path(&["tcBdr", name, "ln"])
                                .and_then(|l| border(l, &ctx.colors))
                            {
                                lines.set(side, b);
                            }
                        }
                    }
                }
            }
            if let Some(p) = tc.kid("tcPr") {
                fill(&mut cell, p, &ctx.colors);
                if let Some(a) = p.attr("anchor") {
                    cell.set("anchor", a)
                }
                let mut insets = Vec::new();
                for (k, default) in [("marT", 3.6), ("marR", 7.2), ("marB", 3.6), ("marL", 7.2)] {
                    insets.push(Json::Num(
                        p.attr(k)
                            .and_then(|v| v.parse::<u32>().ok())
                            .map_or(default, |x| f64::from(x) / 12700.)
                            .min(2048.),
                    ));
                }
                cell.set("insets", Json::Arr(insets));
                for (side, tag) in [("t", "lnT"), ("l", "lnL"), ("b", "lnB"), ("r", "lnR")] {
                    if let Some(b) = p.kid(tag).and_then(|l| border(l, &ctx.colors)) {
                        lines.set(side, b);
                    }
                }
            }
            cell.set("borders", lines);
            cell.set(
                "paras",
                Json::Arr(
                    tc.kid("txBody")
                        .map(|b| a_paras_base(ctx, b, 14., "", &[], text))
                        .unwrap_or_default(),
                ),
            );
            cells.push(cell);
        }
        rows.push(Json::Arr(cells));
    }
    Json::obj()
        .with("t", "tbl")
        .with("rows", rows)
        .with("cols", cols)
        .with("heights", heights)
}
