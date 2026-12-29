//! Обработчики после общих проверок прав и состояния приложения.
use super::*;

pub(super) fn journal_retry(core: &Arc<Core>) -> Result<Json, String> {
    if crate::engine::vault::is_locked_in(&core.data_dir) {
        return Err("Сначала откройте хранилище".into());
    }
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if j.read_error.is_some() {
            if !j.path.is_file() {
                return Err(
                    "Не удалось открыть журнал: файл недоступен. Восстановите резервную копию."
                        .into(),
                );
            }
            #[cfg(not(feature = "checking-only"))]
            crate::engine::journal_store::startup_check(&core.data_dir)?;
            *j = crate::engine::journal::Journal::try_load(&core.data_dir)?;
        } else if j.save_error.is_some() {
            j.save()?;
        }
    }
    Ok(core.state_json())
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn journal_add(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // only_group / only_set — записать только выбранную в ведомости группу и задание
    let choices = matches!(p.get("choices"), Json::Obj(_)).then(|| p.get("choices"));
    let (n, skipped, conflict, periods) = core.journal_add_resolved(
        &p.get("only_group").str_or(""),
        &p.get("only_set").str_or(""),
        None,
        choices,
    )?;
    if let Some(info) = conflict {
        return Ok(Json::obj().with("conflict", info).with("added", 0));
    }
    Ok(journal_view(core, &p)
        .with("added", n)
        .with("recorded_semesters", periods)
        .with("skipped_review", skipped))
}

pub(super) fn journal_roster(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let group = p.get("group").str_or("").trim().to_string();
    if group.is_empty() {
        return Err("Укажите группу".into());
    }
    let names: Vec<String> = p
        .get("names")
        .str_list()
        .into_iter()
        .map(|n| {
            // «1. Лесовиков Иван» → «Лесовиков Иван»
            n.trim()
                .trim_start_matches(|c: char| {
                    c.is_ascii_digit() || c == '.' || c == ')' || c == ' ' || c == '\t'
                })
                .trim()
                .to_string()
        })
        .filter(|n| !n.is_empty())
        .collect();
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if names.is_empty() {
            // пустой список: убираем студентов, но не саму группу (новая группа без списка тоже остаётся)
            j.rosters.remove(&group);
            j.assigned.remove(&group);
            j.teams.remove(&group);
        } else {
            j.rosters.insert(group.clone(), names);
        }
        j.ensure_group(&group);
        if let Some(v) = p.get("variant_is_number").as_bool() {
            j.variant_is_number = v;
        }
        // варианты и пары студентов: {ФИО: вариант}, {ФИО: номер пары}
        let names = j.rosters.get(&group).cloned().unwrap_or_default();
        for key in ["variants", "teams"] {
            if p.get(key).is_null() {
                continue;
            }
            let map: std::collections::BTreeMap<String, String> = p
                .get(key)
                .as_obj()
                .iter()
                .map(|(k, v)| {
                    (
                        k.trim().to_string(),
                        v.as_str()
                            .map(|x| x.to_string())
                            .or_else(|| v.as_f64().map(|n| format!("{}", n as i64)))
                            .unwrap_or_default()
                            .trim()
                            .to_string(),
                    )
                })
                .filter(|(k, v)| !v.is_empty() && names.contains(k))
                .collect();
            let target = if key == "variants" {
                &mut j.assigned
            } else {
                &mut j.teams
            };
            if map.is_empty() {
                target.remove(&group);
            } else {
                target.insert(group.clone(), map);
            }
        }
        j.save()?;
    }
    #[cfg(not(feature = "journal-only"))]
    core.refinalize_all();
    Ok(journal_view(core, &p))
}

pub(super) fn journal_variants(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let group = p.get("group").str_or("").trim().to_string();
    if group.is_empty() {
        return Err("Укажите группу".into());
    }
    let merge = p.get("merge").bool_or(true);
    let n = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let roster = j.rosters.get(&group).cloned().unwrap_or_default();
        if roster.is_empty() {
            return Err("Сначала загрузите список группы — «Список и варианты»".into());
        }
        let mut cur = if merge {
            j.assigned.get(&group).cloned().unwrap_or_default()
        } else {
            Default::default()
        };
        let mut n = 0;
        for (k, v) in p.get("variants").as_obj() {
            let name = k.trim().to_string();
            if !roster.contains(&name) {
                continue;
            }
            let val = v
                .as_str()
                .map(|x| x.trim().to_string())
                .or_else(|| v.as_f64().map(|x| format!("{}", x as i64)))
                .unwrap_or_default();
            if val.is_empty() {
                cur.remove(&name);
            } else {
                cur.insert(name, val);
            }
            n += 1;
        }
        if cur.is_empty() {
            j.assigned.remove(&group);
        } else {
            j.assigned.insert(group.clone(), cur);
        }
        j.save()?;
        n
    };
    #[cfg(not(feature = "journal-only"))]
    core.refinalize_all();
    let mut v = journal_view(core, &p);
    v.set("changed", n);
    Ok(v)
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_student(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // убрать студента из группы (список, варианты, пары, оценки) или переименовать / объединить
    let group = p.get("group").str_or("");
    let student = p.get("student").str_or("");
    if student.is_empty() {
        return Err("Не указан студент".into());
    }
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        match p.get("action").str_or("").as_str() {
            "delete" => {
                j.delete_student(&group, &student);
            }
            "rename" => {
                let to = p.get("to").str_or("").trim().to_string();
                if to.is_empty() {
                    return Err("Укажите новое ФИО".into());
                }
                if let Some(ids) = j.record_books.get(&group) {
                    if let (Some(a), Some(b)) = (ids.get(&student), ids.get(&to)) {
                        if a != b {
                            return Err(
                                "Номера зачёток различаются. Слияние студентов запрещено.".into()
                            );
                        }
                    }
                }
                j.rename_student(&group, &student, &to);
            }
            "aliases" => {
                // другие ФИО: прежняя фамилия, латиница, как записан в Moodle
                let list = p.get("aliases").str_list();
                let roster = j.rosters.get(&group).cloned().unwrap_or_default();
                for a in &list {
                    if let Some(other) = roster.iter().find(|r| {
                        *r != &student
                            && (crate::engine::journal::norm_person(r)
                                == crate::engine::journal::norm_person(a)
                                || j.aliases_of(&group, r).iter().any(|x| {
                                    crate::engine::journal::norm_person(x)
                                        == crate::engine::journal::norm_person(a)
                                }))
                    }) {
                        return Err(format!("«{}» — это уже {}", a, other));
                    }
                }
                j.set_aliases(&group, &student, &list);
            }
            _ => return Err("Неизвестное действие".into()),
        }
        j.save()?;
    }
    #[cfg(not(feature = "journal-only"))]
    core.compute_plagiarism();
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_set(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // ручная правка ячейки: grade = null — удалить
    let (group, student, code) = (
        p.get("group").str_or(""),
        p.get("student").str_or(""),
        p.get("code").str_or(""),
    );
    {
        let mut live = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let mut j = live.clone();
        // замечания из комментария к оценке — в банк (что было до правки — не считается)
        let new_c = p.get("comment").str_or("");
        if !new_c.trim().is_empty() {
            let old_c = j
                .entries
                .iter()
                .find(|e| e.group == group && e.student == student && e.code == code)
                .map(|e| e.comment.clone())
                .unwrap_or_default();
            crate::engine::lessons::remarks_learn(&core.data_dir, &code, &new_c, &old_c, &student);
        }
        let custom = j.kind_of(&group, &code) == "custom";
        // нарушение: как выбрано в окне, иначе — прежнее у этой оценки
        let violation = match p.get("violation").as_str() {
            Some(v) if v == "none" => String::new(),
            Some(v) => v.to_string(),
            None => j
                .entries
                .iter()
                .find(|e| e.group == group && e.student == student && e.code == code)
                .map(|e| e.violation.clone())
                .unwrap_or_default(),
        };
        let learning = j
            .entries
            .iter()
            .find(|e| e.group == group && e.student == student && e.code == code)
            .map(|e| e.learning.clone())
            .unwrap_or_default();
        let origin = j
            .entries
            .iter()
            .find(|e| e.group == group && e.student == student && e.code == code)
            .and_then(|e| e.origin.clone());
        match p.get("grade").as_f64() {
            Some(g) => j.upsert(Entry {
                learning,
                origin,
                // как вписал преподаватель, до сотых (2,6 из Moodle не превращается в 2,5)
                grade: Some(if custom {
                    g
                } else {
                    (g.clamp(0.0, 5.0) * 100.0).round() / 100.0
                }),
                group,
                student,
                code,
                violation: if custom { String::new() } else { violation },
                date: crate::engine::core::now_s(),
                file: "вручную".into(),
                variant: String::new(),
                flag: crate::engine::journal::comment_flags(&p.get("comment").str_or("")),
                comment: p.get("comment").str_or(""),
                style: Vec::new(),
            }),
            None => j
                .entries
                .retain(|e| !(e.group == group && e.student == student && e.code == code)),
        }
        j.save()?;
        *live = j;
    }
    Ok(journal_view(core, &p))
}

// Для нового ручного выбора номера берём дату конкретного столбца, а не
// сегодняшнюю. При чтении и сохранении неизменённого старого значения этот
// путь не вызывается: ключи профиля, включая пользовательские, остаются теми же.
#[cfg(not(feature = "checking-only"))]
fn selected_topic_term(
    j: &crate::engine::journal::Journal,
    group: &str,
    code: &str,
    t: &crate::engine::journal::Topic,
    value: &str,
    tz: i64,
) -> String {
    if !matches!(value, "1 семестр" | "2 семестр") {
        return value.to_owned();
    }
    use crate::engine::journal::numbered_period;
    let n = value.as_bytes()[0] - b'0';
    let previous = j.topic(group, code);
    let known = numbered_period(&previous.semester).filter(|(_, y)| !y.is_empty());
    for date in [&t.issued, &t.deadline] {
        let dated = j.dated_numbered_term(group, value, date);
        if dated != value {
            // Отредактированная тема не теряет исходное написание того же периода.
            return if known.is_some() && numbered_period(&dated) == known {
                previous.semester
            } else {
                dated
            };
        }
    }
    // У старого столбца без даты его точная метка надёжнее времени поздней ручной оценки.
    if let Some((old_n, year)) = known {
        return if n == old_n {
            previous.semester
        } else {
            format!("{value} {}/{}", &year[..4], &year[7..])
        };
    }
    let (first_grade, _) = j.topic_dates(group, code, t, tz);
    j.dated_numbered_term(group, value, &first_grade)
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_topic(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // тема журнала: задать вид/предмет/семестр/даты, переименовать, удалить целиком
    let group = p.get("group").str_or("");
    let code = p.get("code").str_or("").trim().to_string();
    if code.is_empty() {
        return Err("Не указана тема".into());
    }
    let groups: Vec<String> = {
        let mut g = p.get("groups").str_list();
        if g.is_empty() {
            g.push(group.clone());
        }
        g
    };
    let mut n = 0;
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        use crate::engine::journal::{topic_label, Topic};
        let action = p.get("action").str_or("set");
        let to = p.get("to").str_or("").trim().to_owned();
        let create = p.get("create_only").bool_or(false);
        let upsert = action == "set" && p.get("by_scope").bool_or(false);
        let label = match action.as_str() {
            "rename" => to.as_str(),
            "set" if create => code.as_str(),
            "set" => {
                if to.is_empty() {
                    topic_label(&code)
                } else {
                    to.as_str()
                }
            }
            _ => topic_label(&code),
        };
        if label.is_empty() || topic_label(label) != label {
            return Err("Укажите допустимый шифр темы".into());
        }
        let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
        // Сначала проверяем всю операцию: перенос темы меняет только её собственные оценки.
        let mut plan = Vec::new();
        for g in &groups {
            let mut draft = Topic::from_json(p.get("topic"));
            if p.get("numbered_by_date").bool_or(false) {
                draft.semester = selected_topic_term(
                    &j,
                    g,
                    if create || upsert { "" } else { &code },
                    &draft,
                    &draft.semester,
                    tz,
                );
            }
            let scoped = if upsert {
                let term = j.topic_term(g, &draft, &draft.issued);
                Some(
                    j.topic_key_in(g, label, &draft.subject, &term, "")
                        .unwrap_or_else(|| j.fresh_topic_key(g, label, &draft.subject, &term)),
                )
            } else {
                None
            };
            let prior = scoped.as_deref().unwrap_or(&code);
            let old = if create {
                Topic::default()
            } else {
                j.topic(g, prior)
            };
            let mut t = if action == "set" { draft } else { old.clone() };
            if action == "set" {
                if t.moodle.is_empty() {
                    t.moodle = old.moodle.clone();
                }
                if t.mscale.is_empty() {
                    t.mscale = old.mscale.clone();
                }
                if p.get("topic").get("short").is_null() {
                    t.short = old.short.clone();
                }
                if p.get("topic").get("section").is_null() {
                    t.section = old.section.clone();
                }
                if p.get("topic").get("no_two").is_null() {
                    t.no_two = old.no_two;
                }
                if p.get("topic").get("no_debt").is_null() {
                    t.no_debt = old.no_debt;
                }
            }
            let lookup = if create { "" } else { &code };
            let term = j.topic_dates(g, lookup, &t, tz).1;
            let old_term = j.topic_dates(g, &code, &old, tz).1;
            let label_changed = label != topic_label(&code);
            let changes_scope = t.subject != old.subject || term != old_term;
            let mut key = prior.to_owned();
            let named = j.topic_keys_named(g, label);
            if action == "rename" && label_changed && !named.is_empty() {
                // Старый API переименования без новой области не создаёт
                // одноимённый столбец. Объединение только по подтверждению.
                let merge = p.get("merge_existing").bool_or(false);
                let exact = j.topic_key_in(g, label, &t.subject, &term, lookup);
                match (merge, exact, named.as_slice()) {
                    (true, Some(target), _) => key = target,
                    (true, None, [target]) => key = target.clone(),
                    _ => return Err(format!("В группе «{g}» уже есть тема «{label}». Выберите предмет и семестр или подтвердите объединение.")),
                }
            } else if !upsert
                && matches!(action.as_str(), "rename" | "set")
                && (create || label_changed || changes_scope)
            {
                if j.topic_key_in(g, label, &t.subject, &term, lookup)
                    .is_some()
                    || (create && t.subject.is_empty() && term.is_empty() && !named.is_empty())
                {
                    return Err(format!("В группе «{g}» уже есть тема «{label}». Укажите другой предмет или семестр."));
                }
                if create || label_changed {
                    key = j.fresh_topic_key(g, label, &t.subject, &term);
                }
            }
            plan.push((g, key, t));
        }
        for (g, key, t) in plan {
            match action.as_str() {
                "set" => {
                    j.ensure_group(g);
                    if !create && !upsert && key != code {
                        j.rename_topic(g, &code, &key);
                    }
                    j.set_topic(g, &key, t);
                    // Тема без даты и без оценок всё равно должна остаться столбцом.
                    if j.topic(g, &key).is_empty()
                        && !j.entries.iter().any(|e| &e.group == g && e.code == key)
                    {
                        j.set_topic(
                            g,
                            &key,
                            Topic {
                                kind: crate::engine::journal::auto_kind(label, "").into(),
                                ..Default::default()
                            },
                        );
                    }
                }
                "delete" => n += j.delete_topic(g, &code),
                "forget" => j.set_topic(g, &code, Topic::default()),
                "rename" => j.rename_topic(g, &code, &key),
                _ => return Err("Неизвестное действие".into()),
            }
        }
        j.save()?;
    }
    Ok(journal_view(core, &p).with("removed", n))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_fill(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // «2» всем, у кого нет оценки по обычной теме.
    let group = p.get("group").str_or("");
    let grade = p.get("grade").f64_or(2.0);
    let st = core.settings();
    let n = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let effective =
            crate::engine::attestation::effective_rules(st.get("attestation_rules"), &j, &group);
        let rules = &effective;
        let all = j.codes_of(&group);
        let mut codes = p.get("codes").str_list();
        if !rules.as_obj().is_empty() {
            let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
            let candidates: Vec<_> = all
                .iter()
                .filter_map(|c| {
                    let t = j.topic(&group, c);
                    let kind = j.kind_of(&group, c);
                    if !matches!(kind.as_str(), "test" | "exam") || rules.get(&t.subject).is_null()
                    {
                        return None;
                    }
                    let (_, semester) = journal_topic_dates(&j, &group, c, &t, tz);
                    Some(
                        Json::obj()
                            .with("code", c.as_str())
                            .with("code_label", crate::engine::journal::topic_label(c))
                            .with("kind", kind)
                            .with("subject", t.subject)
                            .with("semester", semester),
                    )
                })
                .collect();
            let finals = crate::engine::attestation::final_codes(&candidates, rules);
            if codes.is_empty() {
                codes.extend(all.into_iter().filter(|c| !finals.contains(c)));
            } else {
                codes.retain(|c| !finals.contains(c));
            }
        } else if codes.is_empty() {
            codes = all;
        }
        let n = j.fill_missing(&group, &codes, grade, crate::engine::core::now_s());
        j.save()?;
        n
    };
    Ok(journal_view(core, &p).with("filled", n))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_assign_subject(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    use crate::engine::journal::topic_label;
    use std::collections::{BTreeMap, BTreeSet};
    let group = p.get("group").str_or("");
    let subject = p.get("subject").as_str().unwrap_or("").trim();
    if group.trim().is_empty() || subject.is_empty() || subject.chars().any(char::is_control) {
        return Err("Выберите группу и укажите название предмета.".into());
    }
    let Json::Arr(items) = p.get("codes") else {
        return Err("Отметьте столбцы без предмета.".into());
    };
    let selected: BTreeSet<&str> = items.iter().filter_map(Json::as_str).collect();
    if selected.is_empty() || selected.len() != items.len() || selected.contains("") {
        return Err("Некорректный выбор столбцов. Откройте список заново.".into());
    }
    let n_entries;
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        j.ensure_readable()?;
        let group_codes: BTreeSet<_> = j.codes_of(&group).into_iter().collect();
        for &code in &selected {
            if !group_codes.contains(code)
                || !j.topic(&group, code).subject.trim().is_empty()
                || j.kind_of(&group, code) == "custom"
            {
                return Err(format!("Столбец «{}» изменился или уже привязан. Откройте выбор заново; ничего не перенесено.",topic_label(code)));
            }
        }
        // Compare prospective scopes, including collisions between selected columns.
        // Keep physical keys, entries (including origin/raw score) and calendars unchanged.
        let mut scopes = BTreeMap::new();
        let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
        for code in &group_codes {
            let t = j.topic(&group, code);
            let moving = selected.contains(code.as_str());
            if !moving && t.subject != subject {
                continue;
            }
            let term = j.topic_dates(&group, code, &t, tz).1;
            let label = topic_label(code);
            if let Some(other_moving) = scopes.insert((label, term.clone()), moving) {
                if moving || other_moving {
                    return Err(format!("В предмете «{subject}» совпадает тема «{label}» (семестр: {}). Ничего не перенесено. Снимите отметку с этой темы или измените её название.", if term.is_empty() {"не указан"} else {&term}));
                }
            }
        }
        n_entries = j
            .entries
            .iter()
            .filter(|e| e.group == group && selected.contains(e.code.as_str()))
            .count();
        let mut next = j.clone();
        for &code in &selected {
            let mut t = next.topic(&group, code);
            t.subject = subject.to_owned();
            next.set_topic(&group, code, t);
        }
        next.save()?;
        *j = next;
    }
    Ok(journal_view(core, p)
        .with("assigned_columns", selected.len())
        .with("assigned_entries", n_entries))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_group_subjects(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let group = p.get("group").str_or("");
    let Json::Arr(items) = p.get("subjects") else {
        return Err("Ожидается список предметов группы".into());
    };
    let st = core.settings();
    let workspace_group = core
        .ws
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .works
        .iter()
        .any(|w| w.group == group);
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if group.trim().is_empty()
            || !(j.has_group(&group) || j.topics.contains_key(&group) || workspace_group)
        {
            return Err("Группа не найдена. Обновите журнал.".into());
        }
        let current = j.assigned_subjects.get(&group).cloned().unwrap_or_default();
        if !p.get("previous_subjects").is_null()
            && Json::from(current) != *p.get("previous_subjects")
        {
            return Err("Предметы группы изменились. Откройте список заново.".into());
        }
        let catalog = journal_subject_catalog(&j, &st);
        let mut selected = Vec::new();
        for item in items {
            let subject = item.str_or("");
            if subject.trim().is_empty() || !catalog.contains(&subject) {
                return Err("Предмет не найден в справочнике. Обновите журнал.".into());
            }
            if !selected.contains(&subject) {
                selected.push(subject);
            }
        }
        if selected.is_empty() {
            j.assigned_subjects.remove(&group);
        } else {
            j.ensure_group(&group);
            j.assigned_subjects.insert(group, selected);
        }
        j.save()?;
    }
    Ok(journal_view(core, p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_averages(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // свои средние группы: [{name, codes}]
    let group = p.get("group").str_or("");
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let list: Vec<(String, Vec<String>)> = p
            .get("averages")
            .as_arr()
            .iter()
            .map(|a| {
                (
                    a.get("name").str_or("").trim().to_string(),
                    a.get("codes").str_list(),
                )
            })
            .filter(|(n, c)| !n.is_empty() && !c.is_empty())
            .collect();
        if list.is_empty() {
            j.averages.remove(&group);
        } else {
            j.averages.insert(group, list);
        }
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_calendar(core: &Arc<Core>) -> Result<Json, String> {
    // все темы всех групп с датами — для календаря
    let j = core
        .journal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut items = Json::arr();
    for (g, m) in &j.topics {
        for (c, t) in m {
            let kind = j.kind_of(g, c);
            items.push(
                t.to_json()
                    .with("group", g.as_str())
                    .with("code", c.as_str())
                    .with("code_label", crate::engine::journal::topic_label(c))
                    .with("kind", kind.as_str())
                    .with("graded", j.graded_count(g, c, &kind)),
            );
        }
    }
    // оценённые темы без календаря — тоже, с датой первой оценки
    let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    for e in &j.entries {
        if j.topics
            .get(&e.group)
            .map(|m| m.contains_key(&e.code))
            .unwrap_or(false)
            || !seen.insert((e.group.clone(), e.code.clone()))
        {
            continue;
        }
        let first = j
            .entries
            .iter()
            .filter(|x| x.group == e.group && x.code == e.code && x.date > 0)
            .map(|x| x.date)
            .min()
            .unwrap_or(0);
        let kind = j.kind_of(&e.group, &e.code);
        items.push(
            Json::obj()
                .with("group", e.group.as_str())
                .with("code", e.code.as_str())
                .with("code_label", crate::engine::journal::topic_label(&e.code))
                .with("kind", kind.as_str())
                .with(
                    "issued",
                    if first > 0 {
                        crate::engine::core::ymd(first as i64 + tz)
                    } else {
                        String::new()
                    },
                )
                .with("deadline", "")
                .with("title", "")
                .with("subject", "")
                .with("note", "")
                .with("auto", true)
                .with("graded", j.graded_count(&e.group, &e.code, &kind)),
        );
    }
    Ok(Json::obj().with("items", items))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_debtors(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // кто что должен: по группам, для куратора
    let path = p.get("path").str_or("");
    let only = p.get("group").str_or("");
    let twos = p.get("twos").bool_or(true);
    let skip_twos = p.get("exclude_submitted_twos").bool_or(false);
    let v = journal_view(core, p);
    let mut rows_all: Vec<(String, String, Vec<String>, Vec<String>)> = Vec::new(); // группа, ФИО, долги, «2»
    for g in v.get("groups").as_arr() {
        let gname = g.get("name").str_or("");
        if !only.is_empty() && gname != only {
            continue;
        }
        let topics: Vec<&Json> = g
            .get("topics")
            .as_arr()
            .iter()
            .filter(|t| {
                t.get("kind").str_or("") != "custom" && !t.get("attestation_final").bool_or(false)
            })
            .collect();
        for s in g.get("students").as_arr() {
            if !s.get("in_roster").bool_or(true) {
                continue;
            }
            let mut debts = Vec::new();
            let mut low = Vec::new();
            for t in &topics {
                let code = t.get("code").str_or("");
                let label = {
                    let sh = t.get("short").str_or("");
                    if sh.is_empty() {
                        t.get("code_label").str_or(&code)
                    } else {
                        sh
                    }
                };
                let c = s.get("cells").get(&code);
                if c.get("viol_debt").bool_or(false) {
                    // ИИ или списывание — долг по настройке журнала
                    debts.push(format!(
                        "{} ({})",
                        label,
                        match c.get("violation").str_or("").as_str() {
                            "ai" => "ИИ",
                            "plagiarism" => "списано",
                            _ => "ИИ или списано",
                        }
                    ));
                    continue;
                }
                if c.get("rule_debt").bool_or(false) {
                    // своё правило по комментарию («не та работа»)
                    let why: Vec<String> = c
                        .get("rules")
                        .as_arr()
                        .iter()
                        .map(|x| x.str_or(""))
                        .collect();
                    debts.push(format!("{} («{}»)", label, why.join("», «")));
                    continue;
                }
                // Не путать оценённую работу с условной «2»: массовая команда
                // fill_missing уже в старых журналах сохраняла точный источник «не сдано».
                let synthetic = c.get("missing_two").bool_or(false)
                    || c.get("file").as_str() == Some("не сдано");
                let raw = c.get("raw").as_f64();
                if c.get("returned_debt").bool_or(false)
                    || (!t.get("no_debt").bool_or(false) && synthetic)
                    || (t.get("due").bool_or(false)
                        && c.get("grade").is_null()
                        && !c.get("stale_grade").bool_or(false))
                {
                    debts.push(label);
                } else if let Some(x) = c.get("grade").as_f64() {
                    // Ноль за обычный тест по настройке может выглядеть как «2»;
                    // показываем его действительный балл, а не убираем из отчёта.
                    let score = if raw == Some(0.0) { 0.0 } else { x };
                    if !synthetic && twos && score < 2.5 && !(skip_twos && score == 2.0) {
                        low.push(format!(
                            "{} («{}»)",
                            label,
                            crate::engine::core::fmt_grade(score)
                        ));
                    }
                }
            }
            if !debts.is_empty() || !low.is_empty() {
                rows_all.push((gname.clone(), s.get("name").str_or(""), debts, low));
            }
        }
    }
    let title = if only.is_empty() {
        "Задолженности студентов".to_string()
    } else {
        format!("Задолженности студентов — {}", only)
    };
    // Состав колонок задаёт выбор преподавателя, а не случайный набор оценок в группе.
    let show_low = twos && !skip_twos;
    let mut heads: Vec<String> = vec![
        "№".into(),
        "Группа".into(),
        "Студент".into(),
        if skip_twos {
            "Задолженности"
        } else {
            "Не сдано"
        }
        .into(),
    ];
    if show_low {
        heads.push("Балл ниже 2,5 (пересдать)".into());
    }
    heads.push("Всего".into());
    let rows: Vec<Vec<String>> = rows_all
        .iter()
        .enumerate()
        .map(|(i, (g, n, d, l))| {
            let mut reasons = d.join(", ");
            if !show_low && !l.is_empty() {
                // «Не учитывать 2» не отменяет пересдачу за 0 или дробный балл.
                if !reasons.is_empty() {
                    reasons.push_str("; ");
                }
                reasons.push_str("Пересдать: ");
                reasons.push_str(&l.join(", "));
            }
            let mut r = vec![(i + 1).to_string(), g.clone(), n.clone(), reasons];
            if show_low {
                r.push(l.join(", "));
            }
            r.push((d.len() + l.len()).to_string());
            r
        })
        .collect();
    if p.get("preview").bool_or(false) {
        return Ok(Json::obj()
            .with("students", rows.len())
            .with("heads", heads)
            .with(
                "rows",
                Json::Arr(rows.into_iter().map(Json::from).collect()),
            ));
    }
    let filt = [
        p.get("f_semester").str_or(""),
        p.get("f_subject").str_or(""),
    ]
    .iter()
    .filter(|x| !x.is_empty())
    .cloned()
    .collect::<Vec<_>>()
    .join(", ");
    let sub = format!("Сформировано {}{}. Долги: возвраты и обязательные работы, не сданные после срока или первых оценок в группе. Нарушения и комментарии учитываются по правилам журнала и предмета.{}",
        crate::engine::report::today_str(), if filt.is_empty() { String::new() } else { format!(" ({})", filt) },
        if skip_twos { " Сданные на «2» не включены, если нет другого основания для долга." } else { "" });
    let bytes = if path.to_lowercase().ends_with(".xlsx") {
        let widths: Vec<u32> = heads
            .iter()
            .map(|h| match h.as_str() {
                "№" => 5,
                "Группа" => 12,
                "Студент" => 30,
                "Всего" => 8,
                "Задолженности" => 80,
                _ => 40,
            })
            .collect();
        let fills: Vec<Vec<String>> = rows
            .iter()
            .map(|r| r.iter().map(|_| String::new()).collect())
            .collect();
        crate::engine::report::xlsx_table_ex(
            "Долги",
            &format!("{}  ({})", title, sub),
            &heads,
            &rows,
            &widths,
            &fills,
            3,
        )
    } else {
        let widths: Vec<u32> = heads
            .iter()
            .map(|h| match h.as_str() {
                "№" => 500,
                "Группа" => 1200,
                "Студент" => 3000,
                "Всего" => 800,
                "Задолженности" => 8400,
                _ => 4200,
            })
            .collect();
        let trows: Vec<Vec<(String, String)>> = rows
            .iter()
            .map(|r| r.iter().map(|x| (x.clone(), String::new())).collect())
            .collect();
        let mut blocks = vec![Block::Title(title.clone()), Block::Sub(sub)];
        if rows.is_empty() {
            blocks.push(Block::Para("Задолженностей нет.".into()));
        } else {
            blocks.push(Block::Table {
                heads: heads.clone(),
                widths,
                rows: trows,
            });
        }
        crate::engine::report::docx_blocks(&title, &blocks, true)
    };
    write_journal_export(core, &path, &bytes)?;
    Ok(Json::obj()
        .with("path", path)
        .with("students", rows_all.len()))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_student_report(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // всё о студенте на одной странице: оценки по темам, средние, долги, пропуски, нарушения
    let path = p.get("path").str_or("");
    let group = p.get("group").str_or("");
    let student = p.get("student").str_or("");
    let v = journal_view(core, p);
    let g = v
        .get("groups")
        .as_arr()
        .iter()
        .find(|g| g.get("name").str_or("") == group)
        .cloned()
        .ok_or("Группа не найдена")?;
    let s = g
        .get("students")
        .as_arr()
        .iter()
        .find(|s| s.get("name").str_or("") == student)
        .cloned()
        .ok_or("Студент не найден")?;
    let num = |x: &Json| {
        x.as_f64()
            .map(crate::engine::core::fmt_grade)
            .unwrap_or_else(|| "—".into())
    };
    let mut blocks = vec![
        Block::Title(student.clone()),
        Block::Sub(format!(
            "Группа {}. Сформировано {}.",
            group,
            crate::engine::report::today_str()
        )),
    ];
    let mut avgs = vec![format!("Средний балл: {}", num(s.get("avg")))];
    if g.get("has_works").bool_or(false) && g.get("has_tests").bool_or(false) {
        avgs.push(format!("по работам: {}", num(s.get("avg_works"))));
        avgs.push(format!("по тестам: {}", num(s.get("avg_tests"))));
    }
    for (name, val) in s.get("avg_own").as_obj() {
        avgs.push(format!("{}: {}", name, num(val)));
    }
    blocks.push(Block::Bold(avgs.join(" • ")));
    let mut rows: Vec<Vec<(String, String)>> = Vec::new();
    let mut debts: Vec<String> = Vec::new();
    for t in g.get("topics").as_arr() {
        let code = t.get("code").str_or("");
        let kind = t.get("kind").str_or("");
        let c = s.get("cells").get(&code);
        let grade = c.get("grade").as_f64();
        if grade.is_none() && (t.get("due").bool_or(false) || c.get("returned_debt").bool_or(false))
        {
            debts.push(code.clone());
        }
        let gtxt = match grade {
            Some(x) if kind == "custom" => format!("{}{}", crate::engine::core::fmt_grade(x), {
                let u = t.get("unit").str_or("");
                if u.is_empty() {
                    String::new()
                } else {
                    format!(" {}", u)
                }
            }),
            Some(x) => crate::engine::core::fmt_grade(x),
            None if t.get("due").bool_or(false) && !c.get("returned").bool_or(false) => {
                "не сдано".into()
            }
            None => "—".into(),
        };
        let viol = match c.get("violation").str_or("").as_str() {
            "ai" => "ИИ",
            "plagiarism" => "списывание",
            _ => "",
        };
        let fill = if kind == "custom" {
            ""
        } else {
            match grade.map(crate::engine::report::grade_bucket) {
                Some(x) if x >= 5.0 => "D9F2E3",
                Some(x) if x >= 4.0 => "DCEBFB",
                Some(x) if x >= 3.0 => "FFF1CC",
                Some(_) => "FBDADA",
                None => "",
            }
        };
        let title = t.get("title").str_or("");
        let kind_l = match kind.as_str() {
            "test" => "тест",
            "custom" => "",
            _ => "работа",
        };
        rows.push(vec![
            (
                if title.is_empty() {
                    code.clone()
                } else {
                    format!("{} — {}", code, title)
                },
                String::new(),
            ),
            (kind_l.into(), String::new()),
            (gtxt, fill.into()),
            (
                viol.into(),
                if viol.is_empty() {
                    String::new()
                } else {
                    "FBDADA".into()
                },
            ),
            (
                c.get("comment").str_or("").chars().take(300).collect(),
                String::new(),
            ),
        ]);
    }
    blocks.push(Block::Table {
        heads: vec![
            "Тема".into(),
            "Вид".into(),
            "Оценка".into(),
            "Нарушение".into(),
            "Комментарий".into(),
        ],
        widths: vec![4200, 900, 1100, 1300, 6000],
        rows,
    });
    blocks.push(Block::Para(if debts.is_empty() {
        "Задолженностей нет.".into()
    } else {
        format!("Не сдано: {}.", debts.join(", "))
    }));
    write_journal_export(
        core,
        &path,
        &crate::engine::report::docx_blocks(&student, &blocks, true),
    )?;
    Ok(Json::obj().with("path", path))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_group_rule(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let g = p.get("group").str_or("");
    let r = p
        .as_obj()
        .iter()
        .find(|(k, _)| k == "rule")
        .map(|(_, r)| r)
        .ok_or("Не переданы правила группы.")?;
    if !r.is_null() {
        crate::engine::attestation::validate(r)?;
    }
    {
        let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if !j.has_group(&g) && !j.topics.contains_key(&g) {
            return Err("Выберите существующую группу.".into());
        }
        if j.unassigned_rules.get(&g).unwrap_or(&Json::Null) != p.get("previous") {
            return Err("Правила изменились. Откройте настройки заново.".into());
        }
    }
    core.snapshot_journal("правила аттестации группы без предмета")?;
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if j.unassigned_rules.get(&g).unwrap_or(&Json::Null) != p.get("previous") {
            return Err("Правила уже изменились.".into());
        }
        let mut next = j.clone();
        if r.is_null() {
            next.unassigned_rules.remove(&g);
        } else {
            next.unassigned_rules.insert(g, r.clone());
        }
        next.save()?;
        *j = next;
    }
    Ok(journal_view(core, p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_group_grade(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    crate::engine::attestation::save_group_grade(core, &journal_view(core, &Json::obj()), p)?;
    Ok(journal_view(core, p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_semester_credit(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let view = journal_view(core, &Json::obj());
    crate::engine::attestation::save_credit(core, &view, p)?;
    Ok(journal_view(core, p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_attestation_fix(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let view = journal_view(core, &Json::obj());
    crate::engine::attestation::remember(core, &view, Some(p))?;
    Ok(journal_view(core, p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_clear(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        match p.get("group").as_str() {
            Some(g) => {
                j.entries.retain(|e| e.group != g);
                j.attestation_history.remove(g);
            }
            None => {
                j.entries.clear();
                j.attestation_history.clear();
            }
        }
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_attendance_clear(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // удалить посещаемость групп целиком: отметки, а по желанию и сами занятия (с «Отменить»)
    let groups = p.get("groups").str_list();
    if groups.is_empty() {
        return Err("Выберите группы".into());
    }
    let with_lessons = p.get("lessons").bool_or(false);
    core.snapshot_journal(&format!("удаление посещаемости: {}", groups.join(", ")))?;
    let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
    let marks: usize = groups
        .iter()
        .map(|g| j.clear_attendance(g, with_lessons))
        .sum();
    j.save()?;
    drop(j);
    core.log(&format!(
        "Удалена посещаемость групп {}: отметок {}{}",
        groups.join(", "),
        marks,
        if with_lessons {
            ", занятия тоже"
        } else {
            ""
        }
    ));
    Ok(Json::obj().with("marks", marks))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_lesson(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // занятие: добавить, изменить дату или пометку, удалить; темы, выданные в этот день
    let g = p.get("group").str_or("");
    let date = p.get("date").str_or("");
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if p.get("remove").bool_or(false) {
            j.delete_lesson(&g, &date);
        } else {
            if date.len() != 10 {
                return Err("Укажите дату занятия".into());
            }
            let old = p.get("old").str_or("");
            if old != date
                && j.lessons
                    .get(&g)
                    .is_some_and(|ls| ls.iter().any(|l| l.date == date))
            {
                return Err("На эту дату уже есть занятие. Выберите другую дату или откройте имеющееся занятие.".into());
            }
            let subject = p
                .get("subject")
                .as_str()
                .map(|s| s.trim().to_owned())
                .or_else(|| {
                    j.lessons
                        .get(&g)?
                        .iter()
                        .find(|l| l.date == old)
                        .map(|l| l.subject.clone())
                })
                .unwrap_or_default();
            j.set_lesson(
                &g,
                &old,
                crate::engine::journal::Lesson {
                    subject,
                    date: date.clone(),
                    note: p.get("note").str_or("").trim().to_string(),
                    makeup: p.get("makeup").bool_or(false),
                    for_date: if p.get("makeup").bool_or(false) {
                        p.get("for").str_or("")
                    } else {
                        String::new()
                    },
                    no_credit: p.get("makeup").bool_or(false) && p.get("no_credit").bool_or(false),
                },
            );
            // «выдать в этот день»: отмеченным темам — дата выдачи этого занятия
            if !p.get("issue").is_null() {
                let want = p.get("issue").str_list();
                let scope = p.get("issue_scope").str_list();
                for c in j.codes_of(&g) {
                    if !p.get("issue_scope").is_null() && !scope.contains(&c) {
                        continue;
                    }
                    let mut t = j.topic(&g, &c);
                    let on = want.contains(&c);
                    let was = t.issued == date || (!old.is_empty() && t.issued == old);
                    if on && t.issued != date {
                        t.issued = date.clone();
                        j.set_topic(&g, &c, t);
                    } else if !on && was {
                        t.issued = String::new();
                        j.set_topic(&g, &c, t);
                    }
                }
            }
        }
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_makeup(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // отработка студента — за какой пропуск («» — за самый ранний незакрытый)
    let g = p.get("group").str_or("");
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        j.set_makeup_target(
            &g,
            &p.get("student").str_or(""),
            &p.get("date").str_or(""),
            &p.get("for").str_or(""),
        );
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_lessons_add(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // занятия списком: из графика, по дням недели, по датам выдачи тем
    let g = p.get("group").str_or("");
    let mut dates: Vec<(String, String)> = p
        .get("dates")
        .as_arr()
        .iter()
        .map(|d| (d.get("date").str_or(""), d.get("note").str_or("")))
        .collect();
    let n = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if p.get("from_topics").bool_or(false) {
            for c in j.codes_of(&g) {
                let t = j.topic(&g, &c);
                if t.issued.len() >= 10 {
                    dates.push((t.issued[..10].to_string(), String::new()));
                }
            }
        }
        let n = j.add_lessons(&g, &dates);
        j.save()?;
        n
    };
    Ok(journal_view(core, &p).with("added", n))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_marks(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // отметки: [{student, date, mark}] или всем студентам на дату (`all`)
    let g = p.get("group").str_or("");
    {
        let mut live = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let mut j = live.clone();
        if !p.get("all").is_null() {
            let date = p.get("date").str_or("");
            let mark = p.get("all").str_or("");
            let only_empty = p.get("only_empty").bool_or(false);
            let mut studs = j.rosters.get(&g).cloned().unwrap_or_default();
            for e in j.entries.iter().filter(|e| e.group == g) {
                if !studs.contains(&e.student) {
                    studs.push(e.student.clone());
                }
            }
            for st in studs {
                if !only_empty || j.mark(&g, &st, &date).is_empty() {
                    j.set_mark(&g, &st, &date, &mark);
                }
            }
            j.add_lessons(&g, &[(date, String::new())]);
        } else {
            for m in p.get("marks").as_arr() {
                j.set_mark(
                    &g,
                    &m.get("student").str_or(""),
                    &m.get("date").str_or(""),
                    &m.get("mark").str_or(""),
                );
            }
        }
        j.save()?;
        *live = j;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_import_xlsx(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // готовый журнал из Excel (оценки, посещаемость) — в журнал группы; dry — только сводка
    let path = p.get("path").str_or("");
    if !path.to_lowercase().ends_with(".xlsx") {
        return Err("Нужен файл Excel (.xlsx). Старый .xls сохраните как .xlsx.".into());
    }
    let bytes = crate::engine::vault::read_document(&path)
        .map_err(|e| format!("не удалось прочитать файл: {}", e))?;
    let o = crate::engine::jimport::Opts {
        marks: p
            .get("marks")
            .as_obj()
            .iter()
            .map(|(k, v)| (k.clone(), v.str_or("")))
            .collect(),
        group: p.get("group").str_or(""),
        subject: p
            .get("import_subject")
            .str_or(&p.get("f_subject").str_or("")),
        semester: p
            .get("import_semester")
            .str_or(&p.get("f_semester").str_or("")),
        add_students: p.get("add_students").bool_or(false),
        overwrite: p.get("overwrite").bool_or(true),
        grades: p.get("grades").bool_or(true),
        attendance: p.get("attendance").bool_or(true),
        column_semesters: p
            .get("column_semesters")
            .as_obj()
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|t| (k.clone(), t.trim().to_owned())))
            .collect(),
        skip_columns: p.get("skip_columns").str_list().into_iter().collect(),
        rules: core.settings().get("attestation_rules").clone(),
        import_credits: p.get("import_credits").bool_or(false),
        numbered_by_date: p.get("numbered_by_date").bool_or(false),
        replace_credits: p.get("replace_credits").bool_or(false),
        credit_year: p.get("credit_year").str_or(""),
        only_codes: if p.get("only_codes").is_null() {
            None
        } else {
            Some(p.get("only_codes").str_list())
        },
        only_dates: if p.get("only_dates").is_null() {
            None
        } else {
            Some(p.get("only_dates").str_list())
        },
        who: p
            .get("who")
            .as_obj()
            .iter()
            .map(|(k, v)| (k.clone(), v.str_or("")))
            .collect(),
        // свои слова: сохранённые в настройках + выбранные сейчас
        att_words: {
            let mut m: std::collections::BTreeMap<String, String> = core
                .settings()
                .get("journal_opts")
                .get("att_words")
                .as_obj()
                .iter()
                .map(|(k, v)| (k.clone(), v.str_or("")))
                .collect();
            m.extend(
                p.get("att_words")
                    .as_obj()
                    .iter()
                    .map(|(k, v)| (crate::engine::jimport::word_key(k), v.str_or(""))),
            );
            m
        },
        grade_words: {
            let mut m: std::collections::BTreeMap<String, String> = core
                .settings()
                .get("journal_opts")
                .get("grade_words")
                .as_obj()
                .iter()
                .map(|(k, v)| (k.clone(), v.str_or("")))
                .collect();
            m.extend(
                p.get("grade_words")
                    .as_obj()
                    .iter()
                    .map(|(k, v)| (crate::engine::jimport::word_key(k), v.str_or(""))),
            );
            m
        },
    };
    let dry = p.get("dry").bool_or(true);
    // учебный год — для дат без года («23.10»)
    let today = crate::engine::core::ymd(
        crate::engine::core::now_s() as i64 + report::TZ_MIN.load(Ordering::Relaxed) * 60,
    );
    let y: i64 = today[..4].parse().unwrap_or(2026);
    let m: i64 = today[5..7].parse().unwrap_or(9);
    let start_year = p
        .get("year")
        .as_f64()
        .map(|x| x as i64)
        .unwrap_or(if m >= 8 { y } else { y - 1 });
    let r = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        if dry {
            crate::engine::jimport::run(
                &mut j,
                &bytes,
                &o,
                false,
                start_year,
                crate::engine::core::now_s(),
            )?
        } else {
            let mut next = j.clone();
            let r = crate::engine::jimport::run(
                &mut next,
                &bytes,
                &o,
                true,
                start_year,
                crate::engine::core::now_s(),
            )?;
            next.save()?;
            *j = next;
            r
        }
    };
    if dry {
        Ok(r)
    } else {
        let mut v = journal_view(core, &p);
        v.set("imported", r);
        Ok(v)
    }
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_topics_move(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // темы группы → в другие группы: копия (название, вид, даты, сроки) или перенос с оценками
    let from = p.get("group").str_or("");
    let codes = p.get("codes").str_list();
    let to: Vec<String> = p
        .get("to")
        .str_list()
        .into_iter()
        .filter(|g| g != &from && !g.trim().is_empty())
        .collect();
    let move_it = p.get("move").bool_or(false);
    if codes.is_empty() || to.is_empty() {
        return Err("Выберите темы и группу".into());
    }
    if move_it && to.len() != 1 {
        return Err("Перенести с оценками можно только в одну группу".into());
    }
    let mut grades = 0;
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        for t in &to {
            for c in &codes {
                grades += j.copy_topic(&from, c, t, move_it);
            }
        }
        j.save()?;
    }
    Ok(journal_view(core, &p)
        .with("moved_topics", codes.len())
        .with("moved_groups", to.len())
        .with("grades", grades))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_calcs(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // расчётные столбцы группы (по порядку); `to` — те же столбцы ещё в эти группы
    let g = p.get("group").str_or("");
    let list: Vec<crate::engine::journal::Calc> = p
        .get("calcs")
        .as_arr()
        .iter()
        .map(crate::engine::journal::Calc::from_json)
        .filter(|c| !c.name.is_empty() && !c.expr.is_empty())
        .collect();
    for c in &list {
        crate::engine::calc::parse(&c.expr).map_err(|e| format!("«{}»: {}", c.name, e))?;
    }
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let mut targets = vec![g.clone()];
        targets.extend(p.get("to").str_list());
        for t in targets {
            if t == g {
                if list.is_empty() {
                    j.calcs.remove(&t);
                } else {
                    j.calcs.insert(t, list.clone());
                }
            } else {
                // в другие группы — добавить, заменив одноимённые
                let e = j.calcs.entry(t).or_default();
                for c in &list {
                    e.retain(|x| x.name != c.name);
                    e.push(c.clone());
                }
            }
        }
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_calc_test(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // проверить формулу: значения для первых студентов группы или ошибка
    let g = p.get("group").str_or("");
    let expr = p.get("expr").str_or("");
    crate::engine::calc::parse(&expr)?;
    let c = crate::engine::journal::Calc {
        name: "\u{1}проверка".into(),
        expr,
        digits: p.get("digits").i64_or(2).clamp(-1, 4),
        as_grade: false,
    };
    let saved = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let saved = j.calcs.get(&g).cloned();
        let mut list = saved.clone().unwrap_or_default();
        // формула видит столбцы до себя
        let upto = p
            .get("index")
            .as_f64()
            .map(|i| i.max(0.0) as usize)
            .unwrap_or(list.len())
            .min(list.len());
        list.truncate(upto);
        list.push(c.clone());
        j.calcs.insert(g.clone(), list);
        saved
    };
    let v = journal_view(
        core,
        &Json::obj()
            .with("f_semester", p.get("f_semester").str_or(""))
            .with("f_subject", p.get("f_subject").str_or("")),
    );
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        match saved {
            Some(x) => j.calcs.insert(g.clone(), x),
            None => j.calcs.remove(&g),
        };
    }
    let grp = v
        .get("groups")
        .as_arr()
        .iter()
        .find(|x| x.get("name").str_or("") == g)
        .cloned()
        .unwrap_or(Json::Null);
    let err = grp
        .get("calcs")
        .as_arr()
        .last()
        .map(|x| x.get("error").str_or(""))
        .unwrap_or_default();
    if !err.is_empty() {
        return Err(err);
    }
    let vals: Vec<Json> = grp
        .get("students")
        .as_arr()
        .iter()
        .map(|st| {
            Json::obj()
                .with("name", st.get("name").str_or(""))
                .with("value", st.get("calc").get(&c.name).clone())
        })
        .collect();
    Ok(Json::obj().with("values", Json::Arr(vals)))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_topics_clear(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // удалить темы группы (столбцы с оценками): список групп, варианты, пары и почта остаются
    let g = p.get("group").str_or("");
    let codes = p.get("codes").str_list();
    let n = {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let all: Vec<String> = if codes.is_empty() {
            j.attestation_history.remove(&g);
            let mut c: Vec<String> = j
                .entries
                .iter()
                .filter(|e| e.group == g)
                .map(|e| e.code.clone())
                .collect();
            c.extend(
                j.topics
                    .get(&g)
                    .map(|m| m.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default(),
            );
            c.sort();
            c.dedup();
            c
        } else {
            codes
        };
        let n: usize = all.iter().map(|c| j.delete_topic(&g, c)).sum();
        j.save()?;
        n
    };
    Ok(journal_view(core, &p).with("removed", n))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_semester_periods(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // календарь семестров: [{name, start, end, groups}]
    let list: Vec<crate::engine::journal::SemPeriod> = p
        .get("periods")
        .as_arr()
        .iter()
        .map(crate::engine::journal::SemPeriod::from_json)
        .collect();
    for x in &list {
        if x.name.is_empty() {
            return Err("У семестра нет названия".into());
        }
        if x.start.len() != 10 || x.end.len() != 10 {
            return Err(format!(
                "У семестра «{}» не указаны даты начала и конца",
                x.name
            ));
        }
        if x.start > x.end {
            return Err(format!("У семестра «{}» начало позже конца", x.name));
        }
    }
    // пересечения в пределах одних и тех же групп
    for (a, x) in list.iter().enumerate() {
        for y in list.iter().skip(a + 1) {
            let same = (x.groups.is_empty() && y.groups.is_empty())
                || x.groups.iter().any(|g| y.groups.contains(g));
            if same && x.start <= y.end && y.start <= x.end {
                return Err(format!(
                    "Семестры «{}» и «{}» пересекаются по датам",
                    x.name, y.name
                ));
            }
        }
    }
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        j.sem_periods = list;
        j.save()?;
    }
    Ok(journal_view(core, &p))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_semesters(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // семестр тем: { код: «1 семестр 2026/27» } («» — по дате выдачи)
    let g = p.get("group").str_or("");
    let global = core.settings().get("attestation_rules").clone();
    {
        let mut j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        let rules = crate::engine::attestation::effective_rules(&global, &j, &g);
        let updates = p.get("set").as_obj();
        let edits = p.get("topic_edits");
        let tz = report::TZ_MIN.load(Ordering::Relaxed) * 60;
        let codes = j.codes_of(&g);
        let invalid = "Список столбцов изменился. Откройте распределение заново.";
        if updates
            .iter()
            .any(|(code, term)| !codes.contains(code) || term.as_str().is_none())
            || !matches!(edits, Json::Null | Json::Obj(_))
            || edits
                .as_obj()
                .iter()
                .any(|(code, fields)| !codes.contains(code) || !matches!(fields, Json::Obj(_)))
        {
            return Err(invalid.into());
        }
        // Готовим итоговое состояние целиком: предмет и семестр образуют одну
        // область. Не меняем ни одного поля и ни одной оценки при отказе.
        let mut next = j.clone();
        let mut scopes = std::collections::BTreeMap::new();
        for code in &codes {
            let old = j.topic(&g, code);
            let mut t = old.clone();
            for (key, value) in edits.get(code).as_obj() {
                match (key.as_str(), value) {
                    ("subject", Json::Str(v)) => t.subject = v.trim().to_owned(),
                    ("kind", Json::Str(v))
                        if matches!(v.as_str(), "" | "work" | "test" | "exam" | "custom") =>
                    {
                        t.kind = v.clone()
                    }
                    ("no_two", Json::Bool(v)) => t.no_two = *v,
                    ("no_debt", Json::Bool(v)) => t.no_debt = *v,
                    _ => return Err(invalid.into()),
                }
            }
            let sem = p.get("set").get(code).as_str();
            if let Some(name) = sem.map(str::trim) {
                t.semester = if p.get("numbered_by_date").bool_or(false) && name != old.semester {
                    selected_topic_term(&j, &g, code, &old, name, tz)
                } else {
                    name.to_owned()
                };
            }
            let was = j.topic_dates(&g, code, &old, tz).1;
            let term = j.topic_dates(&g, code, &t, tz).1;
            let subject_changed = old.subject != t.subject;
            if (subject_changed || term != was)
                && rules
                    .get(&old.subject)
                    .get("semesters")
                    .as_arr()
                    .iter()
                    .any(|rule| {
                        rule.get("semester").as_str() == Some(&was)
                            && rule.get("test_code").as_str().is_some_and(|key| {
                                !key.is_empty()
                                    && (key == code
                                        || key == crate::engine::journal::topic_label(code))
                            })
                    })
            {
                return Err(format!("«{}» выбран итоговым тестом семестра «{was}». Сначала измените выбор в правилах аттестации; оценки не перенесены.",crate::engine::journal::topic_label(code)));
            }
            let label = crate::engine::journal::topic_label(code);
            let touched = sem.is_some() || subject_changed;
            if let Some(other_touched) = scopes.insert((label, t.subject.clone(), term), touched) {
                if touched || other_touched {
                    return Err(format!(
                        "«{label}» уже есть в этом предмете и семестре; оценки не перенесены."
                    ));
                }
            }
            if t != old {
                if t.is_empty() && !j.entries.iter().any(|e| e.group == g && e.code == *code) {
                    t.kind = crate::engine::journal::auto_kind(label, "").into();
                }
                next.set_topic(&g, code, t);
            }
        }
        next.save()?;
        *j = next;
    }
    Ok(journal_view(core, &p))
}
