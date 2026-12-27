//! Дополнительные сценарии журнала: сверенный список, архив только для чтения,
//! шаблон структуры и история одной независимой журнальной правки.
use super::{
    api,
    core::{now_s, Core},
    docview,
    journal::{self, Journal, Topic},
    journal_store,
    json::{self, Json},
    moodle,
    operations::digest,
    text, vault,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const STALE: &str = "JW_STALE";
const CONFLICT: &str = "JW_CONFLICT";
const INVALID: &str = "JW_INVALID";
const LIMIT: &str = "JW_LIMIT";
const READ: &str = "JW_HEADER";
const MAX_ROSTER: usize = 3000;
const MAX_ARCHIVE: usize = 12 << 20;
const MAX_ARCHIVES: usize = 12;
fn safe(s: &str, n: usize) -> bool {
    !s.is_empty() && s.chars().count() <= n && !s.chars().any(|c| c.is_control())
}
fn field(p: &Json, k: &str, n: usize) -> Result<String, String> {
    let x = p.get(k).str_or("").trim().to_owned();
    if !safe(&x, n) {
        Err(INVALID.into())
    } else {
        Ok(x)
    }
}
fn hash(j: &Journal) -> Result<String, String> {
    Ok(digest(j.checked_document()?.to_string().as_bytes()))
}
fn version(j: &Journal, input: &Json) -> Result<String, String> {
    Ok(digest(
        format!("{}\n{}", hash(j)?, input.to_string()).as_bytes(),
    ))
}
fn select(keys: &[String], names: &[&str]) -> Option<usize> {
    keys.iter().position(|k| names.contains(&k.as_str()))
}
fn header_key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn parse_rows(path: &str, bytes: &[u8], fallback: &str) -> Result<Vec<Json>, String> {
    let ext = super::core::ext_of(path);
    let sheets = match ext.as_str() {
        "csv" => vec![(
            "CSV".into(),
            moodle::parse_csv(&text::decode_bytes(bytes)).0,
        )],
        "xlsx" | "xlsm" => docview::xlsx_roster_rows(bytes)?,
        _ => return Err(INVALID.into()),
    };
    let mut out = Vec::new();
    let mut found = false;
    for (sheet, table) in sheets {
        let header = table.iter().take(30).enumerate().find_map(|(i, row)| {
            let keys = row.iter().map(|x| header_key(x)).collect::<Vec<_>>();
            let name = select(
                &keys,
                &[
                    "фио",
                    "фиостудента",
                    "фамилияимяотчество",
                    "студент",
                    "fullname",
                    "studentname",
                    "student",
                    "name",
                ],
            );
            let last = select(&keys, &["фамилия", "lastname", "surname", "familyname"]);
            let first = select(&keys, &["имя", "firstname", "givenname"]);
            if name.is_none() && (last.is_none() || first.is_none()) {
                return None;
            }
            let middle = select(&keys, &["отчество", "middlename", "patronymic"]);
            let group = select(
                &keys,
                &[
                    "группа",
                    "учебнаягруппа",
                    "номергруппы",
                    "шифргруппы",
                    "group",
                    "groupname",
                    "groupnumber",
                    "class",
                ],
            );
            let book = select(
                &keys,
                &[
                    "зачетка",
                    "зачетки",
                    "зачётки",
                    "зачетнойкнижки",
                    "зачётнойкнижки",
                    "номерзк",
                    "зачётка",
                    "номерзачетки",
                    "номерзачётки",
                    "зачетнаякнижка",
                    "зачётнаякнижка",
                    "номерзачетнойкнижки",
                    "номерзачётнойкнижки",
                    "recordbook",
                    "recordbooknumber",
                    "studentid",
                    "studentnumber",
                    "id",
                ],
            );
            Some((i, name, last, first, middle, group, book))
        });
        let Some((i, name, last, first, middle, group, book)) = header else {
            continue;
        };
        found = true;
        for (row_no, row) in table.iter().enumerate().skip(i + 1) {
            let at = |x: Option<usize>| x.and_then(|n| row.get(n)).map(|s| s.trim()).unwrap_or("");
            let n = if name.is_some() {
                at(name).split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                [at(last), at(first), at(middle)]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let g = if at(group).is_empty() {
                fallback
            } else {
                at(group)
            };
            let b = at(book);
            if n.is_empty() && b.is_empty() {
                continue;
            }
            if out.len() >= MAX_ROSTER {
                return Err(LIMIT.into());
            }
            out.push(
                Json::obj()
                    .with("row", out.len())
                    .with("line", row_no + 1)
                    .with("sheet", sheet.as_str())
                    .with("name", n)
                    .with("group", g)
                    .with("book", b),
            );
        }
    }
    if !found || out.is_empty() {
        return Err(READ.into());
    }
    Ok(out)
}
fn import_source(p: &Json) -> Result<(String, Vec<Json>), String> {
    let path = field(p, "path", 2048)?;
    let fallback = p.get("group").str_or("");
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 16 << 20 {
        return Err(LIMIT.into());
    }
    let bytes = vault::read_document(&path).map_err(|e| e.to_string())?;
    if bytes.len() > 16 << 20 {
        return Err(LIMIT.into());
    }
    Ok((digest(&bytes), parse_rows(&path, &bytes, &fallback)?))
}
fn clean(row: &Json) -> Result<(String, String, String), String> {
    let g = field(row, "group", 160)?;
    let n = field(row, "name", 240)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let b = row.get("book").str_or("").trim().to_owned();
    if !n.chars().any(|c| c.is_alphabetic()) || (!b.is_empty() && !safe(&b, 120)) {
        return Err(INVALID.into());
    }
    Ok((g, n, b))
}
fn conflict(j: &Journal, g: &str, n: &str, b: &str) -> bool {
    let key = journal::norm_person(n);
    let others = j
        .rosters
        .get(g)
        .into_iter()
        .flatten()
        .map(String::as_str)
        .chain(
            j.entries
                .iter()
                .filter(|e| e.group == g)
                .map(|e| e.student.as_str()),
        );
    if others.into_iter().any(|other| {
        other != n
            && (journal::norm_person(other) == key
                || j.aliases_of(g, other)
                    .iter()
                    .any(|a| journal::norm_person(a) == key))
    }) {
        return true;
    }
    let Some(known) = j.record_books.get(g) else {
        return false;
    };
    if b.is_empty() {
        return false;
    }
    known
        .iter()
        .any(|(student, id)| (student == n && id != b) || (student != n && id == b))
}
fn apply_roster(j: &mut Journal, rows: &[Json]) -> Result<usize, String> {
    if rows.is_empty() || rows.len() > MAX_ROSTER {
        return Err(INVALID.into());
    }
    let mut seen = HashSet::new();
    let mut added = 0;
    for r in rows {
        let (g, n, b) = clean(r)?;
        if !seen.insert((g.clone(), journal::norm_person(&n))) || conflict(j, &g, &n, &b) {
            return Err(CONFLICT.into());
        }
        j.ensure_group(&g);
        let roster = j.rosters.entry(g.clone()).or_default();
        if !roster.contains(&n) {
            roster.push(n.clone());
            added += 1;
        }
        if !b.is_empty() {
            j.record_books.entry(g).or_default().insert(n, b);
        }
    }
    Ok(added)
}
fn roster_preview(core: &Core, p: &Json) -> Result<Json, String> {
    let (source, mut rows) = import_source(p)?;
    let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
    let mut names = BTreeMap::<(String, String), usize>::new();
    let mut books = BTreeMap::<(String, String), usize>::new();
    for r in &rows {
        if let Ok((g, n, b)) = clean(r) {
            *names
                .entry((g.clone(), journal::norm_person(&n)))
                .or_default() += 1;
            if !b.is_empty() {
                *books.entry((g, b)).or_default() += 1;
            }
        }
    }
    for r in &mut rows {
        let status = match clean(r) {
            Ok((g, n, b))
                if !conflict(&j, &g, &n, &b)
                    && names.get(&(g.clone(), journal::norm_person(&n))) == Some(&1)
                    && (b.is_empty() || books.get(&(g.clone(), b.clone())) == Some(&1)) =>
            {
                "ok"
            }
            Ok(_) => "conflict",
            Err(_) => "invalid",
        };
        r.set("status", status);
    }
    Ok(Json::obj()
        .with("revision", version(&j, &Json::from(source))?)
        .with("rows", rows))
}
// Копия рассчитывается по фильтру ядра, но не содержит путей, вложений, IP,
// ссылок на проверку и внутренних идентификаторов. Исключительно для интерфейса.
fn scoped(core: &Arc<Core>, p: &Json, all_subjects: bool) -> Result<Json, String> {
    let g = field(p, "group", 160)?;
    let semester = field(p, "semester", 160)?;
    let subject = if all_subjects {
        String::new()
    } else {
        p.get("subject").str_or("")
    };
    let opts = Json::obj()
        .with("f_semester", semester.as_str())
        .with("f_subject", subject.as_str());
    let doc = api::journal_view(core, &opts);
    let v = doc
        .get("groups")
        .as_arr()
        .iter()
        .find(|r| r.get("name").as_str() == Some(g.as_str()))
        .ok_or(INVALID)?;
    let fields = |src: &Json, keys: &[&str]| {
        Json::Obj(
            keys.iter()
                .filter_map(|k| {
                    (!src.get(k).is_null()).then_some(((*k).to_owned(), src.get(k).clone()))
                })
                .collect(),
        )
    };
    let ts = v
        .get("topics")
        .as_arr()
        .iter()
        .map(|t| {
            fields(
                t,
                &[
                    "code",
                    "code_label",
                    "title",
                    "subject",
                    "semester",
                    "kind",
                    "issued",
                    "deadline",
                    "short",
                    "unit",
                    "no_two",
                    "no_debt",
                ],
            )
        })
        .collect::<Vec<_>>();
    let rows = v
        .get("students")
        .as_arr()
        .iter()
        .map(|s| {
            let cells = Json::Obj(
                s.get("cells")
                    .as_obj()
                    .iter()
                    .map(|(code, c)| {
                        (
                            code.clone(),
                            fields(
                                c,
                                &[
                                    "grade",
                                    "raw",
                                    "returned",
                                    "returned_debt",
                                    "missing_two",
                                    "violation",
                                    "comment",
                                    "date",
                                ],
                            ),
                        )
                    })
                    .collect(),
            );
            fields(
                s,
                &[
                    "name",
                    "avg",
                    "avg_works",
                    "avg_tests",
                    "avg_exam",
                    "att",
                    "att_pct",
                    "att_held",
                    "att_present",
                    "missing",
                    "debt_by_topic",
                    "calc",
                    "avg_own",
                    "semester_result",
                ],
            )
            .with("cells", cells)
        })
        .collect::<Vec<_>>();
    Ok(Json::obj()
        .with("group", g)
        .with("semester", semester)
        .with("subject", subject)
        .with("topics", ts)
        .with("students", rows)
        .with("lessons", v.get("lessons").clone()))
}
fn archive_info(id: &str, x: &Json) -> Json {
    Json::obj()
        .with("id", id)
        .with("group", x.get("group").clone())
        .with("semester", x.get("semester").clone())
        .with("at", x.get("at").clone())
        .with("students", x.get("students").as_arr().len())
        .with("topics", x.get("topics").as_arr().len())
}
fn make_template(j: &Journal, p: &Json) -> Result<Vec<Json>, String> {
    let g = field(p, "group", 160)?;
    let semester = field(p, "semester", 160)?;
    let subject = field(p, "subject", 160)?;
    let mut list = Vec::new();
    for code in j.codes_of(&g) {
        let t = j.topic(&g, &code);
        let tz = super::report::TZ_MIN.load(std::sync::atomic::Ordering::Relaxed) * 60;
        if t.subject != subject || j.topic_dates(&g, &code, &t, tz).1 != semester {
            continue;
        }
        let mut clean = t.clone();
        clean.subject.clear();
        clean.semester.clear();
        clean.issued.clear();
        clean.deadline.clear();
        clean.moodle.clear();
        clean.mscale.clear();
        clean.note.clear();
        // Названия тем и формы контроля, но не данные студентов и не даты.
        clean.kind = j.kind_of(&g, &code);
        list.push(clean.to_json().with("label", journal::topic_label(&code)));
    }
    if list.is_empty() || list.len() > 200 {
        return Err(INVALID.into());
    }
    let mut seen = HashSet::new();
    if list.iter().any(|t| !seen.insert(t.get("label").str_or(""))) {
        return Err(CONFLICT.into());
    }
    Ok(list)
}
fn built_in(p: &Json) -> Option<Vec<Json>> {
    let id = p.get("template").str_or("");
    let (work, test) = match id.as_str() {
        "typical_practical" => (8, 2),
        "typical_lectures" => (0, 3),
        "typical_mixed" => (4, 2),
        _ => return None,
    };
    let en = p.get("lang").as_str() == Some("en");
    let mut list = Vec::new();
    for (kind, count, prefix) in [
        ("work", work, if en { "Assignment" } else { "ПР" }),
        ("test", test, if en { "Test" } else { "Тест" }),
    ] {
        for i in 1..=count {
            let name = format!("{prefix} {i}");
            list.push(
                Topic {
                    kind: kind.into(),
                    title: name.clone(),
                    ..Default::default()
                }
                .to_json()
                .with("label", name),
            )
        }
    }
    let label = if en {
        "Final assessment"
    } else {
        "Контроль за семестр"
    };
    list.push(
        Topic {
            kind: "exam".into(),
            title: label.into(),
            ..Default::default()
        }
        .to_json()
        .with("label", label),
    );
    Some(list)
}
fn template_rows(j: &Journal, p: &Json) -> Result<(String, Vec<Json>), String> {
    let id = field(p, "template", 128)?;
    let rows = built_in(p)
        .or_else(|| {
            j.discipline_templates
                .get(&id)
                .map(|t| t.get("topics").as_arr().to_vec())
        })
        .ok_or(INVALID)?;
    if rows.is_empty() || rows.len() > 200 {
        return Err(INVALID.into());
    }
    Ok((id, rows))
}
fn preview_template(j: &Journal, p: &Json) -> Result<Json, String> {
    let g = field(p, "group", 160)?;
    let semester = field(p, "semester", 160)?;
    let subject = field(p, "subject", 160)?;
    if !j.has_group(&g) {
        return Err(INVALID.into());
    }
    let (id, rows) = template_rows(j, p)?;
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for r in rows {
        let label = field(&r, "label", 240)?;
        if !seen.insert(label.clone()) {
            return Err(CONFLICT.into());
        }
        let norm = |s: &str| {
            s.chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let timezone = super::report::TZ_MIN.load(std::sync::atomic::Ordering::Relaxed) * 60;
        let exists = j.codes_of(&g).into_iter().any(|c| {
            let t = j.topic(&g, &c);
            norm(journal::topic_label(&c)) == norm(&label)
                && t.subject == subject
                && j.topic_dates(&g, &c, &t, timezone).1 == semester
        });
        let kind = r.get("kind").str_or("");
        if !["work", "test", "exam", "custom"].contains(&kind.as_str()) {
            return Err(INVALID.into());
        }
        result.push(r.with("exists", exists));
    }
    let data = Json::obj()
        .with("id", id)
        .with("group", g)
        .with("semester", semester)
        .with("subject", subject)
        .with("rows", result);
    Ok(data.clone().with("revision", version(j, &data)?))
}
fn change(
    core: &Core,
    label: &str,
    fn_: impl FnOnce(&mut Journal) -> Result<Json, String>,
) -> Result<Json, String> {
    // Сначала проверяем операцию на клоне, чтобы ошибочная строка не меняла журнал.
    let old = core.journal_undo_token();
    let mut next = core
        .journal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let result = fn_(&mut next)?;
    super::journal_versions::capture(core, "bulk")?;
    core.snapshot_journal(label)?;
    let mut current = core.journal.lock().unwrap_or_else(|e| e.into_inner());
    next.legacy_digest = current.legacy_digest;
    next.storage_revision = current.storage_revision;
    next.source_projection = current.source_projection.clone();
    next.save()?;
    *current = next;
    drop(current);
    core.finish_journal_undo(old.as_deref())?;
    Ok(result)
}
pub(super) fn handle(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    if core.app_mode() == super::app_mode::Mode::Checking {
        return Err(super::edition::NEED_FULL.into());
    }
    core.ensure_loaded()?;
    if vault::is_locked_in(&core.data_dir) {
        return Err("Откройте хранилище".into());
    }
    match method {
        "journal_workbench_roster_preview" => roster_preview(core, p),
        "journal_workbench_roster_apply" => {
            let (source, rows) = import_source(p)?;
            change(core, "импорт списка студентов", |j| {
                if p.get("revision").str_or("") != version(j, &Json::from(source))? {
                    return Err(STALE.into());
                }
                let mut seen = HashSet::new();
                let selected = p.get("rows").as_arr();
                for r in selected {
                    let i = r.get("row").i64_or(-1);
                    if i < 0 || i as usize >= rows.len() || !seen.insert(i) {
                        return Err(INVALID.into());
                    }
                }
                Ok(Json::obj().with("added", apply_roster(j, selected)?))
            })
        }
        "journal_workbench_books" => {
            let g = field(p, "group", 160)?;
            let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
            Ok(Json::obj().with(
                "books",
                Json::Obj(
                    j.record_books
                        .get(&g)
                        .into_iter()
                        .flatten()
                        .map(|(n, b)| (n.clone(), Json::from(b.as_str())))
                        .collect(),
                ),
            ))
        }
        "journal_workbench_books_set" => {
            change(core, "номер зачётной книжки", |j| {
                let g = field(p, "group", 160)?;
                let n = field(p, "student", 240)?;
                let b = p.get("book").str_or("").trim().to_owned();
                if !p.get("confirmed").bool_or(false)
                    || !j.rosters.get(&g).is_some_and(|r| r.contains(&n))
                    || (!b.is_empty() && !safe(&b, 120))
                {
                    return Err(INVALID.into());
                }
                let ids = j.record_books.entry(g).or_default();
                if ids.get(&n).map(String::as_str).unwrap_or("") != p.get("before").str_or("") {
                    return Err(STALE.into());
                }
                if ids.iter().any(|(student, id)| student != &n && id == &b) && !b.is_empty() {
                    return Err(CONFLICT.into());
                }
                if b.is_empty() {
                    ids.remove(&n);
                } else {
                    ids.insert(n, b);
                }
                Ok(Json::obj())
            })
        }
        "journal_workbench_list" => {
            let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
            Ok(Json::obj()
                .with(
                    "archives",
                    j.semester_archives
                        .iter()
                        .map(|(id, r)| archive_info(id, r))
                        .collect::<Vec<_>>(),
                )
                .with(
                    "templates",
                    j.discipline_templates
                        .iter()
                        .map(|(id, r)| {
                            Json::obj()
                                .with("id", id)
                                .with("name", r.get("name").clone())
                                .with("count", r.get("topics").as_arr().len())
                        })
                        .collect::<Vec<_>>(),
                ))
        }
        "journal_workbench_archive_save" => {
            let doc = scoped(core, p, true)?.with("at", now_s());
            if doc.get("topics").as_arr().is_empty() && doc.get("lessons").as_arr().is_empty() {
                return Err(INVALID.into());
            }
            let id = digest(doc.to_string().as_bytes());
            change(core, "архив семестра", |j| {
                let size = doc.to_string().len();
                let existing = j
                    .semester_archives
                    .values()
                    .map(|r| r.to_string().len())
                    .sum::<usize>();
                if size > MAX_ARCHIVE
                    || existing.saturating_add(size) > MAX_ARCHIVE * 2
                    || j.semester_archives.len() >= MAX_ARCHIVES
                {
                    return Err(LIMIT.into());
                }
                let info = archive_info(&id, &doc);
                j.semester_archives.insert(id, doc);
                Ok(info)
            })
        }
        "journal_workbench_archive_open" => {
            let id = field(p, "id", 128)?;
            let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
            j.semester_archives.get(&id).cloned().ok_or(INVALID.into())
        }
        "journal_workbench_current" => scoped(core, p, true),
        "journal_workbench_template_save" => {
            let name = field(p, "name", 120)?;
            change(
                core,
                "сохранение шаблона дисциплины",
                |j| {
                    let rows = make_template(j, p)?;
                    let id = digest(name.as_bytes());
                    if j.discipline_templates.contains_key(&id) {
                        return Err(CONFLICT.into());
                    }
                    if j.discipline_templates.len() >= 64 {
                        return Err(LIMIT.into());
                    }
                    j.discipline_templates.insert(
                        id.clone(),
                        Json::obj().with("name", name).with("topics", rows),
                    );
                    Ok(Json::obj().with("id", id))
                },
            )
        }
        "journal_workbench_template_preview" => {
            preview_template(&core.journal.lock().unwrap_or_else(|e| e.into_inner()), p)
        }
        "journal_workbench_template_apply" => {
            change(core, "шаблон дисциплины", |j| {
                let preview = preview_template(j, p)?;
                if preview.get("revision") != p.get("revision") {
                    return Err(STALE.into());
                }
                let g = p.get("group").str_or("");
                let semester = p.get("semester").str_or("");
                let subject = p.get("subject").str_or("");
                let mut added = 0;
                for r in preview.get("rows").as_arr() {
                    if r.get("exists").bool_or(false) {
                        continue;
                    }
                    let label = r.get("label").str_or("");
                    let key = j.fresh_topic_key(&g, &label, &subject, &semester);
                    let mut t = Topic::from_json(r);
                    t.subject = subject.clone();
                    t.semester = semester.clone();
                    j.set_topic(&g, &key, t);
                    added += 1;
                }
                Ok(Json::obj().with("added", added))
            })
        }
        "journal_workbench_history" => history(core),
        "journal_workbench_undo" => {
            if !history(core)?.get("undo").bool_or(false) {
                return Err(STALE.into());
            }
            super::journal_versions::capture(core, "restore")?;
            core.undo().map(|what| Json::obj().with("what", what))
        }
        "journal_workbench_redo" => redo(core),
        _ => Err(INVALID.into()),
    }
}
const REDO: &str = "backups/journal-redo.json";
pub(super) fn redo_record(
    core: &Core,
    doc: &Json,
    before: &Json,
    what: &str,
) -> Result<(), String> {
    let payload = Json::obj()
        .with("expected", digest(before.to_string().as_bytes()))
        .with("doc", doc.clone())
        .with("what", what);
    vault::write_sealed_atomic(&core.data_dir.join(REDO), payload.to_string().as_bytes())
        .map_err(|e| e.to_string())
}
pub(super) fn clear_redo(core: &Core) {
    let _ = std::fs::remove_file(core.data_dir.join(REDO));
}
fn read_redo(core: &Core) -> Option<Json> {
    vault::read_to_string(core.data_dir.join(REDO))
        .ok()
        .and_then(|s| json::parse(&s).ok())
}
fn history(core: &Core) -> Result<Json, String> {
    let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
    let current = hash(&j)?;
    let dir = core.data_dir.join("undo");
    let undo = dir.join("journal-only").is_file()
        && std::fs::read_to_string(dir.join("journal-after"))
            .ok()
            .as_deref()
            == Some(&current);
    let redo = read_redo(core).is_some_and(|r| r.get("expected").as_str() == Some(&current));
    Ok(Json::obj().with("undo", undo).with("redo", redo))
}
fn redo(core: &Core) -> Result<Json, String> {
    if !history(core)?.get("redo").bool_or(false) {
        return Err(STALE.into());
    }
    let record = read_redo(core).ok_or(STALE)?;
    let doc = record.get("doc");
    Journal::validate_document(doc)?;
    let old = core.journal_undo_token();
    let what = record.get("what").str_or("");
    super::journal_versions::capture(core, "restore")?;
    core.snapshot_journal(&what)?;
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if hash(&j)? != record.get("expected").str_or("") {
            return Err(STALE.into());
        }
        if let Err(e) = journal_store::save_typed(&j.path, doc, j.storage_revision, j.legacy_digest)
        {
            let _ = vault::write_sealed_atomic(
                &core.data_dir.join(REDO),
                record.to_string().as_bytes(),
            );
            return Err(e);
        }
        *j = Journal::try_load(&core.data_dir)?;
    }
    core.finish_journal_undo(old.as_deref())?;
    Ok(Json::obj().with("what", what))
}
