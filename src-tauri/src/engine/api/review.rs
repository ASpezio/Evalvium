//! Обработчики после общих проверок прав и состояния приложения.
use super::*;

pub(super) fn filter_works(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Json::obj().with("ids", core.filter_ids(&ws, p.get("filter"))?))
}

pub(super) fn set_page_image(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let idx = p.get("i").i64_or(0).max(0) as usize;
    let data = b64_decode(&p.get("b64").str_or(""));
    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = ws
        .works
        .iter_mut()
        .find(|w| w.id == id)
        .ok_or("работа не найдена")?;
    if w.pages
        .get(idx)
        .is_some_and(|pg| crate::engine::photo_edit::reference(pg).is_some())
    {
        return Err("Для этой страницы уже подготовлена копия.".into());
    }
    core.set_page_image(w, idx, if data.is_empty() { None } else { Some(&data) });
    let failed = w
        .pages
        .get(idx)
        .is_some_and(|pg| crate::engine::raster_import::is_avif(&pg.src) && !pg.ready);
    drop(ws);
    if failed {
        return Err("Не удалось подготовить JPEG для проверки AVIF".into());
    }
    Ok(Json::obj().with("ok", true))
}

pub(super) fn work_image(core: &Arc<Core>, args: ipc::WorkImage) -> Result<ipc::Image, String> {
    core.work_image_data(&args.id, args.page as usize, args.preview.unwrap_or(false))
}

pub(super) fn work(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = ws
        .works
        .iter()
        .find(|w| w.id == id)
        .ok_or("работа не найдена")?;
    Ok(core.work_json(&ws, w, true).with(
        "review_token",
        crate::engine::feedback::card_token(core, &ws, w),
    ))
}

pub(super) fn check_privacy(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let action = p.get("action").str_or("start_check");
    let ids = crate::engine::privacy::select(core, &action, p)?;
    crate::engine::privacy::preview(core, &action, &ids)
}

pub(super) fn start_check(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    if core.running.load(Ordering::SeqCst) {
        return Err("Проверка уже идёт".into());
    }
    if grader::TRIAL.load(Ordering::SeqCst) {
        return Err("Идёт пробный прогон — дождитесь его или остановите".into());
    }
    let ids = crate::engine::privacy::verify(core, method, p)?;
    grader::start_metered(
        core,
        ids,
        p.get("fresh").bool_or(false),
        false,
        p.get("review_budget"),
    )
}

pub(super) fn trial_start(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    let _queue = core.queue.lock().unwrap_or_else(|e| e.into_inner());
    if core.running.load(Ordering::SeqCst) {
        return Err("Сейчас идёт проверка — пробный прогон можно запустить после неё".into());
    }
    let ids = crate::engine::privacy::verify(core, method, p)?;
    if grader::TRIAL.swap(true, Ordering::SeqCst) {
        return Err("Пробный прогон уже идёт".into());
    }
    core.cancel.store(false, Ordering::SeqCst);
    let c = core.clone();
    let n = ids.len();
    if let Err(e) = std::thread::Builder::new()
        .name("grader-trial".into())
        .spawn(move || grader::trial(c, ids))
    {
        grader::TRIAL.store(false, Ordering::SeqCst);
        return Err(format!("Не удалось запустить пробный прогон: {}", e));
    }
    Ok(Json::obj().with("started", true).with("count", n))
}

pub(super) fn trial_stop(core: &Arc<Core>) -> Result<Json, String> {
    let _queue = core.queue.lock().unwrap_or_else(|e| e.into_inner());
    if grader::TRIAL.load(Ordering::SeqCst) {
        core.cancel.store(true, Ordering::SeqCst);
    }
    Ok(Json::obj().with("ok", true))
}

pub(super) fn resume_check(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    if request_run_id(p).is_some_and(|id| id != core.run_id.load(Ordering::SeqCst)) {
        return Err("Очередь на паузе уже изменилась".into());
    }
    crate::engine::privacy::verify(core, method, p)?;
    grader::start_metered(core, Vec::new(), false, true, p.get("review_budget"))
}

pub(super) fn set_override(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let grade = match p.get("grade") {
        Json::Null if p.as_obj().iter().any(|(k, _)| k == "grade") => None,
        Json::Num(n)
            if (2.0..=5.0).contains(n) && (n * 100.0 - (n * 100.0).round()).abs() < 1e-8 =>
        {
            Some((n * 100.0).round() / 100.0)
        }
        _ => {
            return Err(
                "Введите оценку от 2 до 5 с точностью до сотых или нажмите «Сбросить».".into(),
            )
        }
    };
    // Сброс снимает прежнее подтверждение; один комментарий его не создаёт.
    let confirm = grade.is_none() || p.get("confirm_grade").bool_or(true);
    if !p.get("violation").is_null()
        && !matches!(
            p.get("violation").as_str(),
            Some("" | "ai" | "plagiarism" | "none")
        )
    {
        return Err("неизвестное нарушение".into());
    }
    let before_comment;
    {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(token) = p.get("review_token").as_str() {
            crate::engine::feedback::check_card(core, &ws, &id, token)?;
        } else if !ws.works.iter().any(|w| w.id == id) {
            return Err("Работа не найдена. Обновите список.".into());
        }
        if let Some(w) = ws.works.iter().find(|w| w.id == id) {
            // Преподаватель может исправить другую работу и во время прогона.
            w.require_current()?;
        }
        let o = ws.outcomes.entry(id.clone()).or_default();
        before_comment = o.override_comment.clone();
        o.override_grade = grade;
        o.override_comment = p.get("comment").str_or("");
        // преподаватель сам отмечает ИИ / списывание или снимает нарушение
        if let Some(v) = p.get("violation").as_str() {
            o.override_violation = v.to_string();
            o.apply_violation_override();
            if o.status != "done"
                && o.override_violation != ""
                && o.override_violation != "none"
                && o.checked_at == 0
            {
                o.checked_at = crate::engine::core::now_s();
            }
        }
        if confirm {
            o.confirm_review();
        }
        let manual = (
            o.override_grade,
            o.override_comment.clone(),
            o.override_violation.clone(),
        );
        if let Some(original) = ws.run_originals.get_mut(&id) {
            if original.is_some()
                || manual.0.is_some()
                || !manual.1.is_empty()
                || !manual.2.is_empty()
            {
                let original = original.get_or_insert_with(Outcome::default);
                (
                    original.override_grade,
                    original.override_comment,
                    original.override_violation,
                ) = manual;
                original.apply_violation_override();
                if confirm {
                    original.confirm_review();
                }
            }
        }
    }
    // Do not acknowledge a manual grade if the session could not be saved.
    core.try_save_session()?;
    core.learn_from_override(&id, &before_comment);
    Ok(core.state_json())
}

pub(super) fn ai_decide(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // решение преподавателя по подозрению на ИИ: keep — по содержанию, two — «2», "" — отменить
    let decision = p.get("decision").str_or("");
    if !["", "keep", "two"].contains(&decision.as_str()) {
        return Err("неизвестное решение".into());
    }
    let mut ids = p.get("ids").str_list();
    if let Some(id) = p.get("id").as_str() {
        ids.push(id.to_string());
    }
    for id in &ids {
        core.check_source_revision(id)?;
    }
    for id in &ids {
        {
            let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(o) = ws.outcomes.get_mut(id) {
                o.ai_decision = decision.clone();
            }
        }
        core.refinalize(id)?;
    }
    core.save_session();
    let mut added = 0;
    let mut error = String::new();
    if !decision.is_empty() && core.journal_auto_allowed() {
        let decided = ids.into_iter().collect();
        match core.journal_add_selected("", "", Some(&decided)) {
            Ok(n) => added = n,
            Err(e) => error = e,
        }
    }
    Ok(core
        .state_json()
        .with("journal_added", added)
        .with("journal_error", error))
}

pub(super) fn report_preview(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    if let Some(tz) = p.get("tz").as_f64() {
        report::TZ_MIN.store(tz as i64, Ordering::Relaxed);
    }
    let (rows, stats) = report::rows(core, &p.get("group").str_or(""), &p.get("set").str_or(""));
    let list: Vec<Json> = rows
        .iter()
        .map(|r| {
            Json::obj()
                .with("n", r.n)
                .with("id", r.id.as_str())
                .with("file", r.file.as_str())
                .with("group", r.group.as_str())
                .with("variant", r.variant.as_str())
                .with("violation", r.violation.as_str())
                .with("violation_kind", r.violation_kind.as_str())
                .with("grade", r.grade_num)
                .with("hallucinations", r.hallucinations)
                .with("comment", r.comment.as_str())
        })
        .collect();
    Ok(Json::obj().with("rows", list).with("stats", stats))
}

pub(super) fn prompt_preview(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let client = McpClient::new(core.clone(), "предпросмотр");
    let max = grader::active_provider(core)
        .map(|p| grader::budget(&p).0)
        .unwrap_or(40000);
    let mode = core.settings().get("compress").str_or("dense");
    let system = grader::direct_system(core.free_check(&id), max);
    let prompt = grader::build_direct_prompt_with(
        &client,
        &id,
        max.saturating_sub(system.chars().count()),
        if mode == "summary" { "dense" } else { &mode },
        None,
    )?;
    Ok(Json::obj().with("system", system).with("user", prompt))
}

pub(super) fn oral(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let token = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        let w = ws
            .works
            .iter()
            .find(|w| w.id == id)
            .ok_or("Работа не найдена.")?;
        let token = crate::engine::feedback::card_token(core, &ws, w);
        if p.get("review_token").as_str().is_some_and(|t| t != token) {
            return Err("Работа изменилась. Откройте карточку заново.".into());
        }
        if !p.get("regenerate").bool_or(false) {
            if let Some(o) = ws.outcomes.get(&id) {
                if !o.oral.get("questions").as_arr().is_empty() {
                    return Ok(o.oral.clone());
                }
            }
        }
        token
    };
    extras::oral_questions(core, &id, &token)
}

pub(super) fn work_task(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // условие варианта, который решал студент, и ответы к нему — для карточки работы
    let id = p.get("id").str_or("");
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let w = ws
        .works
        .iter()
        .find(|w| w.id == id)
        .ok_or("работа не найдена")?;
    let set = core
        .set_for_work(&ws, w)
        .ok_or("для этой работы не найдено задание")?;
    let scan = core.scan(&ws, w);
    let vid = scan
        .variant_used
        .clone()
        .or(scan.variant_shown())
        .filter(|v| set.variants.contains_key(v.as_str()));
    let many = set.variants.len() > 1;
    let (task, key) = match vid
        .as_deref()
        .and_then(|v| set.variants.get(v))
        .or_else(|| {
            if many {
                None
            } else {
                set.variants.values().next()
            }
        }) {
        Some(v) => (v.task_visible.trim().to_string(), v.key.trim().to_string()),
        None => {
            // вариант не определён — все варианты подряд
            let (mut t, mut k) = (String::new(), String::new());
            for (id, v) in &set.variants {
                t.push_str(&format!(
                    "=== Вариант {} ===\n{}\n\n",
                    id,
                    v.task_visible.trim()
                ));
                if !v.key.trim().is_empty() {
                    k.push_str(&format!("=== Вариант {} ===\n{}\n\n", id, v.key.trim()));
                }
            }
            (t.trim().to_string(), k.trim().to_string())
        }
    };
    let general = set.general_key.trim().to_string();
    // файлы набора: условие и ответы; файл отдельного варианта — только этого варианта
    let files = |kind: crate::engine::assign::DocKind| -> Json {
        Json::Arr(
            ws.tasks
                .iter()
                .filter(|t| t.set_id() == set.id && t.kind == kind)
                .filter(
                    |t| match (crate::engine::text::find_variant(&t.name), vid.as_deref()) {
                        (Some(fv), Some(v)) => fv == v,
                        _ => true,
                    },
                )
                .map(|t| {
                    Json::obj()
                        .with("name", t.name.as_str())
                        .with("path", t.path.as_str())
                })
                .collect(),
        )
    };
    Ok(Json::obj()
        .with("code", set.code.as_str())
        .with("semester", set.semester.as_str())
        .with("title", set.title.as_str())
        .with("variant", vid.clone())
        .with("variants", set.variants.len())
        .with("task", task)
        .with("key", key)
        .with("general_key", general)
        .with(
            "hidden",
            vid.as_deref()
                .and_then(|v| set.variants.get(v))
                .map(|v| v.hidden.len())
                .unwrap_or(0),
        )
        .with("task_files", files(crate::engine::assign::DocKind::Task))
        .with("key_files", files(crate::engine::assign::DocKind::Key)))
}

pub(super) fn compare_works(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // две работы рядом: совпадающие куски подсвечены, текст условия — отдельно
    let (a, b) = (p.get("a").str_or(""), p.get("b").str_or(""));
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let wa = ws
        .works
        .iter()
        .find(|w| w.id == a)
        .ok_or("работа не найдена")?;
    let wb = ws
        .works
        .iter()
        .find(|w| w.id == b)
        .ok_or("работа не найдена")?;
    if !crate::engine::document_review::manual_pair_allowed(core, &ws, wa, wb) {
        return Err("Сравните работы одной группы, задания и семестра или две подтверждённые работы одного автора.".into());
    }
    wa.require_current()?;
    wb.require_current()?;
    let left = wa.comparison_material();
    let right = wb.comparison_material();
    let ignored = &crate::engine::document_review::pair_ignored(core, &ws, wa, wb);
    let usable = |m: &crate::engine::detect::Material| {
        let mut set = m.hashes();
        set.retain(|h| !ignored.contains(h));
        set
    };
    let (ha, hb) = (usable(&left), usable(&right));
    let common: std::collections::HashSet<u64> = ha.intersection(&hb).copied().collect();
    let denominator = ha.len().min(hb.len());
    let left_files = wa.bundle();
    let right_files = wb.bundle();
    let exact = left_files.is_some() && left_files == right_files;
    let shared = !exact
        && left_files.iter().flatten().any(|f| {
            right_files
                .as_ref()
                .is_some_and(|files| files.binary_search(f).is_ok())
        });
    let score = (!shared && denominator >= crate::engine::detect::MIN_FEATURES)
        .then(|| (100.0 * common.len() as f64 / denominator as f64).round());
    let side = |w: &crate::engine::core::Work,
                m: &crate::engine::detect::Material,
                other: &crate::engine::detect::Material,
                count: usize| {
        let (student, _) = core.student_of(&ws, w);
        let segs = m
            .marks(other, &common, ignored)
            .into_iter()
            .map(|(t, k)| Json::Arr(vec![Json::Str(t), Json::from(k as i64)]))
            .collect();
        Json::obj()
            .with("id", w.id.as_str())
            .with("name", w.name.as_str())
            .with("group", w.group.as_str())
            .with("student", student)
            .with("segments", Json::Arr(segs))
            .with("fragments", count)
    };
    let paths = (wa.path.clone(), wb.path.clone());
    let text_ok = |p: &str| {
        matches!(
            crate::engine::core::ext_of(p).trim_start_matches('.'),
            "docx" | "odt" | "txt" | "rtf" | "pdf"
        )
    };
    let prose = (text_ok(&wa.path) && text_ok(&wb.path))
        .then(|| (wa.comparison_source(), wb.comparison_source()));
    let mut signals = crate::engine::review_signals::pair(&ha, &hb, prose, None);
    let result = Json::obj()
        .with("a", side(wa, &left, &right, ha.len()))
        .with("b", side(wb, &right, &left, hb.len()))
        .with("score", score)
        .with("shared", shared)
        .with("common", common.len())
        .with("denominator", denominator)
        .with("minimum", crate::engine::detect::MIN_FEATURES)
        .with("sheet", left.is_sheet() || right.is_sheet())
        .with("exact", exact);
    drop(ws);
    let metadata = |p: &str| {
        if p.to_ascii_lowercase().ends_with(".docx")
            && std::fs::metadata(p).is_ok_and(|m| m.len() <= 8 * 1024 * 1024)
        {
            crate::engine::meta::read(p)
        } else {
            None
        }
    };
    if let (Some(a), Some(b)) = (metadata(&paths.0), metadata(&paths.1)) {
        signals.set(
            "office",
            crate::engine::review_signals::pair(
                &Default::default(),
                &Default::default(),
                None,
                Some((&a, &b)),
            )
            .get("office")
            .clone(),
        );
    }
    Ok(result.with("signals", signals))
}
