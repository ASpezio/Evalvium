//! Личные метки и фильтры преподавателя. Живут в сессии, а не в оценке
//! или тексте работы: повторная проверка не меняет их и не видит в запросе.
use super::{core::Core, json::Json};

const TAGS: [&str; 3] = ["retake", "clarify", "manual"];
const MAX_PRESETS: usize = 16;

pub(super) fn tags(raw: &Json) -> Vec<String> {
    TAGS.into_iter().filter(|key| raw.as_arr().iter().any(|item| item.as_str() == Some(*key)))
        .map(str::to_owned).collect()
}

pub(super) fn set_tag(core: &Core, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let key = p.get("tag").as_str().filter(|k| TAGS.contains(k)).ok_or("Неизвестная метка")?;
    let Json::Bool(on) = p.get("on") else { return Err("Не указано состояние метки".into()) };
    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let i = ws.works.iter().position(|w| w.id == id).ok_or("Работа не найдена")?;
    let current = &ws.works[i].review_tags;
    if current.iter().any(|tag| tag == key) != *on {
        let next = TAGS.into_iter().filter(|k| if *k == key { *on } else { current.iter().any(|t| t == k) })
            .map(str::to_owned).collect();
        let before = std::mem::replace(&mut ws.works[i].review_tags, next);
        if let Err(e) = core.write_session_locked(&ws) {
            ws.works[i].review_tags = before;
            return Err(e);
        }
    }
    Ok(Json::obj().with("review_tags", ws.works[i].review_tags.clone()))
}

// Local wall-clock values, deliberately without a timezone or implicit UTC
// conversion. Validate them before storing or restoring a filter.
fn valid_local_minute(s: &str) -> bool {
    if s.is_empty() { return true; }
    let b = s.as_bytes();
    if b.len() != 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T'
        || b[13] != b':' || b.iter().enumerate().any(|(i, c)| ![4, 7, 10, 13].contains(&i) && !c.is_ascii_digit()) {
        return false;
    }
    let n = |a: usize, z: usize| s[a..z].parse::<u32>().unwrap_or(0);
    let year = n(0, 4);
    let month = n(5, 7);
    let day = n(8, 10);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || year.is_multiple_of(4) && !year.is_multiple_of(100) => 29,
        2 => 28,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days && n(11, 13) < 24 && n(14, 16) < 60
}

fn valid_queue_grade(s: &str) -> bool {
    if matches!(s, "all" | "none") { return true; }
    // Manual grades support hundredths; never interpret an arbitrary string
    // as a grade (or broaden an invalid condition to "any").
    if s.len() > 4 || !s.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return false;
    }
    s.parse::<f64>().is_ok_and(|n| (2.0..=5.0).contains(&n) && (n * 100.0 - (n * 100.0).round()).abs() < 1e-8)
}

fn queue_preset(raw: &Json) -> Result<Json, String> {
    if !matches!(raw, Json::Obj(_)) {
        return Err("Проверьте расширенные условия фильтра".into());
    }
    let err = "Проверьте расширенные условия фильтра";
    let field = |key: &str, fallback: &str| -> Result<String, String> {
        if raw.as_obj().iter().any(|(k, _)| k == key) {
            raw.get(key).as_str().map(str::to_owned).ok_or_else(|| err.into())
        } else {
            Ok(fallback.to_owned())
        }
    };
    let date = field("date", "all")?;
    let from = field("from", "")?;
    let to = field("to", "")?;
    let search = field("search", "all")?;
    let grade = field("grade", "all")?;
    let sort = field("sort", "default")?;
    if !matches!(date.as_str(), "all" | "today" | "last7" | "none" | "range")
        || !valid_local_minute(&from) || !valid_local_minute(&to)
        || date == "range" && !from.is_empty() && !to.is_empty() && from > to
        || !matches!(search.as_str(), "all" | "student" | "file")
        || !valid_queue_grade(&grade)
        || !matches!(sort.as_str(), "default" | "newest" | "oldest" | "student-asc" | "student-desc" | "grade-asc" | "grade-desc")
    {
        return Err(err.into());
    }
    Ok(Json::obj().with("date", &date)
        .with("from", if date == "range" { from } else { String::new() })
        .with("to", if date == "range" { to } else { String::new() })
        .with("search", search).with("grade", grade).with("sort", sort))
}

// Сохраняем только критерии. Ни перечня работ, ни результатов, ни произвольных
// полей из импортированной сессии в фильтрах нет.
fn preset(raw: &Json) -> Result<Json, String> {
    let name = raw.get("name").as_str().unwrap_or("").trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("Введите название фильтра длиной до 64 символов".into());
    }
    let view = raw.get("view").str_or("");
    let status = raw.get("status").str_or("all");
    let issue = raw.get("issue").str_or("");
    let integrity = matches!(status.as_str(), "integrity-ai" | "integrity-copy" | "integrity-review" | "integrity-confirmed" | "integrity-resolved");
    let valid = match view.as_str() {
        "works" => integrity || matches!(status.as_str(), "all" | "new" | "done" | "signs" | "viol" | "look"),
        "check" => matches!(status.as_str(), "all" | "active" | "done" | "error" | "look" | "pending"),
        "report" => integrity || matches!(status.as_str(), "all" | "5" | "4" | "3" | "2" | "viol" | "look" | "quotes" | "none"),
        _ => false,
    };
    if !valid || !(issue.is_empty() || (view == "check" && matches!(issue.as_str(), "files" | "variant" | "assignment" | "student" | "prep"))) {
        return Err("Неизвестное условие фильтра".into());
    }
    let selected = tags(raw.get("tags"));
    if selected.len() != raw.get("tags").as_arr().len() || !matches!(raw.get("tags"), Json::Arr(_)) {
        return Err("Проверьте метки фильтра".into());
    }
    let mut out = Json::obj().with("name", name).with("view", view).with("status", status)
        .with("issue", issue).with("tags", selected);
    for field in ["group", "set", "q"] {
        let value = raw.get(field).as_str().ok_or("Отсутствует условие фильтра")?;
        if value.chars().count() > 512 {
            return Err("Слишком длинное условие фильтра (более 512 символов)".into());
        }
        out.set(field, value);
    }
    // Old presets have no advanced key. Keep their shape intact, and reject
    // malformed new criteria rather than silently broadening their selection.
    if raw.as_obj().iter().any(|(k, _)| k == "advanced") {
        if out.get("view").as_str() != Some("check") {
            return Err("Расширенные условия доступны только для очереди".into());
        }
        out.set("advanced", queue_preset(raw.get("advanced"))?);
    }
    Ok(out)
}

fn same(a: &Json, b: &Json) -> bool {
    a.get("view") == b.get("view") && a.get("name") == b.get("name")
}

pub(super) fn restore(raw: &Json) -> Vec<Json> {
    let mut out = Vec::new();
    for item in raw.as_arr().iter().filter_map(|p| preset(p).ok()) {
        if !out.iter().any(|p| same(p, &item)) && out.iter().filter(|p| p.get("view") == item.get("view")).count() < MAX_PRESETS {
            out.push(item);
        }
    }
    out
}

pub(super) fn edit_preset(core: &Core, p: &Json) -> Result<Json, String> {
    if core.settings().get("blind_review").bool_or(false) {
        return Err("Именованные фильтры недоступны в режиме слепой проверки".into());
    }
    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut next = ws.review_presets.clone();
    let item = preset(p.get("preset"))?;
    let index = next.iter().position(|x| same(x, &item));
    match (p.get("action").as_str(), index) {
        (Some("delete"), Some(i)) => { next.remove(i); }
        (Some("replace"), Some(i)) => next[i] = item,
        (Some("add"), None) => {
            if next.iter().filter(|x| x.get("view") == item.get("view")).count() >= MAX_PRESETS {
                return Err(format!("В этом разделе уже {MAX_PRESETS} фильтров. Удалите ненужный или замените существующий."));
            }
            next.push(item);
        }
        _ => return Err("Список фильтров изменился. Обновите страницу.".into()),
    }
    let before = std::mem::replace(&mut ws.review_presets, next);
    if let Err(e) = core.write_session_locked(&ws) {
        ws.review_presets = before;
        return Err(e);
    }
    Ok(Json::obj().with("review_presets", ws.review_presets.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{api, http::StdHttp, json, transfer, vault, zip::ZipArchive};
    use std::sync::Arc;

    fn filter() -> Json {
        Json::obj().with("name", "Уточнить у Лесовикова").with("view", "check")
            .with("status", "pending").with("issue", "").with("tags", vec!["clarify".to_string()])
            .with("group", "Т-1").with("set", "__free").with("q", "Лесовиков")
    }

    #[test]
    fn only_known_tags_and_valid_filter_shapes_survive_import() {
        let bad = json::parse(r#"["manual","manual","новая",null,8]"#).unwrap();
        assert_eq!(tags(&bad), ["manual"]);
        let good = filter();
        let mixed = Json::Arr(vec![good.clone(), good.clone(), good.clone().with("tags", bad),
            good.clone().with("view", "unknown"), good.clone().with("status", "bad"),
            good.clone().with("q", "а".repeat(513))]);
        assert_eq!(restore(&mixed), vec![good]);
        assert!(restore(&Json::Null).is_empty());
    }

    #[test]
    fn queue_presets_preserve_local_time_and_reject_invalid_criteria() {
        let old = filter();
        let advanced = Json::obj().with("date", "range").with("from", "2024-02-29T23:59")
            .with("to", "2024-03-01T00:01").with("search", "student").with("grade", "4.5").with("sort", "newest");
        let p = old.clone().with("advanced", advanced.clone());
        assert_eq!(preset(&p).unwrap(), p);
        assert!(preset(&old.clone().with("advanced", advanced.clone().with("grade", "4.27"))).is_ok());
        assert_eq!(preset(&old).unwrap(), old);
        for bad in [
            advanced.clone().with("from", "2025-02-29T10:00"),
            advanced.clone().with("to", "2024-02-29T23:58"),
            advanced.clone().with("from", "2024-02-29T25:00"),
            advanced.clone().with("from", "2024-01-01T00:00Z"),
            advanced.clone().with("sort", "unknown"),
            advanced.clone().with("grade", "0"),
            advanced.clone().with("search", 1),
            advanced.clone().with("date", "bad"),
            Json::Null,
        ] {
            assert!(preset(&old.clone().with("advanced", bad)).is_err());
        }
        assert!(preset(&old.clone().with("view", "works").with("status", "all").with("advanced", advanced)).is_err());
        assert_eq!(restore(&Json::Arr(vec![p.clone(), old.clone().with("name", "Old")])).len(), 2);
    }

    #[test]
    fn local_marks_survive_restart_merge_and_undo_without_altering_grades_or_prompts() {
        let dir = std::env::temp_dir().join(format!("pv-review-{}-{}", std::process::id(), super::super::core::now_s()));
        let open = || Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
        let core = open();
        let paths: Vec<_> = ["А", "Б"].iter().map(|s| {
            let p = dir.join(s).join("Работа.txt");
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, format!("Текст для проверки {s}")).unwrap();
            p.to_string_lossy().into_owned()
        }).collect();
        let call = |c: &Arc<Core>, method: &str, p: Json| {
            json::parse(&api::dispatch(c, method, &p.to_string()).unwrap()).unwrap()
        };
        let f = Json::obj().with("paths", paths.clone()).with("kind", "works").with("group", "Т-1").with("free_check", true);
        call(&core, "add_paths", f);
        let pick = |c: &Arc<Core>, i: usize| {
            let ws = c.ws.lock().unwrap();
            Json::obj().with("id", ws.works.iter().find(|w| w.path == paths[i]).unwrap().id.clone())
        };
        call(&core, "set_override", pick(&core, 0).with("grade", 4));
        let old = vault::read_to_string(dir.join("session.json")).unwrap();
        assert!(!old.contains("review_tags") && !old.contains("review_presets"));
        core.reload_from_disk();
        assert!(core.state_json().get("review_presets").as_arr().is_empty());
        let fp = || { let ws = core.ws.lock().unwrap(); core.fingerprint(&ws, &ws.works[0]) };
        let initial = fp();
        let prompt = call(&core, "prompt_preview", pick(&core, 0));
        let mark = |i, tag: &str| pick(&core, i).with("tag", tag).with("on", true);
        call(&core, "set_work_tag", mark(0, "retake"));
        call(&core, "set_work_tag", mark(0, "clarify"));
        call(&core, "set_work_tag", mark(1, "manual"));
        let add = Json::obj().with("action", "add").with("preset", filter());
        call(&core, "review_preset", add.clone());
        assert_eq!(fp(), initial);
        assert_eq!(call(&core, "prompt_preview", pick(&core, 0)), prompt);
        assert!(!std::fs::read_to_string(dir.join("settings.json")).unwrap().contains("Лесовиков"));
        assert!(set_tag(&core, &mark(0, "несуществующая")).is_err());
        let tmp = dir.join("session.json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        assert!(set_tag(&core, &mark(0, "manual")).is_err());
        assert!(edit_preset(&core, &add.clone().with("action", "delete")).is_err());
        std::fs::remove_dir(&tmp).unwrap();
        assert_eq!(core.state_json().get("review_presets").as_arr().len(), 1);
        assert_eq!(call(&core, "work", pick(&core, 0)).get("review_tags").str_list(), ["retake", "clarify"]);
        drop(core);
        let core = open();
        assert_eq!(core.state_json().get("review_presets").idx(0), &filter());
        assert_eq!(call(&core, "work", pick(&core, 0)).get("outcome").get("final_grade").as_f64(), Some(4.));
        assert_eq!(call(&core, "work", pick(&core, 1)).get("review_tags").str_list(), ["manual"]);
        core.settings.lock().unwrap().set("blind_review", true);
        assert!(core.state_json().get("review_presets").as_arr().is_empty());
        assert!(edit_preset(&core, &add.clone().with("action", "delete")).is_err());
        core.settings.lock().unwrap().set("blind_review", false);
        let partial = dir.join("часть.proverka");
        let parts = transfer::Parts { session: true, works: Some(vec![paths[0].clone()]), encrypt: Some(false), ..Default::default() };
        transfer::export(&core, &partial.to_string_lossy(), &parts).unwrap();
        let bytes = std::fs::read(&partial).unwrap();
        assert!(!ZipArchive::open(&bytes).unwrap().read_string("session.json").unwrap().contains("review_presets"));
        let ids: Vec<_> = (0..2).map(|i| pick(&core, i).get("id").str_or("")).collect();
        call(&core, "merge_works", Json::obj().with("ids", ids));
        assert_eq!(call(&core, "work", pick(&core, 0)).get("review_tags").str_list(), TAGS);
        call(&core, "undo", Json::obj());
        assert_eq!(call(&core, "work", pick(&core, 0)).get("review_tags").str_list(), ["retake", "clarify"]);
        call(&core, "set_work_tag", pick(&core, 0).with("tag", "retake").with("on", false));
        call(&core, "review_preset", add.with("action", "delete"));
        core.reload_from_disk();
        assert_eq!(call(&core, "work", pick(&core, 0)).get("review_tags").str_list(), ["clarify"]);
        assert!(core.state_json().get("review_presets").as_arr().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
