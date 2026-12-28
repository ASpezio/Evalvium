//! Local, snapshot-confirmed exports. Never publish or mutate gradebook/feedback.
use super::{core::Core, crypto, json::Json, report, vault, zip::ZipWriter};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

const FIELDS: &[&str] = &[
    "student",
    "record_book",
    "group",
    "assignment",
    "title",
    "semester",
    "subject",
    "grade",
    "status",
    "issued",
    "deadline",
];
fn tr(en: bool, ru: &str, english: &str) -> String {
    if en { english } else { ru }.into()
}
fn s(j: &Json, k: &str) -> String {
    j.get(k).str_or("")
}
fn vals(j: &Json, k: &str) -> Vec<String> {
    j.get(k).str_list()
}
fn arr(j: &Json, k: &str) -> Vec<Json> {
    j.get(k).as_arr().to_vec()
}
fn score(c: &Json) -> Option<f64> {
    c.get("grade")
        .as_f64()
        .filter(|n| n.is_finite() && (2.0..=5.0).contains(n))
}
fn grade(c: &Json) -> Option<f64> {
    if ["returned", "grade_excluded", "stale_grade", "missing_two"]
        .iter()
        .any(|k| c.get(k).bool_or(false))
    {
        None
    } else {
        score(c)
    }
}
fn labels(learning: &Json) -> Vec<String> {
    learning
        .get("gaps")
        .as_arr()
        .iter()
        .map(|g| s(g, "kind"))
        .filter(|k| super::evidence::TYPES.contains(&k.as_str()) && k != "следы ИИ")
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
fn analyzed(learning: &Json) -> bool {
    learning.get("analysis_present").bool_or(false) || !labels(learning).is_empty()
}
fn kind_en(k: &str, en: bool) -> String {
    // Canonical types; user-generated text stays opaque.
    if !en {
        return k.into();
    }
    match k {
        "фактическая" => "Factual error",
        "логическая" => "Logical error",
        "неполный ответ" => "Incomplete answer",
        "вычислительная" => "Calculation error",
        "неточный термин" => "Terminology issue",
        "оформление" => "Formatting",
        "ошибка в расчётах" => "Calculation error",
        "нарушение требований" => "Requirement mismatch",
        _ => k,
    }
    .into()
}
fn inspect(core: &Core, source: &str) -> Result<(), String> {
    let en = core.settings().get("ui_language").as_str() == Some("en");
    if vault::is_locked_in(&core.data_dir) {
        return Err(tr(
            en,
            "Сначала откройте хранилище.",
            "Unlock the data store first.",
        ));
    }
    if (source == "reviews" || core.checking_enabled())
        && core.settings().get("blind_review").bool_or(false)
    {
        return Err(tr(
            en,
            "Верните имена студентов перед экспортом.",
            "Restore student names before exporting.",
        ));
    }
    if source == "journal" && core.app_mode() == super::app_mode::Mode::Checking
        || source == "reviews" && !core.checking_enabled()
    {
        return Err(super::edition::NEED_FULL.into());
    }
    Ok(())
}
pub(super) fn guard(core: &Core, source: &str) -> Result<(), String> {
    inspect(core, source)
}

pub(super) fn from_journal(view: &Json, p: &Json, en: bool) -> Result<Vec<Json>, String> {
    let group = s(p, "group");
    let term = s(p, "semester");
    let subject = s(p, "subject");
    let g = view
        .get("groups")
        .as_arr()
        .iter()
        .find(|g| g.get("name").as_str() == Some(group.as_str()))
        .ok_or_else(|| tr(en, "Группа не найдена.", "Group not found."))?;
    let topics = g
        .get("topics")
        .as_arr()
        .iter()
        .filter(|t| {
            t.get("kind").as_str() != Some("custom")
                && (term.is_empty() || term == s(t, "semester"))
                && (subject.is_empty() || subject == s(t, "subject"))
        })
        .collect::<Vec<_>>();
    let mut rows = vec![];
    if topics
        .len()
        .saturating_mul(g.get("students").as_arr().len())
        > 50_000
    {
        return Err(tr(
            en,
            "Сузьте выборку (до 50 000 строк).",
            "Narrow the selection (up to 50,000 rows).",
        ));
    }
    for st in g.get("students").as_arr() {
        for t in &topics {
            let key = s(t, "code");
            let c = st.get("cells").get(&key);
            let debt = st.get("debt_by_topic").get(&key).f64_or(0.0) > 0.0;
            let result = grade(c);
            let state = if c.get("returned").bool_or(false) {
                "returned"
            } else if c.get("grade_excluded").bool_or(false) {
                "excluded"
            } else if c.get("stale_grade").bool_or(false) {
                "stale"
            } else if debt && result.is_none() {
                "outstanding"
            } else if result.is_some() {
                "graded"
            } else {
                "missing"
            };
            let learning = c.get("learning");
            rows.push(
                Json::obj()
                    .with("student", s(st, "name"))
                    .with("group", &group)
                    .with("key", key)
                    .with(
                        "assignment",
                        t.get("code_label")
                            .as_str()
                            .unwrap_or(t.get("code").as_str().unwrap_or("")),
                    )
                    .with("title", s(t, "title"))
                    .with("semester", s(t, "semester"))
                    .with("subject", s(t, "subject"))
                    .with("grade", result)
                    .with("status", state)
                    .with("issued", s(t, "issued"))
                    .with("deadline", s(t, "deadline"))
                    .with("recorded", c.get("date").clone())
                    .with("debt", debt)
                    .with("known", true)
                    .with(
                        "legacy_signal",
                        !learning.get("analysis_present").bool_or(false) && analyzed(learning),
                    )
                    .with("analyzed", result.is_some() && analyzed(learning))
                    .with(
                        "issues",
                        if result.is_some() {
                            labels(learning)
                        } else {
                            vec![]
                        },
                    ),
            );
        }
    }
    Ok(rows)
}
#[cfg(not(feature = "journal-only"))]
pub(super) fn from_reviews(core: &Core, p: &Json, en: bool) -> Result<Vec<Json>, String> {
    use super::{anon::Anon, evidence, text};
    let mut ids = vals(p, "ids").into_iter().collect::<BTreeSet<_>>();
    if ids.is_empty() || ids.len() > 5000 {
        return Err(tr(
            en,
            "Выберите от 1 до 5000 работ.",
            "Select between 1 and 5,000 submissions.",
        ));
    }
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut names = {
        let journal = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        journal.ensure_readable()?;
        journal
            .rosters
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
    };
    names.extend(ws.works.iter().flat_map(|w| core.authors(&ws, w).0.clone()));
    let mask = Anon::new(&names);
    let clean = |x: &str| mask.apply(&text::clip(x.trim(), 2000));
    let mode = s(p, "mode");
    let mut rows = vec![];
    for w in &ws.works {
        if !ids.remove(&w.id) {
            continue;
        }
        let (authors, known) = core.authors(&ws, w);
        if authors.is_empty() || authors.iter().any(|a| a.trim().is_empty()) {
            return Err(tr(
                en,
                "Сначала уточните автора работы.",
                "Resolve the submission's author first.",
            ));
        }
        let set = core.set_for_work(&ws, w);
        let key = set
            .map(|x| x.id.clone())
            .unwrap_or_else(|| w.submission_id.clone());
        let title = set
            .map(|x| clean(&x.title))
            .unwrap_or_else(|| tr(en, "Свободная проверка", "Open-ended review"));
        let assignment = set
            .map(|x| x.code.clone())
            .unwrap_or_else(|| tr(en, "Без задания", "No assignment"));
        let out = ws.outcomes.get(&w.id);
        let result = if !w.unavailable.is_empty() {
            None
        } else {
            out.and_then(|o| o.journal_grade())
        };
        let visible = out.filter(|o| o.violation.is_empty() && result.is_some());
        let mut comments = BTreeSet::new();
        let mut quotes = BTreeSet::new();
        let mut issues = BTreeSet::new();
        let checked = visible.is_some_and(|o| o.llm.get("response_checked").bool_or(false));
        if let Some(o) = visible.filter(|_| checked) {
            for (field, message) in [
                ("error_details", "text"),
                ("tasks", "comment"),
                ("rubric", "comment"),
            ] {
                for item in o
                    .llm
                    .get(field)
                    .as_arr()
                    .iter()
                    .filter(|row| !evidence::rejected(row))
                {
                    let exact = item
                        .get("quotes")
                        .as_arr()
                        .iter()
                        .filter(|q| {
                            q.get("match").as_str() == Some("exact") && !evidence::rejected(q)
                        })
                        .map(|q| clean(&s(q, "text")))
                        .filter(|q| !q.is_empty())
                        .collect::<Vec<_>>();
                    if exact.is_empty() {
                        continue;
                    }
                    let kind = s(item, "type");
                    if kind == "следы ИИ" {
                        continue;
                    }
                    if evidence::TYPES.contains(&kind.as_str()) {
                        issues.insert(kind);
                    }
                    let comment = clean(&s(item, message));
                    if !comment.is_empty() {
                        comments.insert(comment);
                    }
                    quotes.extend(exact);
                }
            }
        }
        let teacher = if mode == "individual" {
            out.filter(|_| result.is_some())
                .map(|o| clean(&o.feedback))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let safe_details = matches!(mode.as_str(), "individual" | "comments");
        for author in authors.into_iter().collect::<BTreeSet<_>>() {
            let row = Json::obj()
                .with("student", author)
                .with("group", w.group.as_str())
                .with("key", &key)
                .with("assignment", &assignment)
                .with("title", &title)
                .with("semester", w.semester.as_str())
                .with("subject", "")
                .with("recorded", out.map(|o| o.checked_at))
                .with(
                    "status",
                    if result.is_some() {
                        "graded"
                    } else {
                        "missing"
                    },
                )
                .with("known", known)
                .with("debt", false)
                .with("analyzed", checked)
                .with("issues", issues.iter().cloned().collect::<Vec<_>>())
                .with(
                    "grade",
                    if mode == "formative" || mode == "comments" {
                        None
                    } else {
                        result
                    },
                )
                .with(
                    "model_comments",
                    if safe_details {
                        comments.iter().take(100).cloned().collect::<Vec<_>>()
                    } else {
                        vec![]
                    },
                )
                .with(
                    "quotes",
                    if mode == "individual" {
                        quotes.iter().take(100).cloned().collect::<Vec<_>>()
                    } else {
                        vec![]
                    },
                )
                .with("feedback", &teacher)
                .with("revision", w.revision.as_str());
            rows.push(row);
        }
    }
    if !ids.is_empty() {
        return Err(tr(
            en,
            "Состав работ изменился. Обновите ведомость.",
            "Submission selection changed. Refresh the grade report.",
        ));
    }
    Ok(rows)
}
fn status(value: &str, en: bool) -> String {
    match value {
        "returned" => tr(en, "На доработку", "Returned"),
        "excluded" => tr(en, "Исключена по правилу", "Excluded by rule"),
        "stale" => tr(en, "Устаревшая", "Stale"),
        "outstanding" => tr(en, "Долг", "Outstanding"),
        "graded" => tr(en, "Есть оценка", "Graded"),
        _ => tr(en, "Нет оценки", "No grade"),
    }
}
fn cols(p: &Json, en: bool) -> Result<Vec<(String, String)>, String> {
    let mut keys = BTreeSet::new();
    let mut heads = BTreeSet::new();
    let mut list = vec![];
    for c in p.get("columns").as_arr() {
        let key = s(c, "key");
        let header = s(c, "header").trim().to_owned();
        if !FIELDS.contains(&key.as_str())
            || header.is_empty()
            || header.chars().count() > 80
            || !keys.insert(key.clone())
            || !heads.insert(header.to_lowercase())
        {
            return Err(tr(
                en,
                "Проверьте порядок, уникальность и названия столбцов.",
                "Check column order, unique names and headings.",
            ));
        }
        list.push((key, header));
    }
    if list.is_empty() {
        return Err(tr(en, "Добавьте столбцы.", "Add columns."));
    }
    Ok(list)
}
fn safe_csv(x: &str) -> String {
    // Spreadsheet formula injection incl. whitespace/control prefix.
    let leading =
        x.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    if x.starts_with(['\t', '\n', '\r']) || leading.starts_with(['=', '+', '-', '@']) {
        format!("'{x}")
    } else {
        x.to_owned()
    }
}
fn table(rows: &[Json], columns: &[(String, String)], en: bool, empty: bool) -> Json {
    let heads = columns.iter().map(|c| c.1.clone()).collect::<Vec<_>>();
    let data = rows
        .iter()
        .filter(|r| empty || score(r).is_some())
        .map(|r| {
            Json::Arr(
                columns
                    .iter()
                    .map(|(key, _)| match key.as_str() {
                        "grade" => r.get("grade").clone(),
                        "status" => status(&s(r, "status"), en).into(),
                        _ => r.get(key).clone(),
                    })
                    .collect(),
            )
        })
        .collect::<Vec<_>>();
    Json::obj().with("headers", heads).with("rows", data)
}

fn statistics(rows: &[Json]) -> Json {
    let (mut grades, mut observed, mut legacy, mut debts) = (vec![0usize; 4], 0, 0, 0);
    let mut sum = 0.0;
    let mut names = BTreeSet::new();
    let mut freq = BTreeMap::<String, usize>::new();
    let mut analyzed_people = BTreeSet::new();
    let mut signal_people = BTreeMap::<String, BTreeSet<(String, String)>>::new();
    let mut repeat = BTreeMap::<(String, String, String, String), BTreeSet<String>>::new();
    for row in rows {
        let student = s(row, "student");
        let group = s(row, "group");
        names.insert((group.clone(), student.clone()));
        if let Some(g) = score(row) {
            grades[(g.floor() as usize - 2).min(3)] += 1;
            sum += g
        }
        if row.get("debt").bool_or(false) {
            debts += 1
        }
        if row.get("analyzed").bool_or(false) {
            observed += 1;
            analyzed_people.insert((group.clone(), student.clone()));
            if row.get("legacy_signal").bool_or(false) {
                legacy += 1
            }
        }
        for k in vals(row, "issues") {
            *freq.entry(k.clone()).or_default() += 1;
            if row.get("analyzed").bool_or(false) {
                signal_people
                    .entry(k.clone())
                    .or_default()
                    .insert((group.clone(), student.clone()));
            }
            repeat
                .entry((group.clone(), student.clone(), s(row, "subject"), k))
                .or_default()
                .insert(s(row, "key"));
        }
    }
    let n = grades.iter().sum::<usize>();
    let mut items = freq.into_iter().collect::<Vec<_>>();
    items.sort_by(|(ka, a), (kb, b)| b.cmp(a).then(ka.cmp(kb)));
    let freq = items
        .into_iter()
        .map(|(kind, count)| {
            let people = signal_people.get(&kind).map(BTreeSet::len).unwrap_or(0);
            Json::obj()
                .with("kind", kind)
                .with("count", count)
                .with("students", people)
        })
        .collect::<Vec<_>>();
    let repeats = repeat
        .into_iter()
        .filter(|(_, works)| works.len() >= 2)
        .map(|((group, student, subject, kind), works)| {
            Json::obj()
                .with("group", group)
                .with("student", student)
                .with("subject", subject)
                .with("kind", kind)
                .with("count", works.len())
        })
        .collect::<Vec<_>>();
    Json::obj()
        .with("students", names.len())
        .with("records", rows.len())
        .with("graded", n)
        .with("mean", if n > 0 { Some(sum / n as f64) } else { None })
        .with(
            "dist",
            grades.into_iter().map(Json::from).collect::<Vec<_>>(),
        )
        .with("debts", debts)
        .with("observed", observed)
        .with("observed_students", analyzed_people.len())
        .with("legacy", legacy)
        .with("frequency", freq)
        .with("repeats", repeats)
}
fn percent(a: usize, n: usize) -> String {
    if n == 0 {
        format!("{a}/{n} (—)")
    } else {
        format!("{a}/{n} ({:.1}%)", 100.0 * a as f64 / n as f64)
    }
}
fn summaries(
    data: &Json,
    en: bool,
    brief: bool,
    source: &str,
    include_signals: bool,
) -> Vec<String> {
    let n = |k: &str| data.get(k).i64_or(0).max(0) as usize;
    let mut lines = vec![
        format!("{}: {}", tr(en, "Студентов", "Students"), n("students")),
        tr(
            en,
            "Единица учёта: запись студент × задание; пропуски не заменяются нулём или двойкой.",
            "Unit: student × assignment record; missing grades are not replaced with zero or 2.",
        ),
        format!(
            "{}: {}",
            tr(en, "Оценок / строк выборки", "Grades / selected records"),
            percent(n("graded"), n("records"))
        ),
        format!(
            "{}: {}",
            tr(en, "Средняя наблюдаемая оценка", "Mean recorded grade"),
            data.get("mean")
                .as_f64()
                .map(|v| format!("{v:.2}"))
                .unwrap_or("—".into())
        ),
        format!(
            "{}: {}",
            tr(
                en,
                "Оценки 2 / 3 / 4 / 5 (интервалы 2–<3, 3–<4, 4–<5, 5)",
                "Grade bands 2 / 3 / 4 / 5 (2–<3, 3–<4, 4–<5, 5)"
            ),
            data.get("dist")
                .as_arr()
                .iter()
                .map(|v| percent(v.i64_or(0) as usize, n("graded")))
                .collect::<Vec<_>>()
                .join("; ")
        ),
        format!(
            "{}: {}",
            tr(
                en,
                "Записи с доступными результатами анализа",
                "Records with available analysis"
            ),
            percent(n("observed"), n("records"))
        ),
    ];
    if n("legacy") > 0 {
        lines.push(format!(
            "{}: {}",
            tr(
                en,
                "Из них архивные записи с сигналами, без полной информации о проверке",
                "Of those: legacy entries with signals, without full review coverage"
            ),
            n("legacy")
        ))
    }
    if source == "journal" {
        lines.push(format!(
            "{}: {}",
            tr(
                en,
                "Долги по правилам журнала / строк",
                "Outstanding by gradebook rules / records"
            ),
            percent(n("debts"), n("records"))
        ))
    }
    if !include_signals {
        return lines;
    }
    lines.push(tr(en,"Частота сигналов: записи и уникальные студенты с доступным анализом. Категории пересекаются; сигнал не доказывает ошибку или освоение.","Signal frequency: records and distinct students with available analysis. Categories can overlap; signals do not prove errors or mastery."));
    if data.get("frequency").as_arr().is_empty() {
        lines.push(tr(
            en,
            "Сохранённых сигналов нет; это не подтверждает безошибочность.",
            "No stored signals; this is not evidence that work is error-free.",
        ))
    }
    for item in data
        .get("frequency")
        .as_arr()
        .iter()
        .take(if brief { 5 } else { 64 })
    {
        lines.push(format!(
            "{}: {} {} · {} {}",
            kind_en(&s(item, "kind"), en),
            percent(item.get("count").i64_or(0) as usize, n("observed")),
            tr(en, "записей", "records"),
            percent(
                item.get("students").i64_or(0) as usize,
                n("observed_students")
            ),
            tr(en, "студентов", "students")
        ));
    }
    if brief && data.get("frequency").as_arr().len() > 5 {
        lines.push(tr(
            en,
            "Показаны 5 наиболее частых типов.",
            "Showing 5 most frequent categories.",
        ))
    }
    let top = data
        .get("frequency")
        .as_arr()
        .iter()
        .take(if brief { 1 } else { 3 })
        .map(|item| s(item, "kind"))
        .collect::<Vec<_>>();
    for kind in &top {
        let task=match kind.as_str(){
            "фактическая"=>tr(en,"дать 2 коротких утверждения по теме и попросить сопоставить каждое с фрагментом методички.","give two short claims on the topic and ask learners to match each to a source passage."),
            "логическая"=>tr(en,"показать два решения и попросить найти пропущенный шаг, обосновав исправление.","show two worked solutions and ask learners to find and justify a missing step."),
            "вычислительная"|"ошибка в расчётах"=>tr(en,"разобрать один расчёт на доске и дать аналогичный пример с самопроверкой.","work through one calculation and give an analogous exercise with self-checking."),
            "оформление"=>tr(en,"показать образец оформления, дать короткое задание на исправление двух нарушений и сверить по чек-листу.","show a formatting example, then have learners correct two issues using a checklist."),
            "неполный ответ"|"нарушение требований"=>tr(en,"разобрать требования к работе и предложить дополнить неполный пример по пунктам.","review the assignment requirements and have learners complete an incomplete example item by item."),
            _=>tr(en,"сверить обнаруженные фрагменты с заданием и дать короткое упражнение на исправление.","compare the flagged passages with the assignment and offer a brief correction exercise.")
        };
        lines.push(format!(
            "{} — {}: {}",
            tr(en, "Предложение для занятия", "Next-lesson suggestion"),
            kind_en(kind, en),
            task
        ));
    }
    if top.is_empty() {
        lines.push(tr(en,"Недостаточно сохранённых сигналов для тематической рекомендации; сверить работы вручную.","Not enough stored signals for a targeted recommendation; review the work manually."));
    }
    lines
}

fn html(x: &str) -> String {
    x.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn md(x: &str) -> String {
    // Escape Markdown syntax and raw HTML rather than deleting technical content.
    let mut out = String::new();
    for c in x.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => {}
            '\n' => out.push(' '),
            '\\' | '[' | ']' | '(' | ')' | '*' | '_' | '`' | '~' | '#' | '!' | '|' | '-' | '+'
            | '=' | '.' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}
fn html_doc(title: &str, lines: &[String]) -> Vec<u8> {
    format!("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\"><title>{}</title><style>body{{max-width:48rem;margin:3rem auto;padding:0 1.5rem;font:16px/1.6 system-ui;color:#17233c}}h1{{line-height:1.15}}p{{white-space:pre-wrap;overflow-wrap:anywhere;border-bottom:1px solid #e8ebf0;padding:.6rem 0}}@media print{{body{{margin:0}}}}</style></head><body><h1>{}</h1>{}</body></html>",html(title),html(title),lines.iter().map(|line|format!("<p>{}</p>",html(line))).collect::<String>()).into_bytes()
}
fn md_doc(title: &str, lines: &[String]) -> Vec<u8> {
    format!(
        "# {}\n\n{}",
        md(title),
        lines
            .iter()
            .map(|x| format!("{}\n\n", md(x)))
            .collect::<String>()
    )
    .into_bytes()
}
fn heading(row: &Json) -> String {
    ["assignment", "title", "semester"]
        .iter()
        .map(|key| s(row, key))
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
fn bundles(rows: &[Json], en: bool, formative: bool) -> Vec<u8> {
    let mut people = BTreeMap::<(String, String), Vec<&Json>>::new();
    for row in rows {
        people
            .entry((s(row, "group"), s(row, "student")))
            .or_default()
            .push(row);
    }
    let mut zip = ZipWriter::new();
    let mut index = vec![vec!["file".into(), "student".into(), "group".into()]];
    for (i, ((group, name), records)) in people.into_iter().enumerate() {
        let mut lines = vec![format!("{}: {}", tr(en, "Группа", "Group"), group)];
        for row in records {
            lines.push(heading(row));
            if !formative {
                lines.push(format!(
                    "{}: {}",
                    tr(en, "Оценка", "Grade"),
                    score(row).map(|g| g.to_string()).unwrap_or("—".into())
                ));
                let fb = s(row, "feedback");
                if !fb.is_empty() {
                    lines.push(format!(
                        "{}: {}",
                        tr(en, "Сохранённый отзыв", "Saved feedback"),
                        fb
                    ))
                }
                for c in vals(row, "model_comments") {
                    lines.push(format!(
                        "{}: {c}",
                        tr(
                            en,
                            "Комментарий модели (требует сверки преподавателя)",
                            "Model comment (teacher review required)"
                        )
                    ))
                }
                for quote in vals(row, "quotes") {
                    lines.push(format!(
                        "{}: «{quote}»",
                        tr(
                            en,
                            "Цитата, найденная в текущем источнике",
                            "Quotation located in current source"
                        )
                    ))
                }
            } else {
                let issues = vals(row, "issues");
                if issues.is_empty() {
                    lines.push(tr(en,"Нет сохранённых сигналов для конкретной рекомендации. Попросите преподавателя уточнить, что доработать.","No stored signal supports a specific suggestion. Ask your teacher what to improve."))
                }
                for k in issues {
                    lines.push(format!("{}: {}. {}",tr(en,"Проверьте возможную проблему","Check a possible issue"),kind_en(&k,en),tr(en,"Сверьте требования и решение, исправьте и объясните изменение.","Compare requirements with your solution, revise it and explain the change.")))
                }
                lines.push(tr(en,"После исправления: самостоятельно выполните похожее задание и обсудите результат с преподавателем.","After revising: complete a similar exercise independently and discuss the result with your teacher."));
            }
        }
        let file = format!("{:05}.html", i + 1);
        index.push(vec![file.clone(), safe_csv(&name), safe_csv(&group)]);
        zip.add(&file, &html_doc(&name, &lines));
    }
    zip.add_str("index.csv", &super::moodle::write_csv(&index, ';'));
    zip.finish()
}

fn write_new(core: &Core, path: &str, bytes: &[u8]) -> Result<(), String> {
    let pp = Path::new(path);
    if !pp.is_absolute()
        || path.starts_with("//")
        || path.starts_with("\\\\")
        || pp.starts_with(&core.data_dir)
    {
        return Err("Choose a new local file outside the application profile.".into());
    }
    let parent = pp
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or("Destination folder not available.")?;
    if core
        .data_dir
        .canonicalize()
        .is_ok_and(|d| parent.starts_with(d))
    {
        return Err("Choose a folder outside the application profile.".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(pp)
        .map_err(|e| format!("Unable to create new export: {e}"))?;
    if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(pp);
        return Err(e.to_string());
    }
    Ok(())
}
fn token(j: &Json) -> String {
    crypto::sha256(j.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) fn export(
    core: &Core,
    p: &Json,
    rows: Vec<Json>,
    source: &str,
    en: bool,
) -> Result<Json, String> {
    let mode = s(p, "mode");
    let format = s(p, "format");
    let sample = p.get("sample").bool_or(false);
    let allowed = match mode.as_str() {
        "map" => source == "journal" && matches!(format.as_str(), "csv" | "xlsx"),
        "group" | "brief" => matches!(format.as_str(), "pdf" | "md" | "html"),
        "comments" => source == "reviews" && matches!(format.as_str(), "csv" | "json" | "md"),
        "individual" | "formative" => source == "reviews" && format == "zip",
        _ => false,
    };
    if !allowed {
        return Err(tr(
            en,
            "Недопустимый формат отчёта.",
            "Unsupported report format.",
        ));
    }
    let snap = Json::Arr(rows.clone());
    if snap.to_string().len() > 24 * 1024 * 1024 {
        return Err(tr(
            en,
            "Сузьте выборку: отчёт слишком большой.",
            "Narrow the selection: report is too large.",
        ));
    }
    let scope = if source == "journal" {
        [s(p, "group"), s(p, "semester"), s(p, "subject")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        rows.iter()
            .map(|r| s(r, "group"))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let title = format!(
        "{} · {}",
        match mode.as_str() {
            "brief" => tr(en, "Методическая сводка", "Teaching brief"),
            "group" => tr(en, "Отчёт по группе", "Group report"),
            "map" => tr(en, "Ведомость", "Grade export"),
            "comments" => tr(en, "Комментарии модели", "Model comments"),
            "individual" => tr(en, "Индивидуальные отчёты", "Individual reports"),
            _ => tr(en, "Формирующая обратная связь", "Formative feedback"),
        },
        scope
    );
    let mut stat = statistics(&rows);
    let repeats = arr(&stat, "repeats");
    stat.remove("repeats");
    let include_signals = p.get("group_signals").bool_or(true) || mode != "group";
    let mut lines = summaries(&stat, en, mode == "brief", source, include_signals);
    if mode == "group" && p.get("group_details").bool_or(true) {
        lines.push(tr(
            en,
            "Карта записей и текущих сигналов (прочерк — данных нет)",
            "Record and signal history (dash means unavailable)",
        ));
        for r in &rows {
            lines.push(format!(
                "{} · {} · {} · {} · {}",
                s(r, "student"),
                heading(r),
                score(r).map(|x| x.to_string()).unwrap_or("—".into()),
                status(&s(r, "status"), en),
                if !include_signals {
                    String::new()
                } else if r.get("analyzed").bool_or(false) {
                    let list = vals(r, "issues");
                    if list.is_empty() {
                        tr(en, "Нет сохранённых сигналов", "No stored signals")
                    } else {
                        list.iter()
                            .map(|k| kind_en(k, en))
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                } else {
                    tr(en, "Нет данных анализа", "No analysis data")
                }
            ))
        }
    }
    let mapping = if mode == "map" { cols(p, en)? } else { vec![] };
    let tab = if mode == "map" {
        table(&rows, &mapping, en, p.get("empty").bool_or(true))
    } else {
        Json::Null
    };
    let named = mode != "group" || p.get("group_details").bool_or(true);
    if !include_signals {
        stat.remove("frequency");
    }
    let preview = Json::obj()
        .with("mode", &mode)
        .with("format", &format)
        .with("title", &title)
        .with("count", rows.len())
        .with("stats", stat)
        .with("lines", lines.clone())
        .with(
            "rows",
            if !named || matches!(mode.as_str(), "brief" | "map") {
                vec![]
            } else if mode == "group" && !include_signals {
                rows.iter()
                    .cloned()
                    .map(|mut row| {
                        for k in ["issues", "analyzed", "comments", "gaps", "quotes"] {
                            row.remove(k);
                        }
                        row
                    })
                    .collect()
            } else {
                rows.clone()
            },
        )
        .with(
            "repeats",
            if !named || !include_signals || mode == "brief" {
                vec![]
            } else {
                repeats
            },
        )
        .with("columns", p.get("columns").clone())
        .with("table", tab.clone())
        .with("sample", sample)
        .with("separator", s(p, "separator"))
        .with("snapshot_token", token(&snap));
    let revision = token(&preview);
    if p.get("action").as_str() != Some("write") {
        return Ok(preview.with("token", revision));
    }
    if !p.get("confirmed").bool_or(false) || p.get("token").as_str() != Some(revision.as_str()) {
        return Err(tr(
            en,
            "Состав или результаты изменились. Обновите предпросмотр и сверьте заново.",
            "Selection or results changed. Refresh preview and verify again.",
        ));
    }
    if rows.is_empty() && !sample {
        return Err(tr(en, "Нет строк для экспорта.", "No records to export."));
    }
    let separator = if p.get("separator").as_str() == Some(",") {
        ','
    } else {
        ';'
    };
    let notes = lines;
    let bytes = match mode.as_str() {
        "map" => {
            let headers = vals(&tab, "headers");
            let records = tab.get("rows").as_arr();
            let selected = if sample { 0 } else { records.len() };
            let values = records
                .iter()
                .take(selected)
                .map(|r| r.as_arr().iter().map(|v| v.str_or("")).collect::<Vec<_>>())
                .collect::<Vec<_>>();
            let mut fills = vec![];
            for _ in &values {
                fills.push(
                    mapping
                        .iter()
                        .map(|(key, _)| {
                            if key == "grade" {
                                String::new()
                            } else {
                                "TEXT".into()
                            }
                        })
                        .collect::<Vec<_>>(),
                )
            }
            if format == "xlsx" {
                // Mapping headers are row 1; the standard office helper normally inserts a title row.
                report::xlsx_exchange(&headers, &values, &fills)
            } else {
                let mut all = vec![headers.iter().map(|x| safe_csv(x)).collect::<Vec<_>>()];
                all.extend(
                    values
                        .iter()
                        .map(|r| r.iter().map(|v| safe_csv(v)).collect::<Vec<_>>()),
                );
                super::moodle::write_csv(&all, separator).into_bytes()
            }
        }
        "individual" | "formative" => bundles(&rows, en, mode == "formative"),
        "comments" => {
            let list = rows
                .iter()
                .filter(|r| !vals(r, "model_comments").is_empty())
                .map(|r| {
                    Json::obj()
                        .with("student", s(r, "student"))
                        .with("group", s(r, "group"))
                        .with("assignment", s(r, "assignment"))
                        .with("title", s(r, "title"))
                        .with("semester", s(r, "semester"))
                        .with("comments", vals(r, "model_comments"))
                })
                .collect::<Vec<_>>();
            if list.is_empty() {
                return Err(tr(
                    en,
                    "Нет комментариев с подтверждёнными цитатами.",
                    "No comments with located quotations.",
                ));
            }
            if format == "json" {
                Json::obj()
                    .with(
                        "notes",
                        tr(
                            en,
                            "Комментарии модели требуют сверки преподавателя.",
                            "Model comments require teacher review.",
                        ),
                    )
                    .with("records", list)
                    .pretty()
                    .into_bytes()
            } else if format == "csv" {
                let mut all = vec![vec![
                    "student".into(),
                    "group".into(),
                    "assignment".into(),
                    "title".into(),
                    "semester".into(),
                    "comments".into(),
                ]];
                for row in list {
                    all.push(
                        ["student", "group", "assignment", "title", "semester"]
                            .iter()
                            .map(|k| safe_csv(&s(&row, k)))
                            .chain([safe_csv(&vals(&row, "comments").join("\n"))])
                            .collect(),
                    )
                }
                super::moodle::write_csv(&all, separator).into_bytes()
            } else {
                md_doc(
                    &title,
                    &list
                        .iter()
                        .map(|r| {
                            format!(
                                "{} · {} · {}: {}",
                                s(r, "student"),
                                s(r, "group"),
                                heading(r),
                                vals(r, "comments").join("; ")
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            }
        }
        _ => match format.as_str() {
            "md" => md_doc(&title, &notes),
            "html" => html_doc(&title, &notes),
            _ => {
                let encoded = p.get("pdf").as_str().ok_or("Missing PDF data.")?;
                if encoded.len() > 48 * 1024 * 1024 {
                    return Err("PDF is too large.".into());
                }
                let bytes = super::api::b64_decode(encoded);
                if !bytes.starts_with(b"%PDF-") || !bytes.ends_with(b"%%EOF") {
                    return Err("Invalid PDF.".into());
                }
                bytes
            }
        },
    };
    let path = s(p, "path");
    if Path::new(&path)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
        != Some(format.as_str())
    {
        return Err(tr(
            en,
            "Расширение файла должно соответствовать формату.",
            "File extension must match the export format.",
        ));
    }
    write_new(core, &path, &bytes)?;
    Ok(Json::obj().with("path", path))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safety_and_denominators() {
        for value in ["=1+1", "  +1", "\t@foo", "\u{feff}-2", "\rtext"] {
            assert!(safe_csv(value).starts_with('\''));
        }
        assert_eq!(safe_csv("001"), "001");
        assert_eq!(safe_csv("Normal text"), "Normal text");
        let row = |key: &str, grade: Option<f64>, analyzed: bool| {
            Json::obj()
                .with("student", "001")
                .with("group", "A")
                .with("subject", "S")
                .with("key", key)
                .with("grade", grade)
                .with("analyzed", analyzed)
                .with(
                    "issues",
                    if analyzed {
                        vec!["логическая".to_owned()]
                    } else {
                        vec![]
                    },
                )
        };
        let stats = statistics(&[
            row("a", Some(4.0), true),
            row("a", None, true),
            row("b", Some(5.0), true),
            row("c", None, false),
        ]);
        assert_eq!(stats.get("records").i64_or(-1), 4);
        assert_eq!(stats.get("graded").i64_or(-1), 2);
        assert_eq!(stats.get("observed").i64_or(-1), 3);
        assert_eq!(stats.get("mean").as_f64(), Some(4.5));
        assert_eq!(stats.get("frequency").idx(0).get("count").i64_or(-1), 3);
        assert_eq!(stats.get("frequency").idx(0).get("students").i64_or(-1), 1);
        assert_eq!(stats.get("observed_students").i64_or(-1), 1);
        assert_eq!(stats.get("repeats").idx(0).get("count").i64_or(-1), 2);
        assert!(statistics(&[]).get("mean").is_null());
        assert_eq!(percent(0, 0), "0/0 (—)");
        let malicious = "<img src=x onerror=alert(1)> [click](https://test.invalid) A_B";
        let html = String::from_utf8(html_doc("title", &[malicious.into()])).unwrap();
        assert!(!html.contains("<img"));
        assert!(html.contains("default-src 'none'") && html.contains("&lt;img"));
        let md = md(malicious);
        assert!(!md.contains("<img") && md.contains("\\[click\\]") && md.contains("A\\_B"));
    }
}
