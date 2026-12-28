//! Обработчики после общих проверок прав и состояния приложения.
use super::*;

#[cfg(not(feature = "journal-only"))]
pub(super) fn export(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    if let Some(tz) = p.get("tz").as_f64() {
        report::TZ_MIN.store(tz as i64, Ordering::Relaxed);
    }
    let fmt = p.get("format").str_or("docx");
    let path = p.get("path").str_or("");
    if path.is_empty() {
        return Err("не указан путь".into());
    }
    let bytes = match fmt.as_str() {
        "xlsx" => report::xlsx(core, &p.get("group").str_or(""), &p.get("set").str_or("")),
        "csv" => report::csv(core, &p.get("group").str_or(""), &p.get("set").str_or("")),
        _ => report::docx(core, &p.get("group").str_or(""), &p.get("set").str_or("")),
    };
    std::fs::write(&path, bytes).map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj().with("path", path))
}

#[cfg(not(any(feature = "journal-only", feature = "checking-only")))]
pub(super) fn moodle_export_gradebook(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // журнал группы → CSV для «Оценки → Импорт» в Moodle
    let path = p.get("path").str_or("");
    let group = p.get("group").str_or("");
    let j = core
        .journal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut codes: Vec<String> = p.get("codes").str_list();
    if codes.is_empty() {
        codes = j
            .entries
            .iter()
            .filter(|e| e.group == group)
            .map(|e| e.code.clone())
            .collect();
        codes.sort_by_key(|c| natural_key(c));
        codes.dedup();
    }
    if codes.is_empty() {
        return Err("В журнале этой группы нет оценок".into());
    }
    let mut students: Vec<String> = j.rosters.get(&group).cloned().unwrap_or_default();
    for e in j.entries.iter().filter(|e| e.group == group) {
        if !students.contains(&e.student) {
            students.push(e.student.clone());
        }
    }
    let emails = j.emails.get(&group).cloned().unwrap_or_default();
    let list: Vec<(String, String)> = students
        .iter()
        .map(|s| (s.clone(), emails.get(s).cloned().unwrap_or_default()))
        .collect();
    let no_mail = list
        .iter()
        .filter(|(s, m)| {
            m.is_empty()
                && j.entries
                    .iter()
                    .any(|e| e.group == group && &e.student == s)
        })
        .count();
    // свои столбцы (пропуски, посещения) в Moodle не выгружаем
    codes.retain(|c| j.kind_of(&group, c) != "custom");
    let with_fb = p.get("feedback").bool_or(false);
    let sep = p.get("sep").str_or(";").chars().next().unwrap_or(';');
    let fb = |s: &str, c: &str| {
        j.entries
            .iter()
            .find(|e| e.group == group && e.student == s && e.code == c)
            .map(|e| e.comment.clone())
            .unwrap_or_default()
    };
    // под именами элементов Moodle (если тема пришла из Moodle), иначе — под шифрами
    let use_names = p.get("moodle_names").bool_or(true);
    let items: Vec<(String, String, f64)> = codes
        .iter()
        .map(|c| {
            let t = j.topic(&group, c);
            let sc = t.mscale.replace(',', ".").parse::<f64>().unwrap_or(5.0);
            if use_names {
                (c.clone(), t.moodle.clone(), sc)
            } else {
                (c.clone(), String::new(), 5.0)
            }
        })
        .collect();
    let csv = crate::engine::moodle::export_gradebook_named(
        &list,
        &items,
        &|s, c| {
            j.entries
                .iter()
                .find(|e| e.group == group && e.student == s && e.code == c)
                .and_then(|e| j.moodle_grade(e))
        },
        if with_fb { Some(&fb) } else { None },
        sep,
    );
    let bytes = crate::engine::moodle::encode_csv(&csv, &p.get("encoding").str_or("utf8bom"));
    std::fs::write(&path, bytes).map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj()
        .with("path", path)
        .with("codes", codes)
        .with("no_email", no_mail))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn export_feedback(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let path = p.get("path").str_or("");
    let only = p.get("ids").str_list();
    let ids: Vec<String> = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.works
            .iter()
            .filter(|w| only.is_empty() || only.contains(&w.id))
            .filter(|w| {
                w.unavailable.is_empty()
                    && ws
                        .outcomes
                        .get(&w.id)
                        .and_then(|o| o.journal_grade())
                        .is_some()
            })
            .map(|w| w.id.clone())
            .collect()
    };
    if ids.is_empty() {
        return Err("Нет проверенных работ для отзывов".into());
    }
    let mut blocks = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let (title, text) = {
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            // работу могли удалить, пока собирались отзывы
            let Some(w) = ws.works.iter().find(|w| &w.id == id) else {
                continue;
            };
            if let Some(token) = p.get("review_token").as_str() {
                crate::engine::feedback::check_card(core, &ws, id, token)?;
            }
            let (student, _) = core.student_of(&ws, w);
            let saved = ws
                .outcomes
                .get(id)
                .map(|o| o.feedback.clone())
                .unwrap_or_default();
            (
                format!(
                    "{} — {}{}",
                    student,
                    w.name,
                    if w.group.is_empty() {
                        String::new()
                    } else {
                        format!(", {}", w.group)
                    }
                ),
                saved,
            )
        };
        let text = if text.trim().is_empty() {
            core.feedback_template(id).unwrap_or_default()
        } else {
            text
        };
        if i > 0 {
            blocks.push(Block::PageBreak);
        }
        blocks.push(Block::Heading(title));
        blocks.push(Block::Para(text));
    }
    std::fs::write(
        &path,
        crate::engine::report::docx_blocks("Отзывы студентам", &blocks, false),
    )
    .map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj().with("path", path).with("count", ids.len()))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn export_oral(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let id = p.get("id").str_or("");
    let path = p.get("path").str_or("");
    let (title, oral) = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        let w = ws
            .works
            .iter()
            .find(|w| w.id == id)
            .ok_or("работа не найдена")?;
        let (student, _) = core.student_of(&ws, w);
        (
            format!("{} — {}", student, w.name),
            ws.outcomes
                .get(&id)
                .map(|o| o.oral.clone())
                .unwrap_or_default(),
        )
    };
    let qs = oral.get("questions").as_arr().to_vec();
    if qs.is_empty() {
        return Err("Сначала составьте вопросы".into());
    }
    let mut blocks = vec![
        Block::Title("Вопросы для устной защиты".into()),
        Block::Sub(title),
    ];
    for (i, q) in qs.iter().enumerate() {
        blocks.push(Block::Bold(format!("{}. {}", i + 1, q.get("q").str_or(""))));
        blocks.push(Block::Para(format!(
            "Ожидаемый ответ: {}",
            q.get("expect").str_or("")
        )));
        if !q.get("why").str_or("").is_empty() {
            blocks.push(Block::Para(format!(
                "Что проверяет: {}",
                q.get("why").str_or("")
            )));
        }
    }
    blocks.push(Block::Para(format!(
        "\nИтог защиты: ______________________      Дата: {}",
        crate::engine::report::today_str()
    )));
    std::fs::write(
        &path,
        crate::engine::report::docx_blocks("Вопросы для защиты", &blocks, false),
    )
    .map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj().with("path", path))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn journal_teacher_export(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    crate::engine::teacher_exports::guard(core, "journal")?;
    let en = core.settings().get("ui_language").as_str() == Some("en");
    let view = journal_view(
        core,
        &Json::obj()
            .with("learning", true)
            .with("missing_two", false)
            .with("f_semester", p.get("semester").clone())
            .with("f_subject", p.get("subject").clone()),
    );
    let mut rows = crate::engine::teacher_exports::from_journal(&view, p, en)?;
    // Record-book identifiers are sensitive and are available only in the
    // explicitly requested administration column, not model or report previews.
    if p.get("mode").as_str() == Some("map")
        && p.get("columns")
            .as_arr()
            .iter()
            .any(|c| c.get("key").as_str() == Some("record_book"))
    {
        let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        j.ensure_readable()?;
        for row in &mut rows {
            let group = row.get("group").str_or("");
            let student = row.get("student").str_or("");
            let number = j
                .record_books
                .get(&group)
                .and_then(|r| r.get(&student))
                .cloned()
                .unwrap_or_default();
            row.set("record_book", number);
        }
    }
    crate::engine::teacher_exports::export(core, p, rows, "journal", en)
}

pub(super) fn journal_variants_export(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let path = p.get("path").str_or("");
    let group = p.get("group").str_or("");
    let order = p.get("order").str_or("list");
    let (roster, vars, teams) = {
        let j = core.journal.lock().unwrap_or_else(|e| e.into_inner());
        (
            j.rosters.get(&group).cloned().unwrap_or_default(),
            j.assigned.get(&group).cloned().unwrap_or_default(),
            j.teams.get(&group).cloned().unwrap_or_default(),
        )
    };
    if roster.is_empty() {
        return Err("В группе нет списка студентов".into());
    }
    let mut list: Vec<(String, String, String)> = roster
        .iter()
        .map(|n| {
            (
                n.clone(),
                vars.get(n).cloned().unwrap_or_default(),
                teams.get(n).cloned().unwrap_or_default(),
            )
        })
        .collect();
    let vkey = |v: &str| -> (u8, i64, String) {
        match v.trim().parse::<i64>() {
            Ok(x) => (0, x, String::new()),
            Err(_) if v.trim().is_empty() => (2, 0, String::new()),
            Err(_) => (1, 0, v.to_lowercase()),
        }
    };
    match order.as_str() {
        "az" => list.sort_by(|a, b| crate::engine::journal::ru_cmp(&a.0, &b.0)),
        "variant" => list.sort_by(|a, b| {
            vkey(&a.1)
                .cmp(&vkey(&b.1))
                .then_with(|| crate::engine::journal::ru_cmp(&a.0, &b.0))
        }),
        _ => {}
    }
    let with_pairs = list.iter().any(|x| !x.2.is_empty());
    let mut heads: Vec<String> = vec!["№".into(), "ФИО".into(), "Вариант".into()];
    if with_pairs {
        heads.push("Пара".into());
    }
    let rows: Vec<Vec<String>> = list
        .iter()
        .enumerate()
        .map(|(i, (n, v, t))| {
            let mut r = vec![(i + 1).to_string(), n.clone(), v.clone()];
            if with_pairs {
                r.push(t.clone());
            }
            r
        })
        .collect();
    let given = list.iter().filter(|x| !x.1.is_empty()).count();
    let title = format!("Варианты — группа {}", group);
    let what = p.get("title").str_or("");
    let sub = format!(
        "{}Сформировано {}. Вариант указан у {} из {}.",
        if what.trim().is_empty() {
            String::new()
        } else {
            format!("{}. ", what.trim())
        },
        crate::engine::report::today_str(),
        given,
        list.len()
    );
    let low = path.to_lowercase();
    let bytes = if low.ends_with(".xlsx") {
        let widths: Vec<u32> = heads
            .iter()
            .map(|h| match h.as_str() {
                "№" => 5,
                "ФИО" => 36,
                _ => 11,
            })
            .collect();
        let fills: Vec<Vec<String>> = rows
            .iter()
            .map(|r| r.iter().map(|_| String::new()).collect())
            .collect();
        crate::engine::report::xlsx_table_ex(
            "Варианты",
            &format!("{}  ({})", title, sub),
            &heads,
            &rows,
            &widths,
            &fills,
            2,
        )
    } else if low.ends_with(".csv") {
        let st = core.settings();
        let sep = st.get("csv_sep").str_or(";");
        let enc = st.get("csv_encoding").str_or("utf8bom");
        let q = |x: &str| {
            if x.contains(sep.as_str()) || x.contains('"') {
                format!("\"{}\"", x.replace('"', "\"\""))
            } else {
                x.to_string()
            }
        };
        let mut t = heads.iter().map(|h| q(h)).collect::<Vec<_>>().join(&sep);
        t.push_str("\r\n");
        for r in &rows {
            t.push_str(&r.iter().map(|x| q(x)).collect::<Vec<_>>().join(&sep));
            t.push_str("\r\n");
        }
        crate::engine::moodle::encode_csv(&t, &enc)
    } else {
        let widths: Vec<u32> = heads
            .iter()
            .map(|h| match h.as_str() {
                "№" => 600,
                "ФИО" => 5200,
                _ => 1500,
            })
            .collect();
        let trows: Vec<Vec<(String, String)>> = rows
            .iter()
            .map(|r| r.iter().map(|x| (x.clone(), String::new())).collect())
            .collect();
        let blocks = vec![
            Block::Title(title.clone()),
            Block::Sub(sub),
            Block::Table {
                heads: heads.clone(),
                widths,
                rows: trows,
            },
        ];
        crate::engine::report::docx_blocks(&title, &blocks, false)
    };
    write_journal_export(core, &path, &bytes)?;
    Ok(Json::obj()
        .with("path", path.as_str())
        .with("students", list.len())
        .with("given", given))
}

#[cfg(not(feature = "checking-only"))]
pub(super) fn schedule_export(p: &Json) -> Result<Json, String> {
    // график (из приложения или из журнала) → один файл или по файлу на таблицу в папку
    let fmt = p.get("format").str_or("docx");
    let sch = sched_of(p.get("sched"));
    if sch.rows.is_empty() {
        return Err("В графике нет строк с датами".into());
    }
    let save = |s: &crate::engine::schedule::Schedule, path: &str| -> Result<(), String> {
        let b = if fmt == "xlsx" {
            crate::engine::schedule::to_xlsx(s, false)
        } else {
            crate::engine::schedule::to_docx(s, false)
        };
        std::fs::write(path, b).map_err(|e| format!("не удалось сохранить: {}", e))
    };
    let dir = p.get("dir").str_or("");
    if !dir.is_empty() {
        let n = sch.parts.len().max(1);
        let mut files = Vec::new();
        for k in 0..n {
            let mut one = sch.clone();
            one.rows = sch
                .rows
                .iter()
                .filter(|r| r.part == k)
                .cloned()
                .map(|mut r| {
                    r.part = 0;
                    r
                })
                .collect();
            if one.rows.is_empty() {
                continue;
            }
            one.parts = sch.parts.get(k).cloned().into_iter().collect();
            let name: String = sch
                .parts
                .get(k)
                .cloned()
                .unwrap_or_else(|| format!("{}", k + 1))
                .split(" — ")
                .next()
                .unwrap_or("")
                .chars()
                .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
                .collect();
            let path = std::path::Path::new(&dir).join(format!("График_{}.{}", name.trim(), fmt));
            save(&one, &path.to_string_lossy())?;
            files.push(path.to_string_lossy().to_string());
        }
        return Ok(Json::obj().with("dir", dir).with("files", files.len()));
    }
    let path = p.get("path").str_or("");
    if path.is_empty() {
        return Err("Не выбран файл".into());
    }
    save(&sch, &path)?;
    Ok(Json::obj().with("path", path).with("files", 1))
}

pub(super) fn stats_export(p: &Json) -> Result<Json, String> {
    // отчёт статистики: Word (текст, таблицы, графики PNG) или Excel (таблицы по листам)
    let path = p.get("path").str_or("");
    if path.is_empty() {
        return Err("Не выбран файл".into());
    }
    let title = p.get("title").str_or("Статистика");
    let bytes = if p.get("format").str_or("docx") == "xlsx" {
        let sheets: Vec<crate::engine::report::XSheet> = p
            .get("sheets")
            .as_arr()
            .iter()
            .map(|sh| {
                let heads = sh.get("heads").str_list();
                let rows: Vec<Vec<String>> = sh
                    .get("rows")
                    .as_arr()
                    .iter()
                    .map(|r| {
                        r.as_arr()
                            .iter()
                            .map(|c| {
                                c.as_str()
                                    .map(|x| x.to_string())
                                    .unwrap_or_else(|| c.to_string())
                            })
                            .collect()
                    })
                    .collect();
                // пустые клетки сохраняют место (str_list пустые выбрасывает — заливка съезжала влево)
                let fills: Vec<Vec<String>> = sh
                    .get("fills")
                    .as_arr()
                    .iter()
                    .map(|r| r.as_arr().iter().map(|x| x.str_or("")).collect())
                    .collect();
                let widths: Vec<u32> = if sh.get("widths").as_arr().is_empty() {
                    heads
                        .iter()
                        .enumerate()
                        .map(|(i, h)| {
                            if i == 0 {
                                30
                            } else {
                                (h.chars().count() as u32 + 2).clamp(9, 24)
                            }
                        })
                        .collect()
                } else {
                    sh.get("widths")
                        .as_arr()
                        .iter()
                        .map(|x| x.i64_or(12) as u32)
                        .collect()
                };
                crate::engine::report::XSheet {
                    name: sh.get("name").str_or("Лист"),
                    title: sh.get("title").str_or(""),
                    heads,
                    rows,
                    widths,
                    fills,
                    frozen: sh.get("frozen").i64_or(1) as usize,
                }
            })
            .collect();
        if sheets.is_empty() {
            return Err("Нечего выгружать".into());
        }
        crate::engine::report::xlsx_sheets(&sheets)
    } else {
        let mut blocks: Vec<Block> = Vec::new();
        for b in p.get("blocks").as_arr() {
            let t = b.get("text").str_or("");
            match b.get("type").str_or("").as_str() {
                "title" => blocks.push(Block::Title(t)),
                "sub" => blocks.push(Block::Sub(t)),
                "heading" => blocks.push(Block::Heading(t)),
                "para" => blocks.push(Block::Para(t)),
                "bold" => blocks.push(Block::Bold(t)),
                "break" => blocks.push(Block::PageBreak),
                "table" => {
                    let heads = b.get("heads").str_list();
                    let n = heads.len().max(1) as u32;
                    let first = if n > 1 {
                        3000u32.min(15000 / n * 2)
                    } else {
                        15000
                    };
                    let widths: Vec<u32> = (0..n)
                        .map(|i| {
                            if i == 0 {
                                first
                            } else {
                                (15000 - first) / (n - 1).max(1)
                            }
                        })
                        .collect();
                    let rows: Vec<Vec<(String, String)>> = b
                        .get("rows")
                        .as_arr()
                        .iter()
                        .enumerate()
                        .map(|(ri, r)| {
                            r.as_arr()
                                .iter()
                                .enumerate()
                                .map(|(ci, c)| {
                                    (
                                        c.as_str()
                                            .map(|x| x.to_string())
                                            .unwrap_or_else(|| c.to_string()),
                                        b.get("fills")
                                            .as_arr()
                                            .get(ri)
                                            .map(|f| {
                                                f.as_arr()
                                                    .get(ci)
                                                    .map(|x| x.str_or(""))
                                                    .unwrap_or_default()
                                            })
                                            .unwrap_or_default(),
                                    )
                                })
                                .collect()
                        })
                        .collect();
                    blocks.push(Block::Table {
                        heads,
                        widths,
                        rows,
                    });
                }
                "image" => {
                    let data = b.get("png").str_or("");
                    let raw = data.split(',').last().unwrap_or("");
                    let png = b64_decode(raw);
                    if png.len() > 8 && &png[1..4] == b"PNG" {
                        blocks.push(Block::Image {
                            png,
                            w: b.get("w").i64_or(800) as u32,
                            h: b.get("h").i64_or(400) as u32,
                            caption: b.get("caption").str_or(""),
                        });
                    }
                }
                _ => {}
            }
        }
        crate::engine::report::docx_blocks(&title, &blocks, p.get("landscape").bool_or(true))
    };
    std::fs::write(&path, bytes).map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj().with("path", path))
}

pub(super) fn save_b64(p: &Json) -> Result<Json, String> {
    // картинка графика (PNG) и т. п. — из интерфейса
    let path = p.get("path").str_or("");
    let data = p.get("data").str_or("");
    let b = b64_decode(data.split(',').last().unwrap_or(""));
    if b.is_empty() {
        return Err("данные повреждены".into());
    }
    std::fs::write(&path, b).map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(Json::obj().with("path", path))
}

pub(super) fn save_text(args: ipc::SaveText) -> Result<ipc::Saved, String> {
    let path = args.path;
    if path.is_empty() {
        return Err("Не выбран файл".into());
    }
    let bom = if args.bom.unwrap_or(false) {
        "\u{feff}"
    } else {
        ""
    };
    std::fs::write(&path, format!("{}{}", bom, args.text))
        .map_err(|e| format!("не удалось сохранить: {}", e))?;
    Ok(ipc::Saved { path })
}
