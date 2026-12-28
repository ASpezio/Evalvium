//! Local, read-only observations. Nothing here determines authorship or changes a grade.
#[cfg(not(feature = "journal-only"))]
use super::{core, vault};
use super::{
    core::{Core, Work, Workspace},
    detect::{self, Material},
    docview::{checked_tree, El},
    history,
    json::Json,
    text,
    zip::ZipArchive,
};
use std::collections::{BTreeMap, HashSet};

pub(super) fn scope(core: &Core, ws: &Workspace, w: &Work) -> String {
    // Unclassified submissions must not become a comparison cohort.
    if w.group.trim().is_empty() {
        return format!("single:{}", w.id);
    }
    if w.free_check() {
        return Json::from(vec![
            w.group.clone(),
            "__free".into(),
            w.semester.clone(),
            w.free_note.clone().unwrap_or_default(),
        ])
        .to_string();
    }
    let Some(set) = core.set_for_work(ws, w) else {
        return format!("single:{}", w.id);
    };
    Json::from(vec![w.group.clone(), set.id.clone(), w.semester.clone()]).to_string()
}

fn label(core: &Core, ws: &Workspace, w: &Work) -> Json {
    let (author, _) = core.student_of(ws, w);
    Json::obj()
        .with("id", &w.id)
        .with("author", author)
        .with("name", &w.name)
        .with("group", &w.group)
        .with("semester", &w.semester)
        .with(
            "assignment",
            core.set_for_work(ws, w).map(|s| s.code.clone()),
        )
}

fn attr(node: Option<&El>, key: &str) -> Option<String> {
    node.and_then(|n| n.attr(key)).filter(|v| !v.is_empty())
}
fn num(node: Option<&El>, key: &str) -> Option<f64> {
    attr(node, key)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}
fn visible_text(p: &El) -> String {
    // Match the visible extraction: only direct XML text nodes of paragraphs.
    // Unknown/inherited hidden properties are not evidence of absence.
    let mut runs = Vec::new();
    p.all("r", &mut runs);
    runs.into_iter()
        .filter(|r| {
            let hidden = r.kid("rPr").and_then(|v| v.kid("vanish"));
            !hidden
                .is_some_and(|h| !matches!(h.attr("w:val").as_deref(), Some("0" | "false" | "off")))
        })
        .flat_map(|r| r.kids_named("t").map(El::text))
        .collect()
}

fn docx_facts(bytes: &[u8]) -> Result<Json, String> {
    #[cfg(not(test))]
    {
        super::parser_worker::word_facts(bytes)
    }
    #[cfg(test)]
    {
        docx_facts_inner(bytes)
    }
}
pub(super) fn docx_facts_inner(bytes: &[u8]) -> Result<Json, String> {
    let zip = ZipArchive::open(bytes)?;
    let xml = zip
        .read_string("word/document.xml")
        .ok_or("Missing word/document.xml")?;
    let tree = checked_tree(&xml)?;
    let body = tree
        .path(&["document", "body"])
        .ok_or("Missing Word body")?;
    let mut sections = Vec::new();
    body.all("sectPr", &mut sections);
    let sect = sections
        .into_iter()
        .take(1000)
        .map(|s| {
            let m = s.kid("pgMar");
            let mm = |key| {
                num(m, key)
                    .filter(|v| *v >= 0.0 && *v <= 31_680.0)
                    .map(|v| (v / 1440.0 * 25.4 * 10.0).round() / 10.0)
            };
            Json::obj()
                .with("left", mm("w:left"))
                .with("right", mm("w:right"))
                .with("top", mm("w:top"))
                .with("bottom", mm("w:bottom"))
        })
        .collect();
    let mut pars = Vec::new();
    body.all("p", &mut pars);
    let mut explicit_fonts = BTreeMap::<String, usize>::new();
    let mut sizes = BTreeMap::<u64, usize>::new();
    let mut unknown_font = 0usize;
    let mut unknown_size = 0usize;
    let mut first = Vec::new();
    let mut explicit_break = false;
    for p in pars.iter().take(30_000) {
        let content = visible_text(p);
        if !explicit_break && first.len() < 18 && !content.trim().is_empty() {
            first.push(content.chars().take(200).collect::<String>());
        }
        if p.kid("pPr")
            .and_then(|r| r.kid("pageBreakBefore"))
            .is_some_and(|e| !matches!(e.attr("w:val").as_deref(), Some("0" | "false" | "off")))
        {
            explicit_break = true;
        }
        let mut runs = Vec::new();
        p.all("r", &mut runs);
        for r in runs {
            if r.kids_named("br")
                .any(|x| x.attr("w:type").as_deref() == Some("page"))
            {
                explicit_break = true;
            }
            let n = r
                .kids_named("t")
                .map(|v| v.text().chars().filter(|c| !c.is_whitespace()).count())
                .sum::<usize>();
            if n == 0 {
                continue;
            }
            let rpr = r.kid("rPr");
            if rpr
                .and_then(|x| x.kid("vanish"))
                .is_some_and(|x| !matches!(x.attr("w:val").as_deref(), Some("0" | "false" | "off")))
            {
                continue;
            }
            // Do not guess Word defaults or theme substitutions. Report literal declarations.
            let f = rpr.and_then(|v| v.kid("rFonts"));
            if let Some(name) = attr(f, "w:ascii").or_else(|| attr(f, "w:hAnsi")) {
                *explicit_fonts
                    .entry(name.chars().take(80).collect())
                    .or_default() += n;
            } else {
                unknown_font += n;
            }
            if let Some(sz) =
                num(rpr.and_then(|x| x.kid("sz")), "w:val").filter(|v| *v >= 2.0 && *v <= 1000.0)
            {
                *sizes.entry(sz.round() as u64).or_default() += n;
            } else {
                unknown_size += n;
            }
        }
    }
    let style_root = zip
        .read_string("word/styles.xml")
        .and_then(|x| checked_tree(&x).ok());
    let defaults = style_root
        .as_ref()
        .and_then(|x| x.path(&["styles", "docDefaults", "rPrDefault", "rPr"]));
    let def_font = attr(defaults.and_then(|x| x.kid("rFonts")), "w:ascii")
        .or_else(|| attr(defaults.and_then(|x| x.kid("rFonts")), "w:hAnsi"));
    let def_size = num(defaults.and_then(|x| x.kid("sz")), "w:val")
        .filter(|v| *v > 0.0 && *v <= 1000.0)
        .map(|v| v / 2.0);
    Ok(Json::obj()
        .with("kind", "docx")
        .with("sections", Json::Arr(sect))
        .with(
            "fonts",
            Json::Arr(
                explicit_fonts
                    .into_iter()
                    .take(80)
                    .map(|(name, n)| Json::obj().with("name", name).with("chars", n))
                    .collect(),
            ),
        )
        .with(
            "sizes",
            Json::Arr(
                sizes
                    .into_iter()
                    .take(80)
                    .map(|(sz, n)| Json::obj().with("pt", sz as f64 / 2.0).with("chars", n))
                    .collect(),
            ),
        )
        .with("unknown_font_chars", unknown_font)
        .with("unknown_size_chars", unknown_size)
        .with("default_font", def_font)
        .with("default_size", def_size)
        .with("opening", first.join("\n"))
        .with("explicit_break", explicit_break)
        .with("paragraphs", pars.len())
        .with("partial", pars.len() > 30_000))
}
fn normalized_heading(line: &str) -> String {
    let s = line.trim().trim_start_matches(|c: char| {
        c.is_ascii_digit() || matches!(c, '.' | ')' | '(' | ':' | '-' | ' ')
    });
    text::norm(s)
}
fn checklist(line: &str, text_body: &str) -> Option<String> {
    let aliases: Vec<_> = line
        .split('|')
        .map(text::norm)
        .filter(|s| !s.is_empty())
        .collect();
    text_body
        .lines()
        .find(|l| {
            let n = normalized_heading(l);
            aliases.iter().any(|a| a == &n)
        })
        .map(|l| l.trim().chars().take(240).collect())
}
pub(super) fn validate(cfg: &Json) -> Result<(), String> {
    let bad = || "Некорректные параметры локальной проверки документа.".to_owned();
    if !matches!(cfg, Json::Obj(_)) {
        return Err(bad());
    }
    let profiles = cfg.get("profiles").as_arr();
    if profiles.len() > 1000 {
        return Err(bad());
    }
    let mut keys = HashSet::new();
    for p in profiles {
        let key = p.get("assignment_id").as_str().ok_or_else(bad)?;
        if key.len() > 1000
            || !keys.insert(key)
            || p.get("sections").as_arr().len() > 40
            || p.get("sections")
                .as_arr()
                .iter()
                .any(|r| r.as_str().is_none_or(|s| s.chars().count() > 500))
            || p.get("font")
                .as_str()
                .is_some_and(|s| s.chars().count() > 80)
        {
            return Err(bad());
        }
        for (k, max) in [
            ("size", 100.0),
            ("margin", 100.0),
            ("min_words", 1_000_000.0),
            ("min_pages", 10_000.0),
        ] {
            if !p.get(k).is_null()
                && p.get(k)
                    .as_f64()
                    .is_none_or(|n| !n.is_finite() || n < 0.0 || n > max)
            {
                return Err(bad());
            }
        }
    }
    let late = cfg.get("late");
    if !late.is_null()
        && (!matches!(late.get("mode").as_str(), Some("max" | "per_day"))
            || late.get("enabled").as_bool().is_none()
            || late
                .get("grace_hours")
                .as_f64()
                .is_none_or(|v| !(0.0..=720.0).contains(&v))
            || late
                .get("max")
                .as_f64()
                .is_none_or(|v| !(2.0..=5.0).contains(&v))
            || late
                .get("per_day")
                .as_f64()
                .is_none_or(|v| !(0.5..=3.0).contains(&v)))
    {
        return Err(bad());
    }
    Ok(())
}

fn settings_for(core: &Core, ws: &Workspace, w: &Work) -> Json {
    let st = core.settings();
    let cfg = st.get("document_review");
    let key = core
        .set_for_work(ws, w)
        .map(|s| s.id.as_str())
        .unwrap_or("");
    cfg.get("profiles")
        .as_arr()
        .iter()
        .find(|x| x.get("assignment_id").as_str() == Some(key))
        .cloned()
        .unwrap_or_else(|| Json::obj().with("assignment_id", key))
}
fn current<'a>(ws: &'a Workspace, id: &str) -> Result<&'a Work, String> {
    ws.works
        .iter()
        .find(|w| w.id == id)
        .ok_or("Работа не найдена. Обновите список.".into())
}
fn task_text(core: &Core, ws: &Workspace, w: &Work) -> Option<String> {
    let set = core.set_for_work(ws, w)?;
    let scan = core.scan(ws, w);
    let shown = scan.variant_shown();
    let chosen = if scan.variant_source == "content" {
        None
    } else {
        scan.variant_used.as_deref().or(shown.as_deref())
    };
    let v = if let Some(id) = chosen.filter(|v| !v.is_empty()) {
        set.variant(id)
    } else if set.variants.len() == 1 {
        set.variants.values().next()
    } else {
        None
    }?;
    (!v.task_visible.trim().is_empty()).then(|| v.task_visible.clone())
}

#[cfg(not(feature = "journal-only"))]
fn audit(core: &Core, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = current(&ws, &p.get("id").str_or(""))?;
    w.require_current()?;
    let cfg = settings_for(core, &ws, w);
    let main_ext = core::ext_of(&w.path);
    let is_visual = w.images > 0
        || !w.pages.is_empty()
        || w.needs_pdf
        || !w.pending_pdf.is_empty()
        || w.transcribed;
    let limited = is_visual || w.needs_pdf || !w.notes.is_empty();
    let body = w.comparison_source();
    let scan = core.scan(&ws, w);
    let words = text::words(body).len();
    let lines = body.lines().filter(|l| !l.trim().is_empty()).count();
    let headings = cfg
        .get("sections")
        .str_list()
        .into_iter()
        .take(40)
        .map(|l| {
            let found = checklist(&l, body);
            Json::obj()
                .with("name", l)
                .with("found", found.is_some())
                .with("quote", found)
        })
        .collect();
    let files = std::iter::once(&w.path)
        .chain(w.sources.iter())
        .take(30)
        .enumerate()
        .map(|(i, path)| {
            let ext = core::ext_of(path);
            let facts = if ext == "docx" {
                vault::read_document(path)
                    .ok()
                    .and_then(|b| docx_facts(&b).ok())
                    .unwrap_or_else(|| Json::obj().with("kind", "unknown"))
            } else {
                Json::obj().with("kind", ext.as_str())
            };
            facts.with("index", i).with("name", core::file_name(path))
        })
        .collect();
    let mut repeats = BTreeMap::<String, (usize, String)>::new();
    for line in body.lines().take(100_000) {
        let key = text::norm(line);
        if key.split_whitespace().count() >= 10 && key.len() <= 1500 {
            let r = repeats
                .entry(key)
                .or_insert((0, line.trim().chars().take(300).collect()));
            r.0 += 1;
        }
    }
    let repeats: Vec<Json> = repeats
        .into_values()
        .filter(|(n, _)| *n >= 3)
        .take(10)
        .map(|(n, s)| Json::obj().with("count", n).with("quote", s))
        .collect();
    let placeholders: Vec<_> = scan
        .evidence
        .iter()
        .filter(|e| e.kind == "placeholder")
        .map(|e| Json::obj().with("note", &e.what).with("quote", &e.snippet))
        .take(15)
        .collect();
    let opening = body
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(18)
        .collect::<Vec<_>>()
        .join("\n");
    let opened = text::norm(&opening);
    let title_markers = [
        "титульный лист",
        "выполнил",
        "выполнила",
        "проверил",
        "проверила",
        "submitted by",
        "prepared by",
        "reviewed by",
        "title page",
    ]
    .iter()
    .filter(|k| opened.contains(**k))
    .map(|s| s.to_string())
    .collect::<Vec<_>>();
    let due = core.deadline_of(&ws, w);
    let submitted = w.submitted_at(&core.data_dir);
    let o = ws.outcomes.get(&w.id);
    let deadline = Json::obj()
        .with("due", due)
        .with("recorded", submitted)
        .with(
            "source",
            if w.confirmed_student
                && std::path::Path::new(&w.path).starts_with(core.data_dir.join("moodle"))
            {
                "lms"
            } else {
                "file"
            },
        )
        .with("base", o.and_then(|o| o.grade))
        .with("current", o.and_then(|o| o.final_grade()))
        .with("review_token", super::feedback::card_token(core, &ws, w));
    Ok(Json::obj()
        .with("config", cfg)
        .with("format", main_ext)
        .with("words", words)
        .with("lines", lines)
        .with("limited", limited)
        .with("visual", is_visual)
        .with("files", Json::Arr(files))
        .with("title_markers", title_markers.clone())
        .with(
            "title_only_candidate",
            !title_markers.is_empty() && words <= 120 && !is_visual && lines <= 18,
        )
        .with("checklist", Json::Arr(headings))
        .with("repeats", Json::Arr(repeats))
        .with("placeholders", Json::Arr(placeholders))
        .with("deadline", deadline))
}

// Manual comparison with the actual visible condition, excluding the answer key.
fn compare_task(core: &Core, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = current(&ws, &p.get("id").str_or(""))?;
    w.require_current()?;
    let condition = task_text(core, &ws, w).ok_or("Нет однозначно выбранного текста задания.")?;
    let a = w.comparison_material();
    let b = Material::new(&condition, false, &[]);
    let ha = a.hashes();
    let hb = b.hashes();
    let common = ha.intersection(&hb).copied().collect::<HashSet<_>>();
    let ignore = HashSet::new();
    let segment = |x: &Material, y: &Material| {
        Json::Arr(
            x.marks(y, &common, &ignore)
                .into_iter()
                .map(|(t, k)| Json::Arr(vec![Json::from(t), Json::from(k as i64)]))
                .collect(),
        )
    };
    Ok(Json::obj()
        .with("work", segment(&a, &b))
        .with("task", segment(&b, &a))
        .with("common", common.len())
        .with("work_fragments", ha.len())
        .with("task_fragments", hb.len()))
}

fn same_author(core: &Core, ws: &Workspace, a: &Work, b: &Work) -> bool {
    if a.group.is_empty() || a.group != b.group {
        return false;
    }
    if !(a.confirmed_student || !a.approved_authors.is_empty())
        || !(b.confirmed_student || !b.approved_authors.is_empty())
    {
        return false;
    }
    let (aa, ka) = core.authors(ws, a);
    let (bb, kb) = core.authors(ws, b);
    ka && kb && aa.len() == 1 && bb.len() == 1 && !aa[0].is_empty() && aa == bb
}
pub(super) fn manual_pair_allowed(core: &Core, ws: &Workspace, a: &Work, b: &Work) -> bool {
    a.id != b.id && (scope(core, ws, a) == scope(core, ws, b) || same_author(core, ws, a, b))
}
pub(super) fn pair_ignored(core: &Core, ws: &Workspace, a: &Work, b: &Work) -> HashSet<u64> {
    let mut h = HashSet::new();
    for w in [a, b] {
        if let Some(v) = ws.comparison_ignored.get(&scope(core, ws, w)) {
            h.extend(v.iter().copied());
        }
        if let Some(s) = core.set_for_work(ws, w) {
            for v in s.variants.values() {
                h.extend(detect::shingle_set(&v.task_visible));
                h.extend(detect::shingle_set(&v.key));
            }
            h.extend(detect::shingle_set(&s.example));
            h.extend(detect::shingle_set(&s.general_key));
        }
    }
    h
}

// A teacher's example is a distinct uploaded assignment document. Never
// silently select an example from another assignment or a student submission.
fn reference_docs<'a>(
    ws: &'a Workspace,
    set_id: &str,
) -> impl Iterator<Item = &'a super::assign::TaskDoc> {
    let set_id = set_id.to_owned();
    ws.tasks.iter().filter(move |r| {
        r.kind == super::assign::DocKind::Example
            && r.set_id() == set_id
            && matches!(
                super::core::ext_of(&r.path).as_str(),
                "txt" | "docx" | "pdf"
            )
    })
}

const REF_PAGE: usize = 40;
const REF_TEXT: usize = 100_000;
const REF_BYTES: u64 = 16 * 1024 * 1024;

#[cfg(not(feature = "journal-only"))]
fn reference_group(core: &Core, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let anchor = current(&ws, &p.get("id").str_or(""))?;
    if anchor.free_check() || anchor.group.trim().is_empty() {
        return Err("Выберите работу с группой и заданием.".into());
    }
    let set = core
        .set_for_work(&ws, anchor)
        .ok_or("Выберите работу с группой и заданием.")?;
    let reference_id = p.get("reference_id").str_or("");
    let sample = reference_docs(&ws, &set.id)
        .find(|r| r.id == reference_id)
        .ok_or("Выберите загруженный образец этого задания.")?;
    let ext = core::ext_of(&sample.path);
    if std::fs::metadata(&sample.path)
        .ok()
        .is_some_and(|m| m.len() > REF_BYTES + 65536)
    {
        return Err("Образец больше ограничения 16 МиБ.".into());
    }
    let bytes =
        vault::read_document(&sample.path).map_err(|_| "Исходный файл образца недоступен.")?;
    if bytes.len() as u64 > REF_BYTES {
        return Err("Образец больше ограничения 16 МиБ.".into());
    }
    // PDF.js provides the imported text layer. No PDF text from a scan is
    // inferred, and this snapshot is explicitly labelled by the interface.
    let (reference_text, partial, snapshot) = if ext == "pdf" {
        (super::docx::visible_of(&sample.marked), true, true)
    } else {
        let ex = core::extract_safe(&sample.path, &bytes)?;
        (ex.visible(), ex.images > 0 || !ex.notes.is_empty(), false)
    };
    let clip = |s: &str| s.chars().take(REF_TEXT).collect::<String>();
    let reference_clipped = clip(&reference_text);
    let ref_partial = partial || reference_clipped.len() < reference_text.len();
    let reference = Material::new(&reference_clipped, false, &[]);
    let mut ignored = HashSet::new();
    for variant in set.variants.values() {
        ignored.extend(detect::shingle_set(&variant.task_visible));
    }
    let hashes = |m: &Material| {
        let mut h = m.hashes();
        h.retain(|v| !ignored.contains(v));
        h
    };
    let rh = hashes(&reference);
    let reference_short = rh.len() < detect::MIN_FEATURES;
    let group_scope = scope(core, &ws, anchor);
    let cohort: Vec<_> = ws
        .works
        .iter()
        .filter(|w| scope(core, &ws, w) == group_scope)
        .collect();
    let offset = p.get("offset").i64_or(0).max(0) as usize;
    let row_id = p.get("detail_id").str_or("");
    let reference_info = Json::obj()
        .with("name", &sample.name)
        .with("format", ext)
        .with("snapshot", snapshot)
        .with("partial", ref_partial)
        .with("fragments", rh.len())
        .with("too_short", reference_short);
    let result = Json::obj()
        .with("reference", reference_info)
        .with("group", &anchor.group)
        .with("semester", &anchor.semester)
        .with("assignment", &set.code)
        .with("total", cohort.len())
        .with("offset", offset)
        .with("limit", REF_PAGE)
        .with("minimum", detect::MIN_FEATURES);
    let selected: Vec<_> = if row_id.is_empty() {
        cohort.into_iter().skip(offset).take(REF_PAGE).collect()
    } else {
        vec![cohort
            .into_iter()
            .find(|w| w.id == row_id)
            .ok_or("Эта работа не относится к выбранной группе и заданию.")?]
    };
    let mut rows = Vec::new();
    for w in selected {
        let mut row = label(core, &ws, w);
        let reason = if !matches!(core::ext_of(&w.path).as_str(), "txt" | "docx" | "pdf")
            || !w.sources.is_empty()
        {
            "format"
        } else if w.transcribed || w.needs_pdf || !w.pending_pdf.is_empty() {
            "unprepared"
        } else if w.size > REF_BYTES {
            "size"
        } else if w.require_current().is_err() {
            "unavailable"
        } else if reference_short {
            "reference_short"
        } else {
            ""
        };
        if !reason.is_empty() {
            rows.push(row.with("status", reason));
            continue;
        }
        let work_text = clip(w.comparison_source());
        let work_partial = work_text.len() < w.comparison_source().len()
            || w.images > 0
            || !w.pages.is_empty()
            || !w.notes.is_empty();
        let work = Material::new(&work_text, false, &[]);
        let wh = hashes(&work);
        row.set("work_fragments", wh.len());
        row.set("partial", work_partial);
        if wh.len() < detect::MIN_FEATURES {
            rows.push(row.with("status", "work_short"));
            continue;
        }
        let common: HashSet<_> = wh.intersection(&rh).copied().collect();
        row.set("status", "ok");
        row.set("common", common.len());
        row.set("work_only", wh.len() - common.len());
        row.set("reference_only", rh.len() - common.len());
        // Only a single selected detail is rendered and returned, not all texts.
        if !row_id.is_empty() {
            let segments = |a: &Material, b: &Material| {
                Json::Arr(
                    a.marks(b, &common, &ignored)
                        .into_iter()
                        .map(|(s, k)| Json::Arr(vec![Json::from(s), Json::from(k as i64)]))
                        .collect(),
                )
            };
            row.set("work", segments(&work, &reference));
            row.set("reference", segments(&reference, &work));
        }
        rows.push(row);
    }
    Ok(result.with("rows", Json::Arr(rows)))
}

fn plan(core: &Core, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = current(&ws, &p.get("id").str_or(""))?;
    let rows = ws
        .works
        .iter()
        .filter(|a| manual_pair_allowed(core, &ws, w, a))
        .take(500)
        .map(|a| {
            label(core, &ws, a).with("same_cohort", scope(core, &ws, w) == scope(core, &ws, a))
        })
        .collect();
    let references: Vec<Json> = if w.group.is_empty() || w.free_check() {
        vec![]
    } else {
        core.set_for_work(&ws, w)
            .map(|s| {
                reference_docs(&ws, &s.id)
                    .take(50)
                    .map(|r| {
                        Json::obj()
                            .with("id", &r.id)
                            .with("name", &r.name)
                            .with("format", super::core::ext_of(&r.path))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(Json::obj()
        .with("peers", Json::Arr(rows))
        .with("references", Json::Arr(references))
        .with("has_task", task_text(core, &ws, w).is_some()))
}

fn archive_compare(core: &Core, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = current(&ws, &p.get("id").str_or(""))?;
    w.require_current()?;
    // Archive contains legacy hashes, not source text. Never infer a cohort for old records.
    let set = core.set_for_work(&ws, w);
    let expanded = p.get("cross_cohort").bool_or(false);
    let all_codes = expanded && p.get("all_assignments").bool_or(false);
    let mut f = detect::archive_shingles(w.comparison_source());
    if let Some(s) = set {
        for v in s.variants.values() {
            for h in detect::archive_shingles(&v.task_visible) {
                f.remove(&h);
            }
            for h in detect::archive_shingles(&v.key) {
                f.remove(&h);
            }
        }
        for s in [&s.example, &s.general_key] {
            for h in detect::archive_shingles(s) {
                f.remove(&h);
            }
        }
    }
    let key = w.bundle_key();
    let mut rows = Vec::new();
    for e in history::arc_load(&core.data_dir) {
        let same = set.is_some_and(|s| {
            !e.assignment_id.is_empty()
                && e.assignment_id == s.id
                && e.group == w.group
                && e.semester == w.semester
                && !w.group.is_empty()
        });
        if !expanded && !same {
            continue;
        }
        if e.hash == key && same {
            continue;
        }
        if expanded
            && !all_codes
            && !set.is_some_and(|s| {
                e.assignment_id == s.id
                    || (!e.raw_code.is_empty() && e.raw_code == s.code)
                    || e.code == s.topic()
                    || e.code == s.code
            })
        {
            continue;
        }
        let other: HashSet<_> = e.shingles.iter().copied().collect();
        let denominator = f.len().min(other.len());
        if denominator < detect::MIN_FEATURES {
            continue;
        }
        let common = f.intersection(&other).count();
        if common == 0 {
            continue;
        }
        rows.push(
            Json::obj()
                .with("label", e.label())
                .with("group", &e.group)
                .with("semester", &e.semester)
                .with("assignment", &e.code)
                .with("same_cohort", same)
                .with("exact_fingerprint", e.hash == key)
                .with("common", common)
                .with("denominator", denominator)
                .with(
                    "score",
                    (100.0 * common as f64 / denominator as f64).round(),
                ),
        );
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.get("score").i64_or(0)));
    rows.truncate(50);
    Ok(Json::obj()
        .with("rows", Json::Arr(rows))
        .with("minimum", detect::MIN_FEATURES))
}
#[cfg(not(feature = "journal-only"))]
pub(super) fn handle(core: &Core, method: &str, p: &Json) -> Result<Json, String> {
    core.ensure_loaded()?;
    match method {
        "document_review" => audit(core, p),
        "comparison_plan" => plan(core, p),
        "compare_assignment_text" => compare_task(core, p),
        "compare_archive_text" => archive_compare(core, p),
        "compare_group_reference" => reference_group(core, p),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headings_require_exact_normalized_line() {
        assert_eq!(
            checklist("Введение|Introduction", "ПР\n1. Введение\nТекст"),
            Some("1. Введение".into())
        );
        assert!(checklist("Conclusion", "The assignment says Conclusion is required").is_none());
    }
    #[test]
    fn docx_observes_no_invented_margins_or_fonts() {
        let mut z = super::super::zip::ZipWriter::new();
        z.add("word/document.xml", b"<w:document xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'><w:body><w:p><w:r><w:rPr><w:rFonts w:ascii='Arial'/><w:sz w:val='24'/></w:rPr><w:t>abc</w:t></w:r><w:r><w:t>def</w:t></w:r></w:p><w:sectPr><w:pgMar w:left='1440'/></w:sectPr></w:body></w:document>");
        let r = docx_facts(&z.finish()).unwrap();
        assert_eq!(
            r.get("fonts").as_arr()[0].get("name").as_str(),
            Some("Arial")
        );
        assert_eq!(r.get("sections").as_arr()[0].get("left").f64_or(0.0), 25.4);
        assert!(r.get("sections").as_arr()[0].get("right").is_null());
        assert_eq!(r.get("unknown_size_chars").i64_or(0), 3);
    }
}

#[cfg(all(test, not(feature = "journal-only")))]
mod integration_tests {
    use super::*;
    use std::{fs, sync::Arc};
    fn call(c: &Arc<Core>, method: &str, data: Json) -> Json {
        super::super::json::parse(
            &super::super::api::dispatch(c, method, &data.to_string()).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn local_review_boundaries_and_no_automatic_deadline_penalty() {
        let dir = std::env::temp_dir().join(format!("pv-local-rule-{}", std::process::id()));
        let core = Core::new(
            dir.clone(),
            Arc::new(super::super::http::StdHttp),
            Arc::new(|_, _| {}),
        );
        let body = (0..60)
            .map(|i| format!("token{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let task = dir.join("ПР1.txt");
        fs::write(&task, "Условие задания. Требуется ответ.").unwrap();
        call(
            &core,
            "add_paths",
            Json::obj()
                .with("kind", "tasks")
                .with("paths", vec![task.to_string_lossy().to_string()]),
        );
        let state = call(&core, "state", Json::obj());
        let code = state.get("sets").idx(0).get("id").str_or("");
        let add = |name: &str, group: &str| {
            let p = dir.join(name);
            fs::write(&p, &body).unwrap();
            call(
                &core,
                "add_paths",
                Json::obj()
                    .with("paths", vec![p.to_string_lossy().to_string()])
                    .with("group", group)
                    .with("code", &code),
            )
            .get("added_ids")
            .idx(0)
            .str_or("")
        };
        let a = add("a.txt", "Group A");
        let b = add("b.txt", "Group A");
        let c = add("c.txt", "Group B");
        let p = call(&core, "comparison_plan", Json::obj().with("id", &a));
        assert!(p
            .get("peers")
            .as_arr()
            .iter()
            .any(|r| r.get("id").as_str() == Some(&b)));
        assert!(!p
            .get("peers")
            .as_arr()
            .iter()
            .any(|r| r.get("id").as_str() == Some(&c)));
        let mut ws = core.ws.lock().unwrap();
        assert_eq!(ws.plag.len(), 1);
        let work = ws.works.iter_mut().find(|w| w.id == a).unwrap();
        work.deadline = 100;
        work.submitted = 300;
        let work = work.clone();
        let scan = core.scan(&ws, &work);
        let v = core.finalize(
            &work,
            &scan,
            &Json::obj().with("grade", 5).with("completeness", 100),
            &core.plag_info(&ws, &a),
            "",
        );
        assert_eq!(v.grade, 5.0);
        assert!(v.violation.is_empty());
        let shp = detect::archive_shingles(&body)
            .into_iter()
            .collect::<Vec<_>>();
        let current_set = core.set_for_work(&ws, &work).unwrap();
        let entries = [
            history::ArcEntry {
                code: current_set.topic(),
                assignment_id: current_set.id.clone(),
                raw_code: current_set.code.clone(),
                semester: work.semester.clone(),
                group: work.group.clone(),
                hash: "previous-a".into(),
                student: "Synthetic A".into(),
                shingles: shp.clone(),
                ..Default::default()
            },
            history::ArcEntry {
                code: current_set.topic(),
                assignment_id: current_set.id.clone(),
                raw_code: current_set.code.clone(),
                semester: "Previous".into(),
                group: "Group B".into(),
                hash: "previous-b".into(),
                student: "Synthetic B".into(),
                shingles: shp,
                ..Default::default()
            },
        ];
        drop(ws);
        assert_eq!(history::arc_add(&dir, entries.to_vec()), 2);
        let matching = call(&core, "compare_archive_text", Json::obj().with("id", &a));
        assert_eq!(matching.get("rows").as_arr().len(), 1);
        let expanded = call(
            &core,
            "compare_archive_text",
            Json::obj().with("id", &a).with("cross_cohort", true),
        );
        assert_eq!(expanded.get("rows").as_arr().len(), 2);
        // No other student's work through direct pair request; no evaluator contact.
        assert!(super::super::api::dispatch(
            &core,
            "compare_works",
            &Json::obj().with("a", &a).with("b", &c).to_string()
        )
        .is_err());
        drop(core);
        fs::remove_dir_all(dir).unwrap();
    }
}
