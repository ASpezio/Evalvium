//! Spreadsheet charts, including Office ChartEx treemaps. Only saved local
//! package parts and bounded literal A1 ranges (including defined names) are read.
use super::*;
const MAX_PART: usize = 2 << 20;
const MAX_POINTS: usize = 500;
const MAX_LEVELS: usize = 8;
const DEFAULTS: [&str; 6] = ["4472c4", "ed7d31", "a5a5a5", "ffc000", "5b9bd5", "70ad47"];
fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn read_xml(z: &ZipArchive, p: &str) -> Option<String> {
    String::from_utf8(z.read_exact_bounded(p, MAX_PART)?).ok()
}
fn valid(n: f64) -> bool {
    n.is_finite() && n.abs() <= 1e100 && (n == 0.0 || n.abs() >= 1e-300)
}
fn num(v: &str) -> Json {
    v.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| valid(*v))
        .map(Json::Num)
        .unwrap_or(Json::Null)
}
// One content choice, excluding formatting/alternate placeholders.
pub(super) fn title_text(title: &El) -> String {
    let tx = title.kid("tx").unwrap_or(title);
    let s = if let Some(r) = tx.kid("rich") {
        r.kids_named("p")
            .map(|p| {
                let mut s = String::new();
                for run in p.els() {
                    if run.local() == "br" {
                        s.push(' ')
                    } else if let Some(t) = run.kid("t") {
                        s.push_str(&t.text())
                    }
                }
                s
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else if let Some(c) = tx.path(&["strRef", "strCache"]) {
        c.kids_named("pt")
            .filter_map(|p| p.kid("v").map(El::text))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        tx.path(&["txData", "v"])
            .or_else(|| tx.kid("v"))
            .or_else(|| tx.kid("t"))
            .map(El::text)
            .unwrap_or_default()
    };
    clip(s.trim(), 512)
}
pub(in super::super) fn chart_title(xml: &str) -> Option<String> {
    Some(
        checked_tree(xml)
            .ok()?
            .path(&["chartSpace", "chart", "title"])
            .map(title_text)
            .unwrap_or_default(),
    )
}
fn formula(e: Option<&El>) -> String {
    e.and_then(|e| {
        e.kid("f")
            .or_else(|| e.path(&["strRef", "f"]))
            .or_else(|| e.path(&["numRef", "f"]))
            .or_else(|| e.path(&["txData", "f"]))
    })
    .map(El::text)
    .filter(|s| s.len() <= 1024)
    .unwrap_or_default()
}
fn axis(e: &El) -> Result<Json, ()> {
    let mut j = Json::obj();
    let s = e.kid("scaling");
    if s.is_some_and(|s| s.kid("logBase").is_some()) {
        return Err(());
    }
    if s.and_then(|s| s.kid("orientation"))
        .and_then(|e| e.attr("val"))
        .as_deref()
        == Some("maxMin")
    {
        j.set("reverse", true);
    }
    for (k, v) in [
        ("min", s.and_then(|s| s.kid("min"))),
        ("max", s.and_then(|s| s.kid("max"))),
        ("majorUnit", e.kid("majorUnit")),
    ] {
        if let Some(v) = v {
            let n = v
                .attr("val")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| valid(*v))
                .ok_or(())?;
            if k == "majorUnit" && n <= 0.0 {
                return Err(());
            }
            j.set(k, n);
        }
    }
    if matches!((j.get("min").as_f64(),j.get("max").as_f64()),(Some(l),Some(h))if l>=h) {
        return Err(());
    }
    if let Some(t) = e.kid("title") {
        j.set("title", title_text(t));
    }
    if let Some(f) = e
        .kid("numFmt")
        .and_then(|v| v.attr("formatCode"))
        .filter(|v| v.len() <= 128)
    {
        j.set("format", f);
    }
    let g = e.kid("majorGridlines");
    j.set(
        "grid",
        g.is_some() && !g.is_some_and(|g| g.path(&["spPr", "ln", "noFill"]).is_some()),
    );
    if g.and_then(|g| g.path(&["spPr", "ln", "prstDash"]))
        .and_then(|v| v.attr("val"))
        .is_some_and(|v| v != "solid")
    {
        j.set("gridDash", true);
    }
    Ok(j)
}
fn palette(theme: &HashMap<String, String>) -> Vec<String> {
    DEFAULTS
        .iter()
        .enumerate()
        .map(|(i, f)| {
            format!(
                "#{}",
                theme
                    .get(&format!("accent{}", i + 1))
                    .map(String::as_str)
                    .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .unwrap_or(f)
            )
        })
        .collect()
}
pub(super) fn theme(z: &ZipArchive) -> HashMap<String, String> {
    let p = super::super::office::ppt_rels(z, "xl/_rels/workbook.xml.rels")
        .values()
        .filter_map(|t| super::super::office::ppt_part("xl", t))
        .find(|p| p.starts_with("xl/theme/") && p.ends_with(".xml"))
        .unwrap_or_else(|| "xl/theme/theme1.xml".into());
    let mut m = HashMap::new();
    if let Some(xml) = read_xml(z, &p) {
        let t = tree(&xml);
        if let Some(cs) = t.deep("clrScheme") {
            for c in cs.els() {
                if let Some(v) = c
                    .els()
                    .find_map(|e| match e.local() {
                        "srgbClr" => e.attr("val"),
                        "sysClr" => e.attr("lastClr"),
                        _ => None,
                    })
                    .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    m.insert(c.local().to_owned(), v);
                }
            }
        }
    }
    m
}
fn unsupported(title: &str, code: &str) -> Json {
    Json::obj()
        .with("source", "xlsx")
        .with("type", "unsupported")
        .with("title", title)
        .with("unsupported", code)
}
pub(super) fn unavailable() -> Json {
    unsupported("", "missing_part")
}
fn color(s: Option<&El>, theme: &HashMap<String, String>) -> Option<String> {
    dml_color(s.and_then(|s| s.kid("solidFill")), theme)
        .or_else(|| dml_color(s.and_then(|s| s.path(&["ln", "solidFill"])), theme))
}
fn labels(s: &El) -> Option<Json> {
    let d = s.kid("dLbls").or_else(|| s.kid("dataLabels"))?;
    let mut j = Json::obj();
    if let Some(v) = d.kid("visibility") {
        for (a, b) in [
            ("categoryName", "category"),
            ("value", "value"),
            ("seriesName", "series"),
        ] {
            if let Some(x) = v.attr(a) {
                j.set(b, matches!(x.as_str(), "1" | "true"));
            }
        }
    }
    for (a, b) in [
        ("showCatName", "category"),
        ("showVal", "value"),
        ("showPercent", "percent"),
        ("showSerName", "series"),
    ] {
        if let Some(x) = d.kid(a).and_then(|e| e.attr("val")) {
            j.set(b, matches!(x.as_str(), "1" | "true"));
        }
    }
    if let Some(f) = d
        .kid("numFmt")
        .and_then(|v| v.attr("formatCode"))
        .filter(|v| v.len() <= 128)
    {
        j.set("format", f);
    }
    if let Some(p) = d
        .kid("dLblPos")
        .and_then(|e| e.attr("val"))
        .or_else(|| d.attr("pos"))
    {
        j.set("position", clip(&p, 24));
    }
    Some(j)
}
fn standard(xml: &str, root: &El, ch: &El, theme: &HashMap<String, String>) -> Json {
    let title = ch.kid("title").map(title_text).unwrap_or_default();
    let Some(plot) = ch.kid("plotArea") else {
        return unsupported(&title, "chart_data");
    };
    let charts: Vec<_> = plot
        .els()
        .filter(|e| e.local().ends_with("Chart"))
        .collect();
    if charts.is_empty()
        || charts.iter().any(|e| {
            !matches!(
                e.local(),
                "barChart"
                    | "lineChart"
                    | "areaChart"
                    | "pieChart"
                    | "doughnutChart"
                    | "scatterChart"
            )
        })
    {
        return unsupported(&title, "chart_type");
    }
    // Stacked bars/columns have a different geometry and scale from clustered
    // bars. Only homogeneous bars are supported; never misrender area/line stacks.
    let grouping = charts.iter().find_map(|e| {
        e.kid("grouping")
            .and_then(|g| g.attr("val"))
            .filter(|v| matches!(v.as_str(), "stacked" | "percentStacked"))
    });
    if grouping.is_some() && (charts.len() != 1 || charts[0].local() != "barChart") {
        return unsupported(&title, "chart_type");
    }
    let mut pts = vec![];
    root.all("pt", &mut pts);
    if pts.len() > 12000
        || pts.iter().any(|p| {
            p.attr("idx")
                .is_some_and(|i| i.parse::<usize>().map_or(true, |i| i >= MAX_POINTS))
        })
        || charts
            .iter()
            .map(|e| e.kids_named("ser").count())
            .sum::<usize>()
            > 10
    {
        return unsupported(&title, "chart_limits");
    }
    let mut m = chart_model(xml);
    if m.is_null() {
        return unsupported(&title, "chart_data");
    }
    m.set("title", &title);
    m.set("source", "xlsx");
    if let Some(g) = grouping {
        m.set("grouping", g);
    }
    if let Some(c) = dml_color(root.path(&["spPr", "solidFill"]), theme) {
        m.set("background", c);
    }
    if let Some(f) = ch
        .kid("title")
        .map(|t| formula(t.kid("tx")))
        .filter(|f| !f.is_empty())
    {
        m.set("titleRef", f);
    }
    m.set("hasLegend", ch.kid("legend").is_some());
    if let Some(p) = ch
        .path(&["legend", "legendPos"])
        .and_then(|e| e.attr("val"))
    {
        m.set("legendPosition", p);
    }
    let scatter = m.get("type").as_str() == Some("scatter");
    let axes: Vec<_> = plot.kids_named("valAx").collect();
    if scatter {
        let x = axes.iter().find(|e| {
            matches!(
                e.kid("axPos").and_then(|v| v.attr("val")).as_deref(),
                Some("b" | "t")
            )
        });
        let y = axes.iter().find(|e| {
            matches!(
                e.kid("axPos").and_then(|v| v.attr("val")).as_deref(),
                Some("l" | "r")
            )
        });
        if axes.len() > 2 || (!axes.is_empty() && (x.is_none() || y.is_none())) {
            return unsupported(&title, "chart_axis");
        }
        for (key, a) in [("xAxis", x), ("axis", y)] {
            if let Some(a) = a {
                match axis(a) {
                    Ok(j) => m.set(key, j),
                    Err(()) => return unsupported(&title, "chart_axis"),
                }
            }
        }
    } else {
        if axes.len() > 1 {
            return unsupported(&title, "chart_axis");
        }
        if let Some(a) = axes.first() {
            match axis(a) {
                Ok(j) => m.set("axis", j),
                Err(()) => return unsupported(&title, "chart_axis"),
            }
        }
        if let Some(a) = plot.kid("catAx").or_else(|| plot.kid("dateAx")) {
            match axis(a) {
                Ok(j) => m.set("categoryAxis", j),
                Err(()) => return unsupported(&title, "chart_axis"),
            }
        }
    }
    let base = palette(theme);
    let mut colors = base.clone();
    let mut i = 0;
    let Some(Json::Arr(series)) = m.get_mut("series") else {
        return unsupported(&title, "chart_data");
    };
    for kind in charts {
        let scatter_style = kind.kid("scatterStyle").and_then(|e| e.attr("val"));
        for ser in kind.kids_named("ser") {
            let Some(s) = series.get_mut(i) else { break };
            if colors.len() <= i {
                colors.push(base[i % base.len()].clone())
            }
            if let Some(c) = color(ser.kid("spPr"), theme) {
                colors[i] = c.clone();
                s.set("color", c);
            }
            if let Some(c) = dml_color(ser.path(&["spPr", "ln", "solidFill"]), theme) {
                s.set("lineColor", c);
            }
            if ser.path(&["spPr", "ln", "noFill"]).is_some() {
                s.set("lineHidden", true);
            }
            if let Some(marker) = ser.kid("marker") {
                if let Some(k) = marker.kid("symbol").and_then(|e| e.attr("val")) {
                    s.set("marker", k);
                }
                if let Some(n) = marker
                    .kid("size")
                    .and_then(|e| e.attr("val"))
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| (2.0..=72.0).contains(v))
                {
                    s.set("markerSize", n);
                }
                if let Some(c) = color(marker.kid("spPr"), theme) {
                    s.set("markerColor", c);
                }
            }
            if let Some(l) = labels(ser).or_else(|| labels(kind)) {
                s.set("dataLabels", l);
            }
            let mut point = Json::obj();
            for dp in ser.kids_named("dPt").take(MAX_POINTS) {
                if let (Some(k), Some(c)) = (
                    dp.path(&["idx"])
                        .and_then(|v| v.attr("val"))
                        .and_then(|v| v.parse::<usize>().ok())
                        .filter(|v| *v < MAX_POINTS),
                    color(dp.kid("spPr"), theme),
                ) {
                    point.set(&k.to_string(), &c);
                    if matches!(kind.local(), "pieChart" | "doughnutChart") {
                        while colors.len() <= k {
                            colors.push(base[colors.len() % base.len()].clone())
                        }
                        colors[k] = c;
                    }
                }
            }
            if !point.as_obj().is_empty() {
                s.set("pointColors", point);
            }
            if kind.local() == "scatterChart" {
                let xs = s
                    .get("cats")
                    .as_arr()
                    .iter()
                    .map(|p| num(&p.str_or("")))
                    .collect::<Vec<_>>();
                s.set("xs", xs);
                if let Some(k) = scatter_style.as_deref() {
                    s.set("scatterStyle", k);
                }
            }
            if let Some(v) = ser
                .kid("smooth")
                .or_else(|| kind.kid("smooth"))
                .and_then(|e| e.attr("val"))
            {
                s.set("smooth", matches!(v.as_str(), "1" | "true"));
            }
            i += 1;
        }
    }
    m.set("palette", colors);
    m
}
// Explicit cache indices: gaps must not shift a value to the next category.
fn level(l: &El, numeric: bool) -> Result<Vec<Json>, ()> {
    let mut p = std::collections::BTreeMap::new();
    for t in l.kids_named("pt") {
        let i = t
            .attr("idx")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|i| *i < MAX_POINTS)
            .ok_or(())?;
        let text = t.text();
        if p.insert(
            i,
            if numeric {
                num(&text)
            } else {
                Json::Str(clip(&text, 512))
            },
        )
        .is_some()
        {
            return Err(());
        }
    }
    let extent = p.keys().last().map_or(0, |i| i + 1);
    let n = match l.attr("ptCount") {
        Some(v) => v
            .parse::<usize>()
            .ok()
            .filter(|n| *n <= MAX_POINTS)
            .map(|n| n.max(extent))
            .ok_or(())?,
        None => extent,
    };
    let mut out = vec![Json::Null; n];
    for (i, v) in p {
        out[i] = v
    }
    Ok(out)
}
fn direction(d: &El) -> String {
    d.kid("f")
        .and_then(|v| v.attr("dir"))
        .filter(|v| v == "row")
        .unwrap_or_else(|| "col".into())
}
fn extended(root: &El, ch: &El, theme: &HashMap<String, String>) -> Json {
    let title = ch.kid("title").map(title_text).unwrap_or_default();
    let Some(plot) = ch.kid("plotArea") else {
        return unsupported(&title, "chart_data");
    };
    let mut sr = plot
        .kid("plotAreaRegion")
        .unwrap_or(plot)
        .kids_named("series")
        .filter(|s| {
            !s.attr("hidden")
                .is_some_and(|v| matches!(v.as_str(), "1" | "true"))
        });
    let Some(ser) = sr.next() else {
        return unsupported(&title, "chart_data");
    };
    if ser.attr("layoutId").as_deref() != Some("treemap") || sr.next().is_some() {
        return unsupported(&title, "chart_type");
    }
    let Some(id) = ser.kid("dataId").and_then(|d| d.attr("val")) else {
        return unsupported(&title, "chart_data");
    };
    let Some(data) = root.kid("chartData") else {
        return unsupported(&title, "chart_data");
    };
    let mut gs = data
        .kids_named("data")
        .filter(|d| d.attr("id").as_deref() == Some(id.as_str()));
    let Some(g) = gs.next() else {
        return unsupported(&title, "chart_data");
    };
    if gs.next().is_some() {
        return unsupported(&title, "chart_data");
    }
    let mut cs = g
        .kids_named("strDim")
        .filter(|d| d.attr("type").as_deref() == Some("cat"));
    let Some(c) = cs.next() else {
        return unsupported(&title, "chart_data");
    };
    let mut vs = g
        .kids_named("numDim")
        .filter(|d| matches!(d.attr("type").as_deref(), Some("size" | "val")));
    let Some(v) = vs.next() else {
        return unsupported(&title, "chart_data");
    };
    if cs.next().is_some() || vs.next().is_some() {
        return unsupported(&title, "chart_data");
    }
    if c.kids_named("lvl").count() > MAX_LEVELS || v.kids_named("lvl").count() > 1 {
        return unsupported(&title, "chart_limits");
    }
    let Ok(lvl) = c
        .kids_named("lvl")
        .map(|l| level(l, false))
        .collect::<Result<Vec<_>, _>>()
    else {
        return unsupported(&title, "chart_limits");
    };
    let Ok(vals) = v.kid("lvl").map(|l| level(l, true)).transpose() else {
        return unsupported(&title, "chart_limits");
    };
    let mut points = Json::obj();
    for dp in ser.kids_named("dataPt").take(MAX_POINTS) {
        if let (Some(i), Some(c)) = (
            dp.attr("idx")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|i| *i < MAX_POINTS),
            color(dp.kid("spPr"), theme),
        ) {
            points.set(&i.to_string(), c);
        }
    }
    let mut m = Json::obj()
        .with("source", "xlsx")
        .with("type", "treemap")
        .with("title", title)
        .with("hasLegend", ch.kid("legend").is_some())
        .with("palette", palette(theme))
        .with("levels", lvl.into_iter().map(Json::Arr).collect::<Vec<_>>())
        .with("values", vals.unwrap_or_default())
        .with("categoryRef", formula(Some(c)))
        .with("valueRef", formula(Some(v)))
        .with("categoryDir", direction(c))
        .with("valueDir", direction(v))
        .with("pointColors", points);
    if let Some(p) = ch.kid("legend").and_then(|e| e.attr("pos")) {
        m.set("legendPosition", p);
    }
    if let Some(f) = ch
        .kid("title")
        .map(|t| formula(t.kid("tx")))
        .filter(|f| !f.is_empty())
    {
        m.set("titleRef", f);
    }
    if let Some(l) = ser
        .path(&["layoutPr", "parentLabelLayout"])
        .and_then(|v| v.attr("val"))
    {
        m.set("treeLabel", l);
    }
    if let Some(l) = labels(ser) {
        m.set("treeDataLabels", l);
    }
    m
}
pub(super) fn model(z: &ZipArchive, p: &str, theme: &HashMap<String, String>) -> Json {
    let Some(xml) = read_xml(z, p) else {
        return unavailable();
    };
    let Ok(t) = checked_tree(&xml) else {
        return unsupported("", "chart_limits");
    };
    let Some(r) = t.kid("chartSpace") else {
        return unavailable();
    };
    from_chart(&xml, r, theme)
}
/// Shared OOXML model for spreadsheet and slide chart objects.
pub(super) fn from_chart(xml: &str, r: &El, theme: &HashMap<String, String>) -> Json {
    let Some(ch) = r.kid("chart") else {
        return unavailable();
    };
    if r.kid("chartData").is_some() {
        extended(r, ch, theme)
    } else {
        standard(xml, r, ch, theme)
    }
}
#[derive(Clone)]
pub(super) struct Definition {
    name: String,
    reference: String,
    scope: Option<usize>,
}
pub(super) fn definitions(z: &ZipArchive) -> Vec<Definition> {
    let Some(w) = read_xml(z, "xl/workbook.xml") else {
        return vec![];
    };
    let Ok(t) = checked_tree(&w) else {
        return vec![];
    };
    definitions_in(&t)
}
fn definitions_in(t: &El) -> Vec<Definition> {
    t.path(&["workbook", "definedNames"])
        .map(|ns| {
            ns.kids_named("definedName")
                .take(4096)
                .filter_map(|d| {
                    let name = d.attr("name")?;
                    let reference = d.text();
                    if name.len() > 256 || reference.len() > 1024 {
                        return None;
                    }
                    let scope = match d.attr("localSheetId") {
                        Some(v) => Some(v.parse::<usize>().ok()?),
                        None => None,
                    };
                    Some(Definition {
                        name,
                        reference,
                        scope,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
#[derive(Clone, Copy)]
struct Range {
    sheet: usize,
    first: (usize, usize),
    last: (usize, usize),
}
fn find_sheet(sheets: &[Json], name: &str) -> Option<usize> {
    let key = name.to_lowercase();
    let mut found = sheets.iter().enumerate().filter(|(_, s)| {
        s.get("name")
            .as_str()
            .is_some_and(|n| n.to_lowercase() == key)
    });
    let i = found.next()?.0;
    found.next().is_none().then_some(i)
}
fn addr(t: &str) -> Option<(usize, usize)> {
    let t = t.strip_prefix('$').unwrap_or(t);
    let n = t.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
    let (a, b) = t.split_at(n);
    cell_pos(&format!("{a}{}", b.strip_prefix('$').unwrap_or(b)))
}
fn reference(
    f: &str,
    cur: usize,
    sheets: &[Json],
    defs: &[Definition],
    depth: usize,
) -> Option<Range> {
    if depth > 3 || f.len() > 1024 {
        return None;
    }
    let f = f.trim().strip_prefix('=').unwrap_or(f.trim()).trim();
    if f.is_empty() || f.contains(['[', ']', '(', ')', '#', ';', '\\']) {
        return None;
    }
    let (sheet, range) = if let Some((name, rest)) = f.rsplit_once('!') {
        let name = if name.starts_with('\'') && name.ends_with('\'') {
            name.get(1..name.len() - 1)?.replace("''", "'")
        } else {
            name.to_string()
        };
        (find_sheet(sheets, &name)?, rest)
    } else {
        (cur, f)
    };
    if let Some((a, b)) = range.split_once(':') {
        let first = addr(a)?;
        let last = addr(b)?;
        if first.0 > last.0 || first.1 > last.1 || last.0 >= X_MAX_COLS || last.1 > X_MAX_ROWS {
            return None;
        }
        return Some(Range { sheet, first, last });
    }
    if let Some(first) = addr(range) {
        return (first.0 < X_MAX_COLS && first.1 <= X_MAX_ROWS).then_some(Range {
            sheet,
            first,
            last: first,
        });
    }
    let scope = sheets
        .get(sheet)
        .map(|s| s.get("workbookSheetIndex").i64_or(sheet as i64).max(0) as usize)
        .unwrap_or(sheet);
    let mut local = defs
        .iter()
        .filter(|d| d.scope == Some(scope) && d.name.eq_ignore_ascii_case(range));
    let d = if let Some(d) = local.next() {
        if local.next().is_some() {
            return None;
        }
        d
    } else {
        let mut global = defs
            .iter()
            .filter(|d| d.scope.is_none() && d.name.eq_ignore_ascii_case(range));
        let d = global.next()?;
        if global.next().is_some() {
            return None;
        }
        d
    };
    reference(&d.reference, sheet, sheets, defs, depth + 1)
}
fn cell_at(s: &Json, c: usize, r: usize) -> &Json {
    let k = format!("{}{r}", col_letters(c));
    let cells = s.get("cells").as_obj();
    cells
        .binary_search_by(|(x, _)| x.as_str().cmp(&k))
        .ok()
        .map_or(&super::super::json::NULL, |i| &cells[i].1)
}
fn local_values(
    f: &str,
    cur: usize,
    sheets: &[Json],
    defs: &[Definition],
    dir: &str,
    numeric: bool,
) -> Option<Vec<Vec<Json>>> {
    let a = reference(f, cur, sheets, defs, 0)?;
    let (cols, rows) = (a.last.0 - a.first.0 + 1, a.last.1 - a.first.1 + 1);
    let (levels, n) = if dir == "row" {
        (rows, cols)
    } else {
        (cols, rows)
    };
    if levels > MAX_LEVELS || n > MAX_POINTS {
        return None;
    }
    let sh = sheets.get(a.sheet)?;
    let mut out = vec![];
    for d in 0..levels {
        let mut vals = vec![];
        for i in 0..n {
            let (c, r) = if dir == "row" {
                (a.first.0 + i, a.first.1 + d)
            } else {
                (a.first.0 + d, a.first.1 + i)
            };
            let v = cell_at(sh, c, r);
            vals.push(if numeric {
                match v.get("num") {
                    Json::Num(n) if valid(*n) => Json::Num(*n),
                    _ => Json::Null,
                }
            } else {
                Json::Str(clip(v.get("v").as_str().unwrap_or(""), 512))
            });
        }
        out.push(vals)
    }
    Some(out)
}
fn one(
    f: &str,
    cur: usize,
    sheets: &[Json],
    defs: &[Definition],
    numeric: bool,
) -> Option<Vec<Json>> {
    let r = reference(f, cur, sheets, defs, 0)?;
    let dir = if r.first.1 == r.last.1 { "row" } else { "col" };
    let mut vals = local_values(f, cur, sheets, defs, dir, numeric)?;
    if vals.len() != 1 {
        return None;
    }
    vals.pop()
}
fn tree_rows(
    mut levels: Vec<Vec<Json>>,
    vals: &[Json],
    colors: &Json,
) -> Result<(Vec<Json>, usize), &'static str> {
    for upper in levels.iter_mut().skip(1) {
        if upper.len() < vals.len() {
            upper.resize(vals.len(), Json::Null);
        }
    }
    if levels.is_empty() || vals.is_empty() || levels.iter().any(|l| l.len() != vals.len()) {
        return Err("chart_range");
    }
    levels.reverse(); // cache leaf-to-root; traversal root-to-leaf
    let mut carry = vec![String::new(); levels.len()];
    let mut out = vec![];
    let mut skipped = 0;
    for (i, n) in vals.iter().enumerate() {
        let mut path = vec![];
        for (d, l) in levels.iter().enumerate() {
            let v = l[i].as_str().unwrap_or("").trim();
            let leaf = d + 1 == levels.len();
            if !v.is_empty() {
                if v != carry[d] {
                    carry[d] = v.into();
                    carry[d + 1..].fill(String::new());
                }
            } else if leaf {
                carry[d].clear();
            }
            if !carry[d].is_empty() {
                path.push(carry[d].clone());
            }
        }
        let Some(v) = n.as_f64() else {
            skipped += 1;
            continue;
        };
        if !valid(v) || v < 0.0 {
            return Err("invalid_values");
        }
        if v == 0.0 {
            skipped += 1;
            continue;
        }
        if carry.last().is_none_or(|s| s.is_empty()) {
            return Err("chart_range");
        }
        let mut row = Json::obj().with("path", path).with("value", v);
        if let Some(c) = colors.get(&i.to_string()).as_str() {
            row.set("color", c);
        }
        out.push(row);
    }
    if out.is_empty() {
        return Err("chart_data");
    }
    Ok((out, skipped))
}
pub(super) fn fill(m: &mut Json, cur: usize, sheets: &[Json], defs: &[Definition]) {
    if m.get("unsupported").as_str().is_some() {
        return;
    }
    if m.get("title").as_str() == Some("") {
        if let Some(v) = one(&m.get("titleRef").str_or(""), cur, sheets, defs, false)
            .and_then(|v| v.first().cloned())
        {
            m.set("title", v);
        }
    }
    if m.get("type").as_str() == Some("treemap") {
        let mut levels: Vec<Vec<Json>> = m
            .get("levels")
            .as_arr()
            .iter()
            .map(|v| v.as_arr().to_vec())
            .collect();
        let mut vals = m.get("values").as_arr().to_vec();
        if levels.is_empty() || levels.iter().all(|l| l.iter().all(Json::is_null)) {
            if let Some(mut rows) = local_values(
                &m.get("categoryRef").str_or(""),
                cur,
                sheets,
                defs,
                &m.get("categoryDir").str_or("col"),
                false,
            ) {
                rows.reverse();
                levels = rows
            }
        }
        if vals.iter().all(Json::is_null) {
            if let Some(mut v) = local_values(
                &m.get("valueRef").str_or(""),
                cur,
                sheets,
                defs,
                &m.get("valueDir").str_or("col"),
                true,
            )
            .filter(|v| v.len() == 1)
            {
                vals = v.pop().unwrap_or_default()
            }
        }
        match tree_rows(levels, &vals, m.get("pointColors")) {
            Ok((rows, skipped)) => {
                m.set("tree", rows);
                m.set("treeSkipped", skipped);
            }
            Err(code) => m.set("unsupported", code),
        }
        for k in [
            "levels",
            "values",
            "categoryRef",
            "valueRef",
            "categoryDir",
            "valueDir",
            "titleRef",
            "pointColors",
        ] {
            m.remove(k);
        }
        return;
    }
    let scatter = m.get("type").as_str() == Some("scatter");
    let Some(Json::Arr(ser)) = m.get_mut("series") else {
        return;
    };
    for s in ser {
        let refs = s.get("ref").clone();
        if s.get("name").str_or("").is_empty() {
            if let Some(v) = one(&refs.get("name").str_or(""), cur, sheets, defs, false)
                .and_then(|v| v.first().cloned())
            {
                s.set("name", v);
            }
        }
        if s.get("vals").as_arr().iter().all(Json::is_null) {
            if let Some(v) = one(&refs.get("vals").str_or(""), cur, sheets, defs, true) {
                s.set("vals", v);
            }
        }
        if scatter {
            if s.get("xs").as_arr().iter().all(Json::is_null) {
                if let Some(v) = one(&refs.get("cats").str_or(""), cur, sheets, defs, true) {
                    s.set("xs", v);
                }
            }
        } else if s
            .get("cats")
            .as_arr()
            .iter()
            .all(|v| v.str_or("").is_empty())
        {
            if let Some(v) = one(&refs.get("cats").str_or(""), cur, sheets, defs, false) {
                s.set("cats", v);
            }
        }
        s.remove("ref"); // no fallback to another/unknown sheet in the UI
    }
    m.remove("titleRef");
}
// Choose one MC branch, preferring the native chart rather than the old
// compatibility placeholder image or textbox.
fn branch(e: &El) -> Option<&El> {
    e.kids_named("Choice")
        .find(|e| e.deep("chart").is_some_and(|c| c.attr("r:id").is_some()))
        .or_else(|| e.kid("Choice"))
        .or_else(|| e.kid("Fallback"))
}
fn selected_all<'a>(e: &'a El, k: &str, out: &mut Vec<&'a El>) {
    if e.local() == "AlternateContent" {
        if let Some(b) = branch(e) {
            selected_all(b, k, out)
        }
        return;
    }
    for c in e.els() {
        if c.local() == k {
            out.push(c)
        }
        selected_all(c, k, out)
    }
}
pub(super) fn drawing_text(e: &El) -> String {
    let mut ts = Vec::new();
    selected_all(e, "t", &mut ts);
    ts.iter().map(|e| e.text()).collect::<Vec<_>>().join(" ")
}
pub(super) fn find_selected<'a>(e: &'a El, k: &str) -> Option<&'a El> {
    let mut a = vec![];
    selected_all(e, k, &mut a);
    a.first().copied()
}
pub(super) fn anchors(root: &El) -> Vec<&El> {
    fn walk<'a>(e: &'a El, out: &mut Vec<&'a El>) {
        for c in e.els() {
            if c.local() == "AlternateContent" {
                if let Some(b) = branch(c) {
                    walk(b, out)
                }
            } else if matches!(
                c.local(),
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor"
            ) {
                out.push(c)
            }
        }
    }
    let mut out = vec![];
    walk(root, &mut out);
    out
}
pub(in super::super) fn drawing_inventory(
    xml: &str,
) -> (Vec<String>, usize, Vec<String>, Vec<String>) {
    let Ok(t) = checked_tree(xml) else {
        return (vec![], 0, vec![], vec![]);
    };
    let Some(root) = t.els().next() else {
        return (vec![], 0, vec![], vec![]);
    };
    let (mut texts, mut pics, mut charts, mut dgms) = (vec![], 0, vec![], vec![]);
    for a in anchors(root) {
        let mut cs = vec![];
        selected_all(a, "chart", &mut cs);
        for c in cs {
            if let Some(id) = c.attr("r:id") {
                charts.push(id)
            }
        }
        let mut ps = vec![];
        selected_all(a, "pic", &mut ps);
        pics += ps.len();
        let mut ds = vec![];
        selected_all(a, "relIds", &mut ds);
        for d in ds {
            if let Some(id) = d.attr("r:dm") {
                dgms.push(id)
            }
        }
        let mut ss = vec![];
        selected_all(a, "sp", &mut ss);
        for s in ss {
            let mut ts = vec![];
            selected_all(s, "t", &mut ts);
            let t = ts.iter().map(|e| e.text()).collect::<Vec<_>>().join(" ");
            if !t.trim().is_empty() {
                texts.push(t.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
    }
    (texts, pics, charts, dgms)
}
// The grading extractor needs only the cells actually referenced by this
// ChartEx data source. Do not construct a second whole-workbook screen model.
fn source_cells(
    z: &ZipArchive,
    names: &[(String, String, bool)],
    shared: &[String],
    cur: usize,
    defs: &[Definition],
    m: &Json,
    budget: &mut usize,
) -> Vec<Json> {
    let mut sheets: Vec<Json> = names
        .iter()
        .enumerate()
        .map(|(i, (name, _, _))| {
            Json::obj()
                .with("name", name)
                .with("workbookSheetIndex", i)
                .with("cells", Json::obj())
        })
        .collect();
    let mut requested =
        std::collections::BTreeMap::<usize, std::collections::BTreeSet<String>>::new();
    let mut refs: Vec<String> = ["categoryRef", "valueRef", "titleRef"]
        .iter()
        .map(|k| m.get(k).str_or(""))
        .collect();
    for ser in m.get("series").as_arr().iter().take(10) {
        let r = ser.get("ref");
        refs.extend(["name", "cats", "vals"].iter().map(|k| r.get(k).str_or("")));
    }
    for f in refs {
        let Some(r) = reference(&f, cur, &sheets, defs, 0) else {
            continue;
        };
        let cols = r.last.0 - r.first.0 + 1;
        let rows = r.last.1 - r.first.1 + 1;
        if cols.max(rows) > MAX_POINTS
            || cols.min(rows) > MAX_LEVELS
            || cols * rows > MAX_POINTS * MAX_LEVELS
        {
            continue;
        }
        let set = requested.entry(r.sheet).or_default();
        for row in r.first.1..=r.last.1 {
            for col in r.first.0..=r.last.0 {
                set.insert(format!("{}{row}", col_letters(col)));
            }
        }
    }
    for (i, refs) in requested {
        let Some((_, path, _)) = names.get(i) else {
            continue;
        };
        // Explicit budget: excessive sources remain an unresolved reference, not
        // a guessed value or another sheet. No workbook evaluator or external data.
        let Some(xml) = z
            .read_exact_bounded(path, (16 << 20).min(*budget))
            .and_then(|b| String::from_utf8(b).ok())
        else {
            continue;
        };
        *budget = budget.saturating_sub(xml.len());
        let Ok(t) = checked_tree(&xml) else { continue };
        let Some(sd) = t.path(&["worksheet", "sheetData"]) else {
            continue;
        };
        let mut cells = std::collections::BTreeMap::new();
        let mut duplicate = std::collections::BTreeSet::new();
        for row in sd.kids_named("row") {
            for c in row.kids_named("c") {
                let Some(key) = c
                    .attr("r")
                    .map(|v| v.to_ascii_uppercase())
                    .filter(|v| refs.contains(v))
                else {
                    continue;
                };
                let raw = c.kid("v").map(El::text).unwrap_or_default();
                let kind = c.attr("t").unwrap_or_default();
                let value = match kind.as_str() {
                    "s" => raw
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| shared.get(i))
                        .cloned()
                        .unwrap_or_default(),
                    "inlineStr" => c.kid("is").map(x_string).unwrap_or_default(),
                    _ => raw.clone(),
                };
                let mut j = Json::obj().with("v", clip(&value, 512));
                if kind.is_empty() || kind == "n" {
                    j.set("num", num(&raw));
                }
                if cells.insert(key.clone(), j).is_some() {
                    duplicate.insert(key);
                }
            }
        }
        for key in duplicate {
            cells.remove(&key);
        }
        sheets[i].set("cells", Json::Obj(cells.into_iter().collect()));
    }
    sheets
}
/// Resolve missing chart caches against the explicitly related, embedded .xlsx
/// package. The caller limits the compressed workbook and all decompressed XML
/// with a shared presentation budget. No nested drawings, formulas, or network.
pub(super) fn fill_embedded(m: &mut Json, z: &ZipArchive<'_>, budget: &mut usize) -> Option<()> {
    if m.get("unsupported").as_str().is_some() {
        return None;
    }
    let wb =
        String::from_utf8(z.read_exact_bounded("xl/workbook.xml", MAX_PART.min(*budget))?).ok()?;
    *budget -= wb.len();
    let t = checked_tree(&wb).ok()?;
    let list = t.path(&["workbook", "sheets"])?;
    if list.kids_named("sheet").count() > 256 {
        return None;
    }
    let relation_xml = String::from_utf8(
        z.read_exact_bounded("xl/_rels/workbook.xml.rels", (512 << 10).min(*budget))?,
    )
    .ok()?;
    *budget -= relation_xml.len();
    let rel_tree = checked_tree(&relation_xml).ok()?;
    let mut rels = HashMap::new();
    let mut relation_ids = std::collections::BTreeSet::new();
    for r in rel_tree.kid("Relationships")?.kids_named("Relationship") {
        let id = r.attr("Id")?;
        if !relation_ids.insert(id.clone()) {
            return None;
        }
        if r.attr("TargetMode")
            .is_some_and(|v| !v.eq_ignore_ascii_case("Internal"))
            || r.attr("Type").is_some_and(|v| !v.ends_with("/worksheet"))
        {
            continue;
        }
        rels.insert(id, r.attr("Target")?);
    }
    let mut names = Vec::new();
    for s in list.kids_named("sheet") {
        let name = s.attr("name")?;
        let id = s.attr("r:id")?;
        let part = rels
            .get(&id)
            .and_then(|target| super::super::office::ppt_part("xl", target))
            .filter(|p| p.starts_with("xl/worksheets/") && p.ends_with(".xml"))?;
        names.push((name, part, false));
    }
    let mut shared = vec![];
    if z.names().contains(&"xl/sharedStrings.xml") {
        let xml = String::from_utf8(
            z.read_exact_bounded("xl/sharedStrings.xml", (4 << 20).min(*budget))?,
        )
        .ok()?;
        *budget -= xml.len();
        let t = checked_tree(&xml).ok()?;
        for si in t.kid("sst")?.kids_named("si") {
            if shared.len() >= 32768 {
                return None;
            }
            shared.push(clip(&x_string(si), 512));
        }
    }
    let defs = definitions_in(&t);
    // A PowerPoint chart cell reference has no active worksheet. Unqualified
    // A1 may resolve only if the embedded workbook has exactly one sheet.
    let cur = if names.len() == 1 { 0 } else { usize::MAX };
    let cells = source_cells(z, &names, &shared, cur, &defs, m, budget);
    fill(m, cur, &cells, &defs);
    Some(())
}
type BookSource<'a> = (
    &'a ZipArchive<'a>,
    &'a [(String, String, bool)],
    &'a [String],
    usize,
    &'a mut usize,
);

pub(in super::super) fn extended_text_in_book(
    xml: &str,
    zip: &ZipArchive,
    sheets: &[(String, String, bool)],
    shared: &[String],
    cur: usize,
    budget: &mut usize,
) -> Option<String> {
    extended_text_from(xml, Some((zip, sheets, shared, cur, budget)))
}
pub(in super::super) fn extended_text(xml: &str) -> Option<String> {
    extended_text_from(xml, None)
}
fn extended_text_from(xml: &str, book: Option<BookSource<'_>>) -> Option<String> {
    if xml.len() > MAX_PART || !xml.contains("chartData") {
        return None;
    }
    let t = checked_tree(xml).ok()?;
    let r = t.kid("chartSpace")?;
    r.kid("chartData")?;
    let ch = r.kid("chart")?;
    if ch
        .kid("plotArea")?
        .deep("series")?
        .attr("layoutId")
        .as_deref()
        != Some("treemap")
    {
        return None;
    }
    let mut m = extended(r, ch, &HashMap::new());
    let refs = (
        m.get("categoryRef").str_or(""),
        m.get("valueRef").str_or(""),
    );
    if let Some((z, names, shared, cur, budget)) = book {
        let defs = definitions(z);
        let source = source_cells(z, names, shared, cur, &defs, &m, budget);
        fill(&mut m, cur, &source, &defs);
    } else {
        fill(&mut m, 0, &[], &[]);
    }
    let title = m.get("title").str_or("");
    let mut s = if title.is_empty() {
        "Диаграмма: дерево (treemap), без сохранённого заголовка".to_owned()
    } else {
        format!("Диаграмма: дерево (treemap), заголовок «{title}»")
    };
    if !refs.0.is_empty() || !refs.1.is_empty() {
        s.push_str(&format!(
            "\n  Источник категорий: {}; размеры: {}.",
            refs.0, refs.1
        ));
    }
    if !m.get("tree").as_arr().is_empty() {
        for row in m.get("tree").as_arr().iter().take(60) {
            s.push_str(&format!(
                "\n  {} = {}",
                row.get("path").str_list().join(" → "),
                row.get("value").str_or("")
            ))
        }
        if m.get("tree").as_arr().len() > 60 {
            s.push_str("\n  … список сокращён");
        }
    } else {
        s.push_str(
            "\n  Нет доступных однозначно связанных данных для построения; ссылки не вычислялись.",
        );
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chartex_sparse_cache_uses_exact_data_id_title_and_levels() {
        let xml = r#"<cx:chartSpace><cx:chartData>
        <cx:data id="9"><cx:strDim type="cat"><cx:lvl ptCount="1"><cx:pt idx="0">Wrong decoy</cx:pt></cx:lvl></cx:strDim><cx:numDim type="size"><cx:lvl ptCount="1"><cx:pt idx="0">999</cx:pt></cx:lvl></cx:numDim></cx:data>
        <cx:data id="7"><cx:strDim type="cat"><cx:lvl ptCount="4"><cx:pt idx="0">One</cx:pt><cx:pt idx="1">Two</cx:pt><cx:pt idx="2">Three</cx:pt><cx:pt idx="3">Four</cx:pt></cx:lvl>
        <cx:lvl ptCount="4"><cx:pt idx="0">Group A</cx:pt><cx:pt idx="2">Group B</cx:pt></cx:lvl></cx:strDim>
        <cx:numDim type="size"><cx:lvl ptCount="4"><cx:pt idx="0">12</cx:pt><cx:pt idx="2">36</cx:pt><cx:pt idx="3">0</cx:pt></cx:lvl></cx:numDim></cx:data></cx:chartData>
        <cx:chart><cx:title><cx:tx><cx:rich><a:p><a:r><a:t>Stored title</a:t></a:r></a:p></cx:rich></cx:tx><cx:txPr><a:p><a:r><a:t>Stored title</a:t></a:r></a:p></cx:txPr></cx:title>
        <cx:plotArea><cx:plotAreaRegion><cx:series layoutId="treemap"><cx:dataId val="7"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#;
        let t = tree(xml);
        let r = t.kid("chartSpace").unwrap();
        let mut m = extended(r, r.kid("chart").unwrap(), &HashMap::new());
        fill(&mut m, 0, &[], &[]);
        assert_eq!(m.get("title").as_str(), Some("Stored title"));
        let rows = m.get("tree").as_arr();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("path").str_list(), vec!["Group A", "One"]);
        assert_eq!(rows[1].get("path").str_list(), vec!["Group B", "Three"]);
        assert_eq!(rows[0].get("value").as_f64(), Some(12.0));
        assert_eq!(rows[1].get("value").as_f64(), Some(36.0));
        assert_eq!(m.get("treeSkipped").as_f64(), Some(2.0));
        let text = extended_text(xml).unwrap();
        assert_eq!(text.matches("Stored title").count(), 1);
        assert!(text.contains("Group B → Three = 36") && !text.contains("Wrong decoy"));
        for changed in [
            xml.replace("idx=\"2\">36", "idx=\"0\">36"),
            xml.replace("idx=\"2\">36", "idx=\"900000000\">36"),
        ] {
            let t = tree(&changed);
            let r = t.kid("chartSpace").unwrap();
            assert_eq!(
                extended(r, r.kid("chart").unwrap(), &HashMap::new())
                    .get("unsupported")
                    .as_str(),
                Some("chart_limits")
            );
        }
    }

    #[test]
    fn chart_ref_resolves_scoped_literal_only() {
        let sheets = vec![
            Json::obj()
                .with("name", "Dashboard")
                .with("workbookSheetIndex", 0),
            Json::obj()
                .with("name", "Data sheet")
                .with("workbookSheetIndex", 2),
        ];
        let defs = vec![
            Definition {
                name: "_xlchart.v1.1".into(),
                reference: "'Data sheet'!$A$2:$B$6".into(),
                scope: Some(0),
            },
            Definition {
                name: "_xlchart.v1.1".into(),
                reference: "[external.xlsx]Sheet!$Y$1:$Y$5".into(),
                scope: None,
            },
            Definition {
                name: "evil".into(),
                reference: "INDIRECT(\"A1\")".into(),
                scope: None,
            },
        ];
        let r = reference("_xlchart.v1.1", 0, &sheets, &defs, 0).unwrap();
        assert_eq!((r.sheet, r.first, r.last), (1, (0, 2), (1, 6)));
        for f in [
            "_xlchart.v1.1",
            "evil",
            "'Missing sheet'!A1",
            "[external.xlsx]Sheet!A1",
            "A1:XFD1048576",
            "A1, B1",
            "A1:$B$9999999",
        ] {
            assert!(reference(f, 1, &sheets, &defs, 0).is_none(), "{f}");
        }
    }

    #[test]
    fn chart_anchor_limits_are_bounded_and_alternatives_are_not_evidence_twice() {
        let mut z = ZipWriter::new();
        z.add_str(
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="Dashboard" r:id="w"/></sheets></workbook>"#,
        );
        z.add_str("xl/_rels/workbook.xml.rels",r#"<Relationships><Relationship Id="w" Target="worksheets/sheet.xml"/></Relationships>"#);
        z.add_str(
            "xl/worksheets/sheet.xml",
            r#"<worksheet><sheetData/><drawing r:id="dr"/></worksheet>"#,
        );
        z.add_str("xl/worksheets/_rels/sheet.xml.rels",r#"<Relationships><Relationship Id="dr" Target="../drawings/drawing.xml"/></Relationships>"#);
        let drawing = r#"<xdr:wsDr>
        <mc:AlternateContent><mc:Choice><xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:row>100</xdr:row></xdr:from><xdr:ext cx="952500" cy="952500"/><cx:chart r:id="ch"/></xdr:oneCellAnchor></mc:Choice><mc:Fallback><xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:row>100</xdr:row></xdr:from><xdr:sp><a:t>Unsupported by Excel</a:t></xdr:sp></xdr:oneCellAnchor></mc:Fallback></mc:AlternateContent>
        <xdr:oneCellAnchor><xdr:from><xdr:col>16384</xdr:col><xdr:row>1048576</xdr:row></xdr:from><xdr:ext cx="9e100" cy="9e100"/><cx:chart r:id="ch"/></xdr:oneCellAnchor>
        <xdr:absoluteAnchor><xdr:pos x="NaN" y="1"/><xdr:ext cx="952500" cy="952500"/><cx:chart r:id="ch"/></xdr:absoluteAnchor>
        </xdr:wsDr>"#;
        z.add_str("xl/drawings/drawing.xml", drawing);
        z.add_str("xl/drawings/_rels/drawing.xml.rels",r#"<Relationships><Relationship Id="ch" Target="../charts/chartEx1.xml"/></Relationships>"#);
        z.add_str("xl/charts/chartEx1.xml",r#"<cx:chartSpace><cx:chartData/><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="waterfall"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#);
        let m = xlsx_model(&z.finish()).unwrap();
        let sheet = m.get("sheets").idx(0);
        assert_eq!(sheet.get("rows").as_f64(), Some(X_MAX_ROWS as f64));
        assert_eq!(sheet.get("cols").as_f64(), Some(X_MAX_COLS as f64));
        assert!(sheet.get("truncated").bool_or(false));
        assert!(sheet.get("cells").as_obj().is_empty());
        assert_eq!(sheet.get("drawings").as_arr().len(), 3);
        assert!(sheet.get("drawings").idx(1).get("ext").is_null());
        assert!(sheet.get("drawings").idx(2).get("absolute").is_null());
        assert!(m.to_string().len() < 25_000, "No grid-sized allocation");
        let (texts, _, charts, _) = drawing_inventory(drawing);
        assert!(texts.is_empty());
        assert_eq!(charts, vec!["ch", "ch", "ch"]);
    }
}
