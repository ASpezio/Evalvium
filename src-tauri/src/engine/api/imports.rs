//! Обработчики после общих проверок прав и состояния приложения.
use super::*;

#[cfg(not(feature = "journal-only"))]
pub(super) fn add_paths(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let kind = p.get("kind").str_or("works");
    let paths = p.get("paths").str_list();
    if p.get("single_file").bool_or(false) {
        core.ensure_loaded()?;
        if kind != "works"
            || core.running.load(Ordering::SeqCst)
            || grader::TRIAL.load(Ordering::SeqCst)
            || paths.len() != 1
            || !std::fs::symlink_metadata(&paths[0]).is_ok_and(|m| m.is_file())
            || !crate::engine::core::SUPPORTED
                .contains(&crate::engine::core::ext_of(&paths[0]).as_str())
        {
            return Err(
                "Выберите один поддерживаемый файл работы после окончания проверки.".into(),
            );
        }
    }
    let before: std::collections::HashSet<_> = core
        .ws
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .works
        .iter()
        .map(|w| w.id.clone())
        .collect();
    let errors = if kind == "tasks" {
        core.add_tasks_in(
            &paths,
            None,
            &p.get("scope").str_or(""),
            &p.get("semester").str_or(""),
        )
    } else {
        Core::check_work_selection(&core.ws.lock().unwrap_or_else(|e| e.into_inner()), p, "")?;
        core.add_works_selected(
            &paths,
            None,
            &p.get("group").str_or(""),
            !p.get("single_file").bool_or(false),
            Some(p),
        )
    };
    let added: Vec<_> = core
        .ws
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .works
        .iter()
        .filter(|w| !before.contains(&w.id))
        .map(|w| w.id.clone())
        .collect();
    if p.get("single_file").bool_or(false) && !added.is_empty() {
        core.try_save_session()?;
    }
    if core.running.load(Ordering::SeqCst) {
        core.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .preparing
            .extend(added.iter().cloned());
    }
    core.compute_plagiarism();
    Ok(core
        .state_json()
        .with("errors", errors)
        .with("added_ids", added))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn merge_works(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let ids = p.get("ids").str_list();
    if ids.len() < 2 {
        return Err("Выберите хотя бы две работы, которые нужно объединить".into());
    }
    {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        // Сначала собрать комплект отдельно. Если вложение исчезло, список
        // и прежние оценки остаются на месте.
        if ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
            return Err("В списке есть повторные работы.".into());
        }
        let mut main = ws
            .works
            .iter()
            .find(|w| w.id == ids[0])
            .cloned()
            .ok_or("Работа не найдена")?;
        main.require_current()?;
        let initial_id = main.submission_id.clone();
        let key = |w: &crate::engine::core::Work| core.set_for_work(&ws, w).map(|s| s.id.clone());
        let task = key(&main);
        let mut db = std::iter::once(&main.path)
            .chain(&main.sources)
            .filter(|p| matches!(crate::engine::core::ext_of(p).as_str(), "mdb" | "accdb"))
            .count();
        let mut tags = main.review_tags.clone();
        for id in &ids[1..] {
            let w = ws
                .works
                .iter()
                .find(|w| &w.id == id)
                .ok_or("Работа уже удалена. Повторите выбор.")?;
            tags.extend(w.review_tags.iter().cloned());
            if !w.approved_authors.is_empty() {
                if !main.approved_authors.is_empty()
                    && core.authors(&ws, &main).0 != core.authors(&ws, w).0
                {
                    return Err(
                        "Файлы закреплены за разными авторами. Сверьте состав работы.".into(),
                    );
                }
                main.approved_authors = w.approved_authors.clone();
            }
            if w.student == main.student && w.confirmed_student {
                main.confirmed_student = true;
            }
            if w.semester != main.semester {
                return Err("Нельзя объединить в одну работу файлы разных семестров.".into());
            }
            if w.group != main.group || w.free_check() != main.free_check() || key(w) != task {
                return Err("Сначала назначьте всем файлам одну группу и задание.".into());
            }
            if !w.student.is_empty() && !main.student.is_empty() && w.student != main.student {
                return Err(
                    "Файлы закреплены за разными студентами. Уточните ФИО при разборе папки."
                        .into(),
                );
            }
            if main.student.is_empty() && !w.student.is_empty() {
                main.student = w.student.clone();
                main.confirmed_student = w.confirmed_student;
            }
            for path in std::iter::once(&w.path).chain(&w.sources) {
                if path == &main.path || main.sources.contains(path) {
                    continue;
                }
                if matches!(crate::engine::core::ext_of(path).as_str(), "accdb" | "mdb") {
                    db += 1;
                    if db > 1 {
                        return Err("Оставьте в комплекте одну базу Access.".into());
                    }
                }
                let bytes = crate::engine::vault::read_document(path).map_err(|e| {
                    format!(
                        "Не удалось присоединить «{}»: {e}",
                        crate::engine::core::file_name(path)
                    )
                })?;
                core.attach_one(&mut main, path, &bytes)?;
            }
        }
        core.finish_bundle(&mut main);
        ws.works.retain(|w| !ids[1..].contains(&w.id));
        for id in &ids[1..] {
            ws.outcomes.remove(id);
        }
        main.review_tags = crate::engine::review::tags(&Json::from(tags));
        if let Some(o) = ws.outcomes.get_mut(&ids[0]) {
            if o.final_grade().is_some() || !main.past_grades.is_empty() {
                main.submission_id = initial_id;
                core.retire_journal([(&main, true)]);
            }
            main.retire(o);
        }
        *ws.works
            .iter_mut()
            .find(|w| w.id == ids[0])
            .ok_or("работа не найдена")? = main;
    }
    core.compute_plagiarism();
    core.save_session();
    Ok(core.state_json())
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn moodle_import(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let semester = p.get("semester").str_or("").trim().to_owned();
    let selection = Json::obj()
        .with("semester", semester.as_str())
        .with("code", p.get("code").str_or(""))
        .with("free_check", p.get("free_check").bool_or(false))
        .with("free_note", p.get("free_note").str_or(""));
    Core::check_work_selection(
        &core.ws.lock().unwrap_or_else(|e| e.into_inner()),
        &selection,
        "",
    )?;
    // архив «Скачать все ответы» (.zip) или уже распакованная папка
    let path = p.get("path").str_or("");
    if path.is_empty() {
        return Err("Выберите архив Moodle или папку".into());
    }
    let src = std::path::PathBuf::from(&path);
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "moodle".into());
    let root = if path.to_lowercase().ends_with(".zip") {
        let safe: String = stem
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == ' ' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(60)
            .collect();
        let dest = crate::engine::moodle::new_unpack_dir(
            &core.data_dir.join("moodle"),
            &format!("{}-{}", safe.trim(), crate::engine::core::now_s()),
        )?;
        let n = crate::engine::moodle::unzip(&path, &dest)?;
        core.log(&format!(
            "Moodle: распаковано файлов: {} → {}",
            n,
            dest.display()
        ));
        dest
    } else if src.is_dir() {
        src.clone()
    } else {
        return Err("Нужен .zip-архив из Moodle или папка с распакованными ответами".into());
    };
    let (subs, skipped, no_files) =
        crate::engine::moodle::collect_ex(&root, crate::engine::core::SUPPORTED);
    let no_files_json = Json::Arr(
        no_files
            .iter()
            .map(|(s, f)| {
                Json::obj()
                    .with("student", s.as_str())
                    .with("files", f.clone())
            })
            .collect(),
    );
    if subs.is_empty() && !no_files.is_empty() {
        return Err(format!(
            "В архиве нет файлов, которые можно проверить: {}",
            no_files
                .iter()
                .take(5)
                .map(|(s, f)| format!("{} ({})", s, f.join(", ")))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    if subs.is_empty() {
        return Err("В архиве не найдено ответов Moodle: имена файлов должны быть вида «Фамилия Имя_123456_assignsubmission_file_…». Скачайте ответы кнопкой «Скачать все ответы» в задании Moodle.".into());
    }
    let group = {
        let g = p.get("group").str_or("");
        if g.trim().is_empty() {
            "Moodle".to_string()
        } else {
            g.trim().to_string()
        }
    };
    // тот же архив, загруженный повторно: ответы, которые уже есть, не дублируем
    // (но файлы, которых у такой работы ещё нет, — например Excel, — присоединяем к ней)
    let mut updated = 0usize;
    let mut batch_ids = Vec::new();
    let subs: Vec<crate::engine::moodle::Submission> = {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        let mut fresh = Vec::new();
        for s in subs {
            let h = crate::engine::vault::read(&s.main)
                .map(|b| crate::engine::core::fnv(&b))
                .unwrap_or(0);
            let name = crate::engine::core::file_name(&s.main);
            match ws.works.iter_mut().find(|w| {
                w.group == group
                    && w.semester == semester
                    && w.student == s.student
                    && w.hash == h
                    && crate::engine::core::file_name(&w.path) == name
            }) {
                Some(w) => {
                    let have: Vec<String> = w
                        .sources
                        .iter()
                        .map(|x| crate::engine::core::file_name(x))
                        .collect();
                    let missing: Vec<String> = s
                        .extra
                        .iter()
                        .filter(|x| !have.contains(&crate::engine::core::file_name(x)))
                        .cloned()
                        .collect();
                    if !missing.is_empty() {
                        let mut changed = w.clone();
                        let id = w.id.clone();
                        core.attach_sources(&mut changed, &missing);
                        if !changed.unavailable.is_empty() {
                            return Err(changed.unavailable);
                        }
                        changed.submission_id = w.submission_id.clone();
                        core.retire_journal([(&changed, true)]);
                        *w = changed;
                        let crate::engine::core::Workspace {
                            works, outcomes, ..
                        } = &mut *ws;
                        if let Some(w) = works.iter_mut().find(|w| w.id == id) {
                            w.retire(outcomes.entry(id.clone()).or_default());
                        }
                        updated += 1;
                        batch_ids.push(id);
                    }
                }
                None => fresh.push(s),
            }
        }
        fresh
    };
    if subs.is_empty() {
        core.compute_plagiarism();
        core.save_session();
        if updated == 0 {
            return Err("Все ответы из этого архива уже загружены".into());
        }
        let mut st = core.state_json();
        st.set("added_ids", batch_ids);
        st.set(
            "moodle",
            Json::obj()
                .with("students", 0)
                .with("updated", updated)
                .with("group", p.get("group").str_or("").as_str())
                .with("extra", 0)
                .with("skipped", Json::Arr(vec![]))
                .with("skipped_count", 0),
        );
        return Ok(st);
    }
    let mut subs = subs;
    let paths: Vec<String> = subs.iter().map(|s| s.main.clone()).collect();
    let mut errors = core.add_works_selected(&paths, None, &group, false, Some(&selection));
    // главный файл не прочитался (повреждён, пустой, под паролем) — студента не теряем:
    // берём следующий его файл, а остальные присоединяем как обычно
    let mut failed: Vec<String> = Vec::new();
    for s in subs.iter_mut() {
        let added = |c: &crate::engine::core::Core, path: &str| {
            c.ws.lock()
                .unwrap_or_else(|e| e.into_inner())
                .works
                .iter()
                .any(|w| w.path == path && w.semester == semester)
        };
        if added(core, &s.main) {
            continue;
        }
        let mut ok = false;
        for i in 0..s.extra.len() {
            let cand = s.extra[i].clone();
            let _ = core.add_works_selected(&[cand.clone()], None, &group, false, Some(&selection));
            if added(core, &cand) {
                let old = std::mem::replace(&mut s.main, cand);
                s.extra.remove(i);
                s.extra.push(old);
                ok = true;
                break;
            }
        }
        if !ok {
            failed.push(s.student.clone());
        }
    }
    if !failed.is_empty() {
        errors.push(format!(
            "Не удалось прочитать ни один файл студентов: {}",
            failed.join(", ")
        ));
    }
    {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        for s in &subs {
            if let Some(w) = ws
                .works
                .iter_mut()
                .find(|w| w.path == s.main && w.semester == semester)
            {
                w.student = s.student.clone();
                batch_ids.push(w.id.clone());
                // срок сдачи, указанный при импорте: время сдачи берётся из архива
                let dl = p.get("deadline").f64_or(0.0);
                if dl > 0.0 {
                    w.deadline = dl as u64;
                }
                // все остальные файлы студента — в ту же работу: Excel и PowerPoint
                // (часть заданий), второй документ, PDF, фото страниц и скриншоты
                if !s.extra.is_empty() {
                    core.attach_sources(w, &s.extra);
                }
            }
        }
        // срок, указанный при импорте, — и в календарь журнала группы
        if p.get("deadline").f64_or(0.0) > 0.0 {
            let ids: Vec<String> = ws
                .works
                .iter()
                .filter(|w| w.semester == semester && subs.iter().any(|s| s.main == w.path))
                .map(|w| w.id.clone())
                .collect();
            core.deadlines_to_journal(&ws, &ids)?;
        }
    }
    // студентов — в список группы (журнал), если их там ещё нет
    if p.get("roster").bool_or(true) {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let list = j.rosters.entry(group.clone()).or_default();
        let mut added = 0;
        for name in subs
            .iter()
            .map(|s| &s.student)
            .chain(no_files.iter().map(|x| &x.0))
        {
            if !list
                .iter()
                .any(|n| crate::engine::moodle::same_person(n, name))
            {
                list.push(name.clone());
                added += 1;
            }
        }
        if added > 0 {
            j.save()?;
        }
    }
    core.save_session();
    let mut st = core.state_json();
    st.set("errors", errors);
    st.set("added_ids", batch_ids);
    st.set(
        "moodle",
        Json::obj()
            .with("students", subs.len() - failed.len())
            .with("no_files", no_files_json)
            .with("updated", updated)
            .with("group", group.as_str())
            .with("extra", subs.iter().map(|s| s.extra.len()).sum::<usize>())
            .with(
                "skipped",
                skipped.iter().take(20).cloned().collect::<Vec<_>>(),
            )
            .with("skipped_count", skipped.len()),
    );
    Ok(st)
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn moodle_import_grades(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // оценки из Moodle → журнал группы
    let path = p.get("path").str_or("");
    let group = p.get("group").str_or("").trim().to_string();
    if group.is_empty() {
        return Err("Выберите группу".into());
    }
    // строки могут прийти готовыми (оценки, загруженные из Moodle напрямую)
    let rows: Vec<Vec<String>> = if !p.get("rows").as_arr().is_empty() {
        p.get("rows")
            .as_arr()
            .iter()
            .map(|r| r.as_arr().iter().map(|c| c.str_or("")).collect())
            .collect()
    } else {
        let bytes = crate::engine::vault::read_document(&path)
            .map_err(|e| format!("не удалось открыть файл: {}", e))?;
        crate::engine::moodle::table_rows(&path, &bytes)
    };
    let list = crate::engine::moodle::import_grades_as(
        &rows,
        &p.get("code").str_or(""),
        &p.get("prefer").str_or("auto"),
    )?;
    let replace = p.get("replace").bool_or(false);
    let add_roster = p.get("roster").bool_or(true);
    let (mut added, mut updated, mut skipped, mut new_students, mut flagged) = (0, 0, 0, 0, 0);
    let mut copy_flagged = 0;
    let (mut comments, mut no_variant) = (0, 0);
    // одинаковые ФИО в разных строках файла (например, обезличенный файл) — оценки таких строк сольются
    let mut seen_names: std::collections::BTreeMap<String, usize> = Default::default();
    {
        let mut per: std::collections::BTreeSet<(String, String)> = Default::default();
        for im in &list {
            if !per.insert((
                crate::engine::moodle::name_key(&im.student),
                im.code.clone(),
            )) {
                *seen_names
                    .entry(crate::engine::moodle::name_key(&im.student))
                    .or_default() += 1;
            }
        }
    }
    let dup_rows: usize = seen_names.values().sum();
    let mut codes: Vec<String> = Vec::new();
    let mut tests: Vec<String> = Vec::new();
    let subject = p.get("subject").str_or("").trim().to_string();
    let semester = p.get("semester").str_or("");
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
        let mut targets = std::collections::BTreeMap::new();
        let mut claimed = std::collections::BTreeSet::new();
        for im in &list {
            let source = (im.code.as_str(), im.header.as_str());
            if targets.contains_key(&source) {
                continue;
            }
            let keys: Vec<_> = j
                .topic_keys_named(&group, &im.code)
                .into_iter()
                .filter(|key| {
                    let t = j.topic(&group, key);
                    (subject.is_empty() || t.subject == subject)
                        && (semester.is_empty() || j.topic_dates(&group, key, &t, tz).1 == semester)
                })
                .collect();
            let exact: Vec<_> = keys
                .iter()
                .filter(|key| !im.header.is_empty() && j.topic(&group, key).moodle == im.header)
                .collect();
            let target = match (exact.as_slice(), keys.as_slice()) {
                ([key], _) => (*key).clone(),
                ([], [key]) => key.clone(),
                ([], []) => j.fresh_topic_key(&group, &im.code, &subject, &semester),
                _ => {
                    return Err(format!(
                        "«{}» относится к нескольким темам. Выберите предмет и семестр в журнале.",
                        im.code
                    ))
                }
            };
            if !claimed.insert(target.clone()) {
                return Err(format!("В файле несколько столбцов с шифром «{}». Загрузите их по отдельности, чтобы не смешать оценки.", im.code));
            }
            targets.insert(source, target);
        }
        // группа из импорта сразу видна в «Группах и направлениях»
        j.ensure_group(&group);
        for im in &list {
            let code = targets[&(im.code.as_str(), im.header.as_str())].clone();
            // ФИО из Moodle — к записи в списке группы («Лесовиков Иван» = «Иван Лесовиков»)
            let roster = j.rosters.get(&group).cloned().unwrap_or_default();
            let name = match j.find_student(&group, &im.student).or_else(|| {
                roster
                    .iter()
                    .find(|n| crate::engine::moodle::same_person(n, &im.student))
                    .cloned()
            }) {
                Some(n) => n,
                None => {
                    if add_roster {
                        j.rosters
                            .entry(group.clone())
                            .or_default()
                            .push(im.student.clone());
                        new_students += 1;
                    }
                    im.student.clone()
                }
            };
            if !im.email.trim().is_empty() {
                j.emails
                    .entry(group.clone())
                    .or_default()
                    .insert(name.clone(), im.email.trim().to_string());
            }
            if !codes.contains(&code) {
                codes.push(code.clone());
                j.touch_topic(&group, &code, &im.kind, &im.title, &subject);
                if !semester.is_empty() {
                    let mut t = j.topic(&group, &code);
                    if t.semester.is_empty() {
                        t.semester = semester.clone();
                        j.set_topic(&group, &code, t);
                    }
                }
                j.note_moodle(
                    &group,
                    &code,
                    &im.header,
                    p.get("scales").get(&im.header).as_f64().unwrap_or(im.scale),
                );
                if j.kind_of(&group, &code) == "test" {
                    tests.push(code.clone());
                }
            }
            let exists = j
                .entries
                .iter()
                .any(|e| e.group == group && e.student == name && e.code == code);
            if exists && !replace {
                // оценку не трогаем, но отзыв из Moodle дописываем, если его ещё не было
                if !im.comment.trim().is_empty() {
                    if let Some(e) = j.entries.iter_mut().find(|e| {
                        e.group == group
                            && e.student == name
                            && e.code == code
                            && e.comment.trim().is_empty()
                    }) {
                        e.comment = im.comment.clone();
                        e.flag = crate::engine::journal::comment_flags(&im.comment);
                        comments += 1;
                        if crate::engine::journal::mentions_ai(&im.comment) {
                            flagged += 1;
                        }
                        if crate::engine::journal::mentions_no_variant(&im.comment) {
                            no_variant += 1;
                        }
                        if crate::engine::journal::mentions_copy(&im.comment) {
                            copy_flagged += 1;
                        }
                        continue;
                    }
                }
                skipped += 1;
                continue;
            }
            if !im.comment.trim().is_empty() {
                comments += 1;
            }
            if crate::engine::journal::mentions_no_variant(&im.comment) {
                no_variant += 1;
            }
            j.upsert(Entry {
                group: group.clone(),
                student: name,
                origin: None,
                code: code.clone(),
                // как в Moodle, до сотых: тест на 2,6 или 3,8 так и остаётся (не округляется до половинок)
                grade: Some(((im.grade.clamp(0.0, 5.0)) * 100.0).round() / 100.0),
                violation: String::new(),
                date: crate::engine::core::now_s(),
                file: "из Moodle".into(),
                variant: String::new(),
                comment: im.comment.clone(),
                style: Vec::new(),
                // в отзыве преподаватель упомянул ИИ или нейросеть — помечаем оценку
                flag: crate::engine::journal::comment_flags(&im.comment),
                learning: Json::Null,
            });
            if crate::engine::journal::mentions_ai(&im.comment) {
                flagged += 1;
            }
            if crate::engine::journal::mentions_copy(&im.comment) {
                copy_flagged += 1;
            }
            if exists {
                updated += 1;
            } else {
                added += 1;
            }
        }
        // студенты без единой оценки в файле — тоже в список группы (у них долги)
        if add_roster {
            for (name, email) in crate::engine::moodle::students_of(&rows) {
                let roster = j.rosters.get(&group).cloned().unwrap_or_default();
                if !roster
                    .iter()
                    .any(|n| crate::engine::moodle::same_person(n, &name))
                {
                    j.rosters
                        .entry(group.clone())
                        .or_default()
                        .push(name.clone());
                    new_students += 1;
                    if !email.trim().is_empty() {
                        j.emails
                            .entry(group.clone())
                            .or_default()
                            .insert(name, email.trim().to_string());
                    }
                }
            }
        }
        j.save()?;
    }
    let mut v = journal_view(core, &p);
    v.set(
        "imported",
        Json::obj()
            .with("added", added)
            .with("updated", updated)
            .with("skipped", skipped)
            .with("students", new_students)
            .with("codes", codes)
            .with("tests", tests)
            .with("flagged", flagged)
            .with("copied", copy_flagged)
            .with("comments", comments)
            .with("no_variant", no_variant)
            .with("dup_names", seen_names.len())
            .with("dup_rows", dup_rows)
            .with("group", group.as_str()),
    );
    Ok(v)
}

pub(super) fn roster_import(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // Journal-only reads documents; only the grading edition may consult a model for a photo.
    #[cfg(feature = "journal-only")]
    let _ = core;
    // список студентов из файла (Excel, Word, текст) или с фото / из буфера обмена
    #[cfg(feature = "journal-only")]
    let (text, from) = {
        let path = p.get("path").str_or("");
        if path.is_empty() || crate::engine::docx::is_image(&path) || !p.get("image").is_null() {
            return Err("Для списка выберите текстовый файл, Word или Excel.".into());
        }
        let bytes = crate::engine::vault::read_document(&path)
            .map_err(|e| format!("Не удалось открыть файл: {e}"))?;
        let ex = crate::engine::core::extract_safe(&path, &bytes)?;
        (ex.visible(), crate::engine::core::file_name(&path))
    };
    #[cfg(not(feature = "journal-only"))]
    let (text, from) = if let Some(img) = p.get("image").as_str().filter(|x| !x.is_empty()) {
        let mime = p.get("mime").str_or("image/png");
        (
            grader::vision_text(
                core,
                crate::engine::roster::SYSTEM_VISION_ROSTER,
                "Перепиши список студентов с этого изображения.",
                &[(mime, img.to_string())],
                true,
            )?,
            "фото".to_string(),
        )
    } else {
        let path = p.get("path").str_or("");
        if path.is_empty() {
            return Err("Выберите файл со списком".into());
        }
        let bytes = crate::engine::vault::read_document(&path)
            .map_err(|e| format!("Не удалось открыть файл: {}", e))?;
        if crate::engine::raster_import::is_tiff(&path) {
            let imgs: Vec<_> = crate::engine::raster_import::tiff_pages(&bytes)?
                .iter()
                .map(|b| ("image/png".to_string(), b64(b)))
                .collect();
            (
                grader::vision_text(
                    core,
                    crate::engine::roster::SYSTEM_VISION_ROSTER,
                    "Перепиши список студентов со страниц TIFF.",
                    &imgs,
                    true,
                )?,
                "фото".to_string(),
            )
        } else if crate::engine::raster_import::is_avif(&path) {
            return Err("Для импорта списка сохраните AVIF как PNG или JPEG.".into());
        } else if crate::engine::docx::is_image(&path) {
            let mime = crate::engine::docx::image_mime(&path).to_string();
            (
                grader::vision_text(
                    core,
                    crate::engine::roster::SYSTEM_VISION_ROSTER,
                    "Перепиши список студентов с этого изображения.",
                    &[(mime, b64(&bytes))],
                    true,
                )?,
                "фото".to_string(),
            )
        } else {
            let ex = crate::engine::core::extract_safe(&path, &bytes)?;
            if ex.needs_pdf {
                return Err("Список в PDF не читается напрямую — сохраните его как Word или Excel, либо сделайте снимок экрана и загрузите как фото".into());
            }
            let t = ex.visible();
            if t.trim().is_empty() {
                return Err(ex
                    .notes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "В файле не найден текст".into()));
            }
            (t, crate::engine::core::file_name(&path))
        }
    };
    let rows = crate::engine::roster::parse(&text);
    if rows.is_empty() {
        return Err(format!("В {} не найдено ни одного ФИО. Проверьте, что в списке есть фамилии и имена (по одному студенту в строке или в ячейке).", if from == "фото" { "распознанном тексте" } else { "файле" }));
    }
    Ok(Json::obj()
        .with(
            "rows",
            Json::Arr(
                rows.iter()
                    .map(|r| {
                        Json::obj()
                            .with("name", r.name.as_str())
                            .with("variant", r.variant.clone().unwrap_or_default())
                    })
                    .collect(),
            ),
        )
        .with("from", from)
        .with("text", crate::engine::text::clip(&text, 4000)))
}

pub(super) fn roster_parse(p: &Json) -> Result<Json, String> {
    let rows = crate::engine::roster::parse(&p.get("text").str_or(""));
    if rows.is_empty() {
        return Err("Не найдено ни одного ФИО — пишите по одному студенту в строке: «Фамилия Имя» (можно с вариантом: «Лесовиков Иван — 3»)".into());
    }
    Ok(Json::obj().with(
        "rows",
        Json::Arr(
            rows.iter()
                .map(|r| {
                    Json::obj()
                        .with("name", r.name.as_str())
                        .with("variant", r.variant.clone().unwrap_or_default())
                })
                .collect(),
        ),
    ))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn add_photo_work(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // одна работа из нескольких фото (страницы тетради), студент выбран вручную
    let paths = p.get("paths").str_list();
    let group = p.get("group").str_or("").trim().to_string();
    let student = p.get("student").str_or("").trim().to_string();
    if paths.is_empty() {
        return Err("Выберите фото страниц работы".into());
    }
    {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        Core::check_work_selection(&ws, p, "")?;
        if ws
            .works
            .iter()
            .any(|w| w.path == paths[0] || w.sources.contains(&paths[0]))
        {
            return Err("Это фото уже загружено в другую работу".into());
        }
    }
    let errors = core.add_works_selected(&paths[..1], None, &group, false, Some(p));
    if let Some(e) = errors.first() {
        return Err(e.clone());
    }
    let id = {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        let w = ws
            .works
            .iter_mut()
            .find(|w| w.path == paths[0])
            .ok_or("Это фото уже загружено в другую работу")?;
        if !student.is_empty() {
            w.student = student.clone();
            w.confirmed_student = true;
            w.approved_authors = vec![core
                .journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .author(&w.group, &student)];
        }
        if paths.len() > 1 {
            core.attach_sources(w, &paths[1..]);
        }
        w.id.clone()
    };
    core.compute_plagiarism();
    core.save_session();
    Ok(core.state_json().with("added_ids", vec![id]))
}

pub(super) fn import_inspect(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let mut manifest =
        crate::engine::transfer::inspect(&p.get("path").str_or(""), || pack_code(core, &p))?;
    if !core.checking_enabled() {
        if let Some(parts) = manifest.get_mut("parts") {
            parts.remove("chat_history");
            parts.remove("course_assist");
            parts.remove("review_drafts");
        }
        if let Some(counts) = manifest.get_mut("counts") {
            counts.remove("chat_history");
            counts.remove("course_materials");
            counts.remove("course_templates");
            counts.remove("review_drafts");
        }
    }
    Ok(manifest)
}

pub(super) fn import_all(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let r = crate::engine::transfer::import(
        core,
        &p.get("path").str_or(""),
        crate::engine::transfer::Parts::user_selection(p.get("parts")),
        || pack_code(core, &p),
    )?;
    Ok(core
        .state_json()
        .with("imported", r.get("imported").clone())
        .with(
            "curriculum_conflicts",
            r.get("curriculum_conflicts").clone(),
        )
        .with("skipped_course", r.get("skipped_course").clone())
        .with("imported_drafts", r.get("imported_drafts").clone())
        .with("skipped_drafts", r.get("skipped_drafts").clone()))
}
