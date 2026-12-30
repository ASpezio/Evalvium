//! Веб-службы Moodle. Обработчики вызываются после общих проверок IPC.
use super::*;

pub(super) fn connect(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // адрес + ключ, или адрес + логин/пароль (ключ службы мобильного приложения)
    let url = crate::engine::moodle_ws::normalize_base(&p.get("url").str_or(""));
    if url.len() < 12 {
        return Err("Укажите адрес сайта Moodle, например https://moodle.college.ru".into());
    }
    let mut token = p.get("token").str_or("").trim().to_string();
    if token.is_empty() {
        let user = p.get("username").str_or("");
        let pass = p.get("password").str_or("");
        if user.trim().is_empty() || pass.is_empty() {
            return Err("Укажите ключ доступа или логин и пароль от Moodle".into());
        }
        token = crate::engine::moodle_ws::get_token(
            &*core.http,
            &url,
            user.trim(),
            &pass,
            &p.get("service").str_or(""),
        )?;
    }
    let ws = crate::engine::moodle_ws::Ws::new(&url, &token);
    let info = ws.site_info(&*core.http)?;
    let conf = Json::obj()
        .with("url", url.as_str())
        .with("token", token.as_str())
        .with("site", info.get("sitename").str_or("").as_str())
        .with("user", info.get("fullname").str_or("").as_str())
        .with("userid", info.get("userid").f64_or(0.0));
    {
        let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = st.clone();
        next.set("moodle_ws", conf);
        core.write_settings_file(&next)?;
        *st = next;
    }
    core.log(&format!(
        "Moodle: подключено к «{}» как {}",
        info.get("sitename").str_or(""),
        info.get("fullname").str_or("")
    ));
    Ok(core.state_json())
}

pub(super) fn disconnect(core: &Arc<Core>) -> Result<Json, String> {
    {
        let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
        let url = st.get("moodle_ws").get("url").clone();
        let mut next = st.clone();
        next.set(
            "moodle_ws",
            Json::obj()
                .with("url", url)
                .with("token", "")
                .with("site", "")
                .with("user", "")
                .with("userid", 0),
        );
        core.write_settings_file(&next)?;
        *st = next;
    }
    Ok(core.state_json())
}

pub(super) fn courses(core: &Arc<Core>) -> Result<Json, String> {
    let (ws, uid) = moodle_ws_of(core)?;
    let list = ws.courses(&*core.http, uid)?;
    let courses: Vec<Json> = list
        .iter()
        .map(|c| {
            Json::obj()
                .with("id", c.get("id").f64_or(0.0))
                .with("name", c.get("fullname").str_or("").as_str())
                .with("short", c.get("shortname").str_or("").as_str())
        })
        .collect();
    Ok(Json::obj().with("courses", Json::Arr(courses)))
}

pub(super) fn course(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // задания и группы курса
    let (ws, _) = moodle_ws_of(core)?;
    let cid = p.get("course").f64_or(0.0) as i64;
    let assigns: Vec<Json> = ws
        .assignments(&*core.http, cid)?
        .iter()
        .map(|a| {
            Json::obj()
                .with("id", a.get("id").f64_or(0.0))
                .with("name", a.get("name").str_or("").as_str())
                .with("duedate", a.get("duedate").f64_or(0.0))
                .with("grade", a.get("grade").f64_or(0.0))
        })
        .collect();
    let groups: Vec<Json> = ws
        .groups(&*core.http, cid)
        .unwrap_or_default()
        .iter()
        .map(|g| {
            Json::obj()
                .with("id", g.get("id").f64_or(0.0))
                .with("name", g.get("name").str_or("").as_str())
        })
        .collect();
    Ok(Json::obj()
        .with("assignments", Json::Arr(assigns))
        .with("groups", Json::Arr(groups)))
}

pub(super) fn fetch(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // ответы задания → папка как у архива «Скачать все ответы» → обычная загрузка из Moodle
    let (ws, _) = moodle_ws_of(core)?;
    let cid = p.get("course").f64_or(0.0) as i64;
    let aid = p.get("assign").f64_or(0.0) as i64;
    let mgroup = p.get("mgroup").f64_or(0.0) as i64;
    let users = ws.users(&*core.http, cid)?;
    let in_group = |u: &Json| {
        mgroup == 0
            || u.get("groups")
                .as_arr()
                .iter()
                .any(|g| g.get("id").f64_or(0.0) as i64 == mgroup)
    };
    let subs = ws.submissions(&*core.http, aid)?;
    let aname = p.get("assign_name").str_or("задание");
    let dest = core.data_dir.join("moodle").join(format!(
        "{}-{}",
        crate::engine::moodle_ws::safe_name(&aname)
            .chars()
            .take(50)
            .collect::<String>(),
        crate::engine::core::now_s()
    ));
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let (mut students, mut files, mut errors) = (0usize, 0usize, Vec::<String>::new());
    for s in subs
        .iter()
        .filter(|s| s.status == "submitted" || !s.files.is_empty() || !s.text.trim().is_empty())
    {
        let Some(u) = users
            .iter()
            .find(|u| u.get("id").f64_or(0.0) as i64 == s.userid)
        else {
            continue;
        };
        if !in_group(u) {
            continue;
        }
        let full = u.get("fullname").str_or("");
        let base = format!(
            "{}_{}_assignsubmission_file_",
            crate::engine::moodle_ws::safe_name(&full),
            s.userid
        );
        let mut any = false;
        for f in &s.files {
            let dir = dest.join(&base);
            let _ = std::fs::create_dir_all(&dir);
            match ws.download(&*core.http, &f.url) {
                Ok(b) => {
                    let fp = dir.join(crate::engine::moodle_ws::safe_name(&f.name));
                    if crate::engine::vault::write(&fp, &b).is_ok() {
                        // время сдачи — как в Moodle (по нему считается опоздание)
                        let t = if f.mtime > 0 { f.mtime } else { s.modified };
                        if t > 0 {
                            if let Ok(fh) = std::fs::File::options().write(true).open(&fp) {
                                let _ = fh.set_modified(
                                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(t),
                                );
                            }
                        }
                        files += 1;
                        any = true;
                    }
                }
                Err(e) => errors.push(format!("{} — {}: {}", full, f.name, e)),
            }
        }
        if !s.text.trim().is_empty() {
            let fp = dest.join(format!(
                "{}_{}_assignsubmission_onlinetext_onlinetext.html",
                crate::engine::moodle_ws::safe_name(&full),
                s.userid
            ));
            if crate::engine::vault::write(&fp, format!("<html><body>{}</body></html>", s.text))
                .is_ok()
            {
                files += 1;
                any = true;
            }
        }
        if any {
            students += 1;
        }
    }
    if students == 0 {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(if errors.is_empty() {
            "В этом задании пока нет ответов студентов (с учётом выбранной группы)".into()
        } else {
            format!("Не удалось скачать ответы: {}", errors.join("; "))
        });
    }
    core.log(&format!(
        "Moodle: скачано ответов {} (файлов {}) из «{}»",
        students, files, aname
    ));
    let mut p2 = p.clone();
    p2.set("path", dest.to_string_lossy().to_string());
    let mut st = handle_inner(core, "moodle_import", &p2)?;
    st.set(
        "fetched",
        Json::obj()
            .with("students", students)
            .with("files", files)
            .with("errors", errors),
    );
    Ok(st)
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn grades(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // оценки и отзывы курса из Moodle → тот же разбор, что у файла экспорта
    let (ws, _) = moodle_ws_of(core)?;
    let cid = p.get("course").f64_or(0.0) as i64;
    let mgroup = p.get("mgroup").f64_or(0.0) as i64;
    let only: Option<Vec<i64>> = if mgroup > 0 {
        Some(
            ws.users(&*core.http, cid)?
                .iter()
                .filter(|u| {
                    u.get("groups")
                        .as_arr()
                        .iter()
                        .any(|g| g.get("id").f64_or(0.0) as i64 == mgroup)
                })
                .map(|u| u.get("id").f64_or(0.0) as i64)
                .collect(),
        )
    } else {
        None
    };
    let (rows, scales) = ws.grade_rows(&*core.http, cid, only.as_deref())?;
    if rows.len() < 2 {
        return Err(
            "В курсе нет студентов с оценками (или у ключа нет доступа к журналу оценок)".into(),
        );
    }
    let mut p2 = p.clone();
    p2.set(
        "rows",
        Json::Arr(
            rows.into_iter()
                .map(|r| Json::Arr(r.into_iter().map(Json::from).collect()))
                .collect(),
        ),
    );
    p2.set("prefer", "value");
    let mut sc = Json::obj();
    for (h, m) in scales {
        sc.set(&h, m);
    }
    p2.set("scales", sc);
    handle_inner(core, "moodle_import_grades", &p2)
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn dates(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    // даты открытия и сроки сдачи заданий и тестов курса → темы журнала групп.
    // moodle_ics_dates — то же из экспорта календаря Moodle (.ics), без ключа веб-служб
    let ics = method == "moodle_ics_dates";
    let cid = p.get("course").f64_or(0.0) as i64;
    let groups = {
        let g = p.get("groups").str_list();
        if g.is_empty() {
            vec![p.get("group").str_or("")]
        } else {
            g
        }
    };
    let groups: Vec<String> = groups.into_iter().filter(|g| !g.is_empty()).collect();
    if groups.is_empty() {
        return Err("Выберите группу журнала".into());
    }
    let dry = p.get("dry").bool_or(true);
    let overwrite = p.get("overwrite").bool_or(true);
    let create = p.get("create").bool_or(false);
    let tz = crate::engine::report::TZ_MIN.load(Ordering::Relaxed) * 60;
    let local = |t: f64| -> String {
        if t <= 0.0 {
            return String::new();
        }
        let s = t as i64 + tz;
        let day = crate::engine::core::ymd(s);
        let sec = s.rem_euclid(86400);
        format!("{}T{:02}:{:02}", day, sec / 3600, (sec % 3600) / 60)
    };
    // элементы курса: (название, вид, выдано, срок)
    let mut items: Vec<(String, &str, String, String)> = Vec::new();
    let mut quiz_err = String::new();
    let mut courses: Vec<String> = Vec::new();
    if ics {
        let path = p.get("path").str_or("");
        let bytes =
            std::fs::read(&path).map_err(|e| format!("Не удалось прочитать «{}»: {}", path, e))?;
        let text = String::from_utf8_lossy(&bytes).to_string();
        if !text.contains("BEGIN:VCALENDAR") {
            return Err("Это не файл календаря (.ics). В Moodle: «Календарь» → «Экспорт календаря» → «Экспорт».".into());
        }
        let only = p.get("ics_course").str_or("");
        for it in crate::engine::moodle::ics_items(&text, tz) {
            if !it.course.is_empty() && !courses.contains(&it.course) {
                courses.push(it.course.clone());
            }
            if !only.is_empty() && it.course != only {
                continue;
            }
            items.push((
                it.name,
                it.kind,
                local(it.opens as f64).get(..10).unwrap_or("").to_string(),
                local(it.due as f64),
            ));
        }
    } else {
        let (ws, _) = moodle_ws_of(core)?;
        for a in ws.assignments(&*core.http, cid)? {
            let due = if a.get("duedate").f64_or(0.0) > 0.0 {
                a.get("duedate").f64_or(0.0)
            } else {
                a.get("cutoffdate").f64_or(0.0)
            };
            items.push((
                a.get("name").str_or(""),
                "work",
                local(a.get("allowsubmissionsfromdate").f64_or(0.0))
                    .get(..10)
                    .unwrap_or("")
                    .to_string(),
                local(due),
            ));
        }
        if p.get("quizzes").bool_or(true) {
            match ws.quizzes(&*core.http, cid) {
                Ok(list) => {
                    for q in list {
                        items.push((
                            q.get("name").str_or(""),
                            "test",
                            local(q.get("timeopen").f64_or(0.0))
                                .get(..10)
                                .unwrap_or("")
                                .to_string(),
                            local(q.get("timeclose").f64_or(0.0)),
                        ));
                    }
                }
                Err(e) => quiz_err = e,
            }
        }
    }
    let norm = |s: &str| {
        s.to_lowercase()
            .replace('ё', "е")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut out = Vec::new();
    let (mut upd, mut created) = (0usize, 0usize);
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        for g in &groups {
            for (name, kind, issued, due) in &items {
                if issued.is_empty() && due.is_empty() {
                    continue;
                }
                let guess = crate::engine::text::find_work_code(name)
                    .map(|c| crate::engine::moodle::sub_code(&c, name))
                    .map(|c| {
                        if c == *name {
                            crate::engine::text::find_work_code(name).unwrap_or_default()
                        } else {
                            c
                        }
                    })
                    .unwrap_or_default();
                let mut keys = crate::engine::schedule::keys_of(name, "", kind);
                // «Тестирование по разделу 1» ↔ «Тест 1» — после точных совпадений
                if let Some(r) = keys
                    .iter()
                    .find(|x| x.starts_with("тест:р") || x.starts_with("тест:м"))
                    .cloned()
                {
                    keys.push(format!("тест:{}", &r["тест:р".len()..]));
                }
                // Точный заголовок Moodle, затем название/шифр, затем ключ.
                // Не меняем первый из нескольких столбцов с одинаковым шифром.
                let term = j.semester_for(
                    g,
                    if issued.is_empty() {
                        due.get(..10).unwrap_or("")
                    } else {
                        issued
                    },
                );
                let subject = p.get("f_subject").str_or("");
                let codes = j.codes_of(g);
                let exact: Vec<_> = codes
                    .iter()
                    .filter(|c| {
                        let t = j.topic(g, c);
                        let mname = t
                            .moodle
                            .split_once(':')
                            .map(|(_, m)| m.trim())
                            .unwrap_or("");
                        !mname.is_empty()
                            && norm(mname) == norm(name)
                            && (subject.is_empty() || subject == t.subject)
                    })
                    .collect();
                let matches: Vec<_> = codes
                    .iter()
                    .filter(|c| {
                        let t = j.topic(g, c);
                        if !subject.is_empty() && subject != t.subject {
                            return false;
                        }
                        let label = crate::engine::journal::topic_label(c);
                        if !exact.is_empty() {
                            return exact.contains(c);
                        }
                        (!t.title.is_empty() && norm(&t.title) == norm(name))
                            || norm(label) == norm(name)
                            || (!guess.is_empty() && label == guess)
                            || {
                                let ks = crate::engine::schedule::keys_of(
                                    label,
                                    &t.title,
                                    &j.kind_of(g, c),
                                );
                                keys.iter()
                                    .filter(|k| !k.starts_with("txt:"))
                                    .any(|k| ks.contains(k))
                            }
                    })
                    .collect();
                let (found, ambiguous) = match matches.as_slice() {
                    [] => (None, false),
                    [code] => (Some((*code).clone()), false),
                    _ => {
                        let in_term: Vec<_> = matches
                            .iter()
                            .filter(|c| {
                                let t = j.topic(g, c);
                                !term.is_empty() && j.topic_dates(g, c, &t, tz).1 == term
                            })
                            .collect();
                        match in_term.as_slice() {
                            [c] => (Some((***c).clone()), false),
                            _ => (None, true),
                        }
                    }
                };
                let label = if guess.is_empty() {
                    name.chars().take(60).collect::<String>()
                } else {
                    guess.clone()
                };
                let code = found
                    .clone()
                    .unwrap_or_else(|| j.fresh_topic_key(g, &label, &subject, &term));
                let old = j.topic(g, &code);
                let new_issued = if !issued.is_empty() && (overwrite || old.issued.is_empty()) {
                    issued.clone()
                } else {
                    old.issued.clone()
                };
                let new_due = if !due.is_empty() && (overwrite || old.deadline.is_empty()) {
                    due.clone()
                } else {
                    old.deadline.clone()
                };
                let action = if ambiguous {
                    "skip"
                } else if found.is_some() {
                    if new_issued != old.issued || new_due != old.deadline {
                        "update"
                    } else {
                        "same"
                    }
                } else if create {
                    "create"
                } else {
                    "skip"
                };
                out.push(
                    Json::obj()
                        .with("group", g.as_str())
                        .with("moodle", name.as_str())
                        .with("kind", *kind)
                        .with("code", code.as_str())
                        .with("code_label", crate::engine::journal::topic_label(&code))
                        .with("ambiguous", ambiguous)
                        .with("exists", found.is_some())
                        .with("old_issued", old.issued.as_str())
                        .with("old_deadline", old.deadline.as_str())
                        .with("issued", new_issued.as_str())
                        .with("deadline", new_due.as_str())
                        .with("action", action),
                );
                if dry || action == "skip" || action == "same" {
                    continue;
                }
                let mut t = old.clone();
                t.issued = new_issued;
                t.deadline = new_due;
                if found.is_none() {
                    t.subject = subject;
                    t.semester = term;
                    if *kind != crate::engine::journal::auto_kind(&label, name) {
                        t.kind = kind.to_string();
                    }
                    if name != &label {
                        t.title = name.clone();
                    }
                    t.moodle = format!(
                        "{}:{}",
                        if *kind == "test" {
                            "Тест"
                        } else {
                            "Задание"
                        },
                        name
                    );
                    t.short = crate::engine::journal::auto_short(&code, name);
                    created += 1;
                } else {
                    upd += 1;
                }
                j.set_topic(g, &code, t);
            }
        }
        if !dry {
            j.save()?;
        }
    }
    let mut r = if dry {
        Json::obj()
    } else {
        journal_view(core, p)
    };
    r.set("plan", Json::Arr(out));
    r.set("updated", upd);
    r.set("created", created);
    r.set("quiz_error", quiz_err);
    r.set("courses", courses);
    Ok(r)
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn push(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // оценки и отзывы журнала группы → задания Moodle. dry — план: что стоит в Moodle сейчас,
    // что отправится (по каждому студенту); иначе — отправка и проверка, что оценки встали
    let (ws, _) = moodle_ws_of(core)?;
    let cid = p.get("course").f64_or(0.0) as i64;
    let group = p.get("group").str_or("");
    let with_fb = p.get("feedback").bool_or(false);
    let fb_add = p.get("feedback_add").str_or("").trim().to_string();
    let release = p.get("release").bool_or(true);
    let only_changed = p.get("only_changed").bool_or(true);
    let dry = p.get("dry").bool_or(true);
    if !dry
        && (!p.get("confirmed").bool_or(false)
            || p.get("ticket").as_str().is_none_or(str::is_empty)
            || p.get("codes").as_arr().is_empty()
            || p.get("codes").str_list().iter().any(|k| {
                p.get("only").get(k).as_arr().is_empty() || p.get("map").get(k).i64_or(0) <= 0
            }))
    {
        return Err("Сначала выберите получателей и подтвердите предпросмотр Moodle.".into());
    }
    let assigns = ws.assignments(&*core.http, cid)?;
    let users = ws.users(&*core.http, cid)?;
    // что сейчас в журнале оценок Moodle: (задание, студент) → (балл, отзыв); число пунктов шкалы задания
    let book = ws
        .call(
            &*core.http,
            "gradereport_user_get_grade_items",
            &[("courseid".into(), cid.to_string())],
        )
        .ok();
    let mut now_grade: std::collections::HashMap<(i64, i64), (Option<f64>, String)> =
        std::collections::HashMap::new();
    let mut scale_n: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
    if let Some(bk) = &book {
        for u in bk.get("usergrades").as_arr() {
            let uid = u.get("userid").f64_or(0.0) as i64;
            for it in u.get("gradeitems").as_arr() {
                if it.get("itemmodule").str_or("") != "assign" {
                    continue;
                }
                // задание: по iteminstance, иначе по названию
                let inst = it.get("iteminstance").f64_or(0.0) as i64;
                let aid = if inst > 0 {
                    inst
                } else {
                    assigns
                        .iter()
                        .find(|a| a.get("name").str_or("") == it.get("itemname").str_or(""))
                        .map(|a| a.get("id").f64_or(0.0) as i64)
                        .unwrap_or(0)
                };
                if aid == 0 {
                    continue;
                }
                now_grade.insert(
                    (aid, uid),
                    (
                        it.get("graderaw").as_f64(),
                        crate::engine::moodle::strip_tags(&it.get("feedback").str_or(""))
                            .trim()
                            .to_string(),
                    ),
                );
                scale_n.insert(aid, it.get("grademax").f64_or(0.0));
            }
        }
    }
    let j = core
        .journal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if book.is_none() {
        return Err(
            "Нет доступа к существующим оценкам в Moodle. Отправка без сверки отключена.".into(),
        );
    }
    // Hash only grading fields and identities. Server-generated URLs/timestamps do not invalidate a preview.
    let keep = |v: &Json, ks: &[&str]| {
        let mut o = Json::obj();
        for k in ks {
            o.set(k, v.get(k).clone())
        }
        o
    };
    let mut asgs = assigns
        .iter()
        .map(|x| keep(x, &["id", "name", "grade", "markingworkflow"]).to_string())
        .collect::<Vec<_>>();
    asgs.sort();
    let mut people = users
        .iter()
        .map(|x| keep(x, &["id", "fullname", "firstname", "lastname", "email"]).to_string())
        .collect::<Vec<_>>();
    people.sort();
    let mut marks = now_grade
        .iter()
        .map(|((aid, uid), (v, fb))| {
            Json::Arr(vec![(*aid).into(), (*uid).into(), (*v).into(), fb.into()]).to_string()
        })
        .collect::<Vec<_>>();
    marks.sort();
    let mut scales = scale_n
        .iter()
        .map(|(aid, v)| format!("{aid}/{v}"))
        .collect::<Vec<_>>();
    scales.sort();
    let local = j
        .entries
        .iter()
        .filter(|e| e.group == group)
        .map(|e| {
            Json::Arr(vec![
                e.student.as_str().into(),
                e.code.as_str().into(),
                e.grade.into(),
                e.comment.as_str().into(),
                e.violation.as_str().into(),
            ])
        })
        .collect::<Vec<_>>();
    let fingerprint = crate::engine::crypto::to_code(&crate::engine::crypto::sha256(
        Json::Arr(vec![
            "moodle".into(),
            core.data_dir.to_string_lossy().as_ref().into(),
            ws.base.as_str().into(),
            ws.token.as_str().into(),
            cid.into(),
            group.as_str().into(),
            asgs.into(),
            people.into(),
            marks.into(),
            scales.into(),
            local.into(),
            j.emails
                .get(&group)
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| Json::Arr(vec![k.into(), v.into()]))
                        .collect::<Vec<_>>()
                })
                .into(),
        ])
        .to_string()
        .as_bytes(),
    ));
    let mut selection = Json::obj();
    for k in [
        "codes",
        "map",
        "only",
        "comments",
        "feedback",
        "feedback_add",
        "release",
        "only_changed",
        "save_comments",
    ] {
        selection.set(k, p.get(k).clone())
    }
    let fp = crate::engine::crypto::to_code(&crate::engine::crypto::sha256(
        Json::Arr(vec![fingerprint.into(), selection])
            .to_string()
            .as_bytes(),
    ));
    let ticket = if !dry {
        crate::engine::canvas::moodle_ticket(fp, p.get("ticket").as_str())?
    } else if p.get("final_preview").bool_or(false) {
        crate::engine::canvas::moodle_ticket(fp, None)?
    } else {
        String::new()
    };
    let mut codes = p.get("codes").str_list();
    if codes.is_empty() {
        codes = j
            .codes_of(&group)
            .into_iter()
            .filter(|c| matches!(j.kind_of(&group, c).as_str(), "work" | "exam"))
            .collect();
    }
    let norm = |s: &str| {
        s.to_lowercase()
            .replace('ё', "е")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let emails = j.emails.get(&group).cloned().unwrap_or_default();
    let find_user = |student: &str| -> Option<&Json> {
        let mail = emails
            .get(student)
            .cloned()
            .unwrap_or_default()
            .to_lowercase();
        let mut candidates = users.iter().filter(|u| {
            if !mail.is_empty() {
                u.get("email").str_or("").to_lowercase() == mail
            } else {
                norm(&u.get("fullname").str_or("")) == norm(student)
                    || norm(&format!(
                        "{} {}",
                        u.get("lastname").str_or(""),
                        u.get("firstname").str_or("")
                    )) == norm(student)
            }
        });
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first)
    };
    // отзыв в Moodle — HTML: абзацы склеиваются без пробелов, поэтому сравнение без пробелов
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let mut plan: Vec<Json> = Vec::new();
    let (mut sent, mut checked, mut failed, mut no_user, mut skipped_same) = (
        0usize,
        0usize,
        Vec::<String>::new(),
        Vec::<String>::new(),
        0usize,
    );
    let mut sent_list: Vec<(i64, i64, f64)> = Vec::new();
    let mut recipients = std::collections::HashSet::new();
    for c in &codes {
        let t = j.topic(&group, c);
        let mname = t
            .moodle
            .split_once(':')
            .map(|(_, x)| x.trim().to_string())
            .unwrap_or_default();
        let label = crate::engine::journal::topic_label(c);
        let manual = p.get("map").get(c).f64_or(0.0) as i64;
        let a = assigns
            .iter()
            .find(|a| manual > 0 && a.get("id").f64_or(0.0) as i64 == manual)
            .or_else(|| {
                if manual != 0 || j.topic_keys_named(&group, label).len() > 1 {
                    return None;
                }
                let mut matches = assigns.iter().filter(|a| {
                    let n = norm(&a.get("name").str_or(""));
                    (!mname.is_empty() && n == norm(&mname))
                        || (!t.title.is_empty() && n == norm(&t.title))
                        || n == norm(label)
                        || crate::engine::text::find_work_code(&a.get("name").str_or(""))
                            .map(|x| x == label)
                            .unwrap_or(false)
                });
                let first = matches.next()?;
                matches.next().is_none().then_some(first)
            });
        let Some(a) = a else {
            plan.push(
                Json::obj()
                    .with("code", c.as_str())
                    .with("code_label", label)
                    .with("subject", t.subject.as_str())
                    .with("semester", t.semester.as_str())
                    .with("assign", Json::Null)
                    .with("n", 0)
                    .with("rows", Json::arr()),
            );
            continue;
        };
        let aid = a.get("id").f64_or(0.0) as i64;
        let max = a.get("grade").f64_or(0.0);
        // шкала (grade < 0): сколько в ней пунктов — из журнала оценок Moodle
        let items = if max < 0.0 {
            scale_n.get(&aid).copied().unwrap_or(0.0).round() as i64
        } else {
            0
        };
        let workflow = a.get("markingworkflow").f64_or(0.0) > 0.0;
        let to_moodle = |g: f64| -> Option<f64> {
            if max > 0.0 {
                Some(if (max - 5.0).abs() < 1e-9 {
                    g
                } else {
                    (g / 5.0 * max * 100.0).round() / 100.0
                })
            } else if items >= 2 {
                // номер пункта шкалы: 4 пункта «2–5», 5 пунктов «1–5», 2 пункта — зачёт
                let k = match items {
                    2 => {
                        if g >= 3.0 {
                            2
                        } else {
                            1
                        }
                    }
                    4 => (g.round() as i64 - 1).clamp(1, 4),
                    5 => (g.round() as i64).clamp(1, 5),
                    n => (1 + ((g - 2.0) / 3.0 * (n - 1) as f64).round() as i64).clamp(1, n),
                };
                Some(k as f64)
            } else {
                None
            }
        };
        let comments = p.get("comments").get(c);
        let picked = p.get("only").get(c);
        let mut rows = Vec::new();
        let entries: Vec<&crate::engine::journal::Entry> = j
            .entries
            .iter()
            .filter(|e| e.group == group && &e.code == c && j.moodle_grade(e).is_some())
            .collect();
        for e in &entries {
            let g = e.grade.unwrap_or(0.0);
            let comment = if comments.get(&e.student).is_null() {
                e.comment.trim().to_string()
            } else {
                comments.get(&e.student).str_or("").trim().to_string()
            };
            let fb_text = [comment.clone(), fb_add.clone()]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let u = find_user(&e.student);
            let val = to_moodle(g);
            let (cur, cur_fb) = u
                .and_then(|u| {
                    now_grade
                        .get(&(aid, u.get("id").f64_or(0.0) as i64))
                        .cloned()
                })
                .unwrap_or((None, String::new()));
            let same = match (cur, val) {
                (Some(x), Some(v)) => {
                    (x - v).abs() < 0.01
                        && (!with_fb || fb_text.is_empty() || squash(&cur_fb) == squash(&fb_text))
                }
                _ => false,
            };
            let status = if u.is_none() {
                "no_user"
            } else if val.is_none() {
                "scale"
            } else if same {
                "same"
            } else if cur.is_some() {
                "change"
            } else {
                "new"
            };
            rows.push(
                Json::obj()
                    .with("student", e.student.as_str())
                    .with("recipient", u.map(|x| x.get("fullname").str_or("")))
                    .with("remote_id", u.map(|x| x.get("id").clone()))
                    .with("grade", g)
                    .with("value", val.map(Json::Num).unwrap_or(Json::Null))
                    .with("moodle_now", cur.map(Json::Num).unwrap_or(Json::Null))
                    .with("moodle_fb", cur_fb.as_str())
                    .with("comment", comment.as_str())
                    .with("violation", e.violation.as_str())
                    .with("status", status),
            );
            if p.get("final_preview").bool_or(false) && picked.str_list().contains(&e.student) {
                let uid = u
                    .and_then(|v| v.get("id").as_f64())
                    .ok_or("Получатель Moodle не найден однозначно.")?
                    as i64;
                if uid <= 0 || val.is_none() || !recipients.insert((aid, uid)) {
                    return Err("Проверьте шкалу и сопоставления: оценку Moodle нельзя отправить дважды одному получателю.".into());
                }
            }
            if dry {
                continue;
            }
            if !picked.is_null() && !picked.str_list().contains(&e.student) {
                continue;
            }
            let Some(u) = u else {
                if !no_user.contains(&e.student) {
                    no_user.push(e.student.clone());
                }
                continue;
            };
            let Some(v) = val else { continue };
            if same && only_changed {
                skipped_same += 1;
                continue;
            }
            let uid = u.get("id").f64_or(0.0) as i64;
            let fb = if with_fb && !fb_text.is_empty() {
                Some(fb_text.as_str())
            } else {
                None
            };
            match ws.save_grade(
                &*core.http,
                aid,
                uid,
                v,
                fb,
                if workflow && release { "released" } else { "" },
            ) {
                Ok(()) => {
                    sent += 1;
                    sent_list.push((aid, uid, v));
                }
                Err(er) => failed.push(format!("{} ({}): {}", e.student, c, er)),
            }
        }
        let scale_note = if max < 0.0 && items < 2 {
            "оценивается шкалой Moodle, а сколько в ней пунктов, прочитать не удалось — поставьте в задании «Тип: Балл» или дайте ключу право на журнал оценок"
        } else if max < 0.0 {
            "шкала Moodle"
        } else {
            ""
        };
        plan.push(
            Json::obj()
                .with("code", c.as_str())
                .with("code_label", label)
                .with("subject", t.subject.as_str())
                .with("semester", t.semester.as_str())
                .with("assign", a.get("name").str_or("").as_str())
                .with("assign_id", aid)
                .with("n", entries.len())
                .with("max", max)
                .with("scale_items", items)
                .with("scale", max < 0.0 && items < 2)
                .with("scale_note", scale_note)
                .with("workflow", workflow)
                .with("rows", Json::Arr(rows)),
        );
    }
    // правленные в окне отзывы — обратно в журнал (по просьбе)
    let mut comments_saved = 0usize;
    if !dry && p.get("save_comments").bool_or(false) {
        let mut jm = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        for c in &codes {
            let cm = p.get("comments").get(c);
            for e in jm
                .entries
                .iter_mut()
                .filter(|e| e.group == group && &e.code == c)
            {
                if let Some(t) = cm.get(&e.student).as_str() {
                    if t.trim() != e.comment.trim() {
                        e.comment = t.trim().to_string();
                        e.flag = crate::engine::journal::comment_flags(&e.comment);
                        comments_saved += 1;
                    }
                }
            }
        }
        if comments_saved > 0 {
            jm.save()?;
        }
    }
    // проверка: перечитать журнал оценок Moodle и сверить отправленное
    let mut not_landed: Vec<String> = Vec::new();
    if !dry && !sent_list.is_empty() {
        if let Ok(bk) = ws.call(
            &*core.http,
            "gradereport_user_get_grade_items",
            &[("courseid".into(), cid.to_string())],
        ) {
            for (aid, uid, v) in &sent_list {
                let got = bk
                    .get("usergrades")
                    .as_arr()
                    .iter()
                    .find(|u| u.get("userid").f64_or(0.0) as i64 == *uid)
                    .and_then(|u| {
                        u.get("gradeitems")
                            .as_arr()
                            .iter()
                            .find(|it| {
                                it.get("itemmodule").str_or("") == "assign" && {
                                    let inst = it.get("iteminstance").f64_or(0.0) as i64;
                                    inst == *aid
                                        || (inst == 0
                                            && assigns.iter().any(|a| {
                                                a.get("id").f64_or(0.0) as i64 == *aid
                                                    && a.get("name").str_or("")
                                                        == it.get("itemname").str_or("")
                                            }))
                                }
                            })
                            .and_then(|it| it.get("graderaw").as_f64())
                    });
                match got {
                    Some(x) if (x - v).abs() < 0.01 => checked += 1,
                    _ => {
                        let who = users
                            .iter()
                            .find(|u| u.get("id").f64_or(0.0) as i64 == *uid)
                            .map(|u| u.get("fullname").str_or(""))
                            .unwrap_or_default();
                        not_landed.push(who);
                    }
                }
            }
        }
    }
    if !dry {
        core.log(&format!(
            "Moodle: отправлено оценок {}, подтверждено {}, ошибок {}",
            sent,
            checked,
            failed.len()
        ));
    }
    Ok(Json::obj()
        .with("plan", Json::Arr(plan))
        .with("ticket", ticket)
        .with("sent", sent)
        .with("checked", checked)
        .with("not_landed", not_landed)
        .with("same", skipped_same)
        .with("comments_saved", comments_saved)
        .with("failed", failed)
        .with("no_user", no_user)
        .with("book", book.is_some())
        .with(
            "assignments",
            Json::Arr(
                assigns
                    .iter()
                    .map(|a| {
                        Json::obj()
                            .with("id", a.get("id").f64_or(0.0))
                            .with("name", a.get("name").str_or("").as_str())
                    })
                    .collect(),
            ),
        ))
}

/// Настроенное подключение к Moodle: (клиент веб-служб, id пользователя).
fn moodle_ws_of(core: &Arc<Core>) -> Result<(crate::engine::moodle_ws::Ws, i64), String> {
    let c = core.settings().get("moodle_ws").clone();
    let ws =
        crate::engine::moodle_ws::Ws::new(&c.get("url").str_or(""), &c.get("token").str_or(""));
    if ws.token.is_empty() {
        return Err("Moodle не подключён: Настройки → «Moodle напрямую»".into());
    }
    Ok((ws, c.get("userid").f64_or(0.0) as i64))
}
