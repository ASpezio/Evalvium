//! Обработчики после общих проверок прав и состояния приложения.
use super::*;

pub(super) fn set_app_mode(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    #[cfg(not(feature = "journal-only"))]
    let previous = core.app_mode();
    let result = core.set_app_mode(p.get("app_mode").as_str().unwrap_or(""))?;
    #[cfg(not(feature = "journal-only"))]
    if core.app_mode() != previous {
        crate::engine::chat::invalidate(core);
    }
    Ok(result)
}

pub(super) fn set_settings(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let mut new = p.get("settings").clone();
    new.remove("platform_capabilities");
    new.remove("enterprise_policy");
    let ui = new.get("ui");
    if ui.as_obj().iter().any(|(key, _)| key == "detail_level")
        && !matches!(
            ui.get("detail_level").as_str(),
            Some("basic" | "professional")
        )
    {
        return Err("Неизвестный вид интерфейса / Unsupported interface detail level".into());
    }
    if new.as_obj().iter().any(|(key, _)| key == "ui_language")
        && !matches!(new.get("ui_language").as_str(), Some("en" | "ru"))
    {
        return Err("Неизвестный язык / Unsupported interface language".into());
    }
    if new.as_obj().len() == 1 {
        if let Some(lang) = new.get("ui_language").as_str() {
            core.set_ui_language(lang)?;
            (core.emit)("settings_saved", "{}".into());
            return Ok(core.public_settings());
        }
    }
    // The chat STT endpoint and credential must be changed atomically
    // by the dedicated command, never by a generic settings merge.
    new.remove("chat_stt");
    #[cfg(not(feature = "journal-only"))]
    if !new.get("chat_layout").is_null()
        && !matches!(new.get("chat_layout").as_str(), Some("window" | "docked"))
    {
        return Err("Неизвестное расположение чата".into());
    }
    crate::engine::edition::filter_patch(&mut new);
    {
        let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = settings::merge(&st, &new);
        if new.as_obj().iter().any(|(k, _)| k == "attestation_rules") {
            let rules = new.get("attestation_rules");
            if !matches!(rules, Json::Obj(_)) {
                return Err("Нужны правила по предметам".into());
            }
            for (name, rule) in rules.as_obj() {
                if name.trim().is_empty() {
                    return Err("Выберите предмет".into());
                }
                crate::engine::attestation::validate(rule)?;
            }
            // Карта целиком: поддерживает явное отключение аттестации одного предмета.
            next.set("attestation_rules", rules.clone());
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("ai_assist").is_null() {
            crate::engine::course_assist::validate(next.get("ai_assist"))?;
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("document_review").is_null() {
            crate::engine::document_review::validate(next.get("document_review"))?;
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("free_rubric").is_null() {
            crate::engine::free_rubric::validate(next.get("free_rubric"))?;
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("blind_review").is_null() && new.get("blind_review").as_bool().is_none() {
            return Err("Неизвестный режим показа имён.".into());
        }
        settings::discard_protected_credentials(&mut next);
        if let Some(opaque) = st.get("protected_service_credentials").as_str() {
            next.set("protected_service_credentials", opaque);
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("providers").is_null() {
            for provider in new.get("providers").as_arr() {
                llm::Provider::from_json(provider).validate_endpoint()?;
            }
            let saved = st.get("providers").as_arr();
            let providers = new
                .get("providers")
                .as_arr()
                .iter()
                .map(|p| settings::provider_with_saved_key(p, saved))
                .collect();
            next.set("providers", Json::Arr(providers));
        }
        for k in ["caps", "custom_markers"] {
            if !new.get(k).is_null() {
                next.set(k, new.get(k).clone());
            }
        }
        #[cfg(not(feature = "journal-only"))]
        if !new.get("moodle_ws").is_null() {
            let mut moodle = next.get("moodle_ws").clone();
            if moodle.get("url") != st.get("moodle_ws").get("url")
                && new.get("moodle_ws").get("token").is_null()
            {
                moodle.set("token", "");
                next.set("moodle_ws", moodle);
            }
        }
        core.write_settings_file(&next)?;
        *st = next;
    }
    // оболочка обновляет меню трея (звук, вид прогресса)
    (core.emit)("settings_saved", "{}".to_string());
    // Маркеры влияют на наборы заданий, но не меняют их привязку.
    #[cfg(not(feature = "journal-only"))]
    if !new.get("custom_markers").is_null() {
        let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        core.rebuild_sets_preserving_results(&mut ws);
    }
    // порог совпадения и «сколько одинаковых можно зачесть» — пересчитываем итоги
    #[cfg(not(feature = "journal-only"))]
    if !new.get("penalties").is_null() || !new.get("archive").is_null() {
        core.compute_plagiarism();
    }
    // ограничения оценки применяются и к уже проверенным работам
    #[cfg(not(feature = "journal-only"))]
    if !new.get("penalties").is_null()
        || !new.get("rules").is_null()
        || !new.get("caps").is_null()
        || !new.get("half_grades").is_null()
    {
        core.refinalize_all();
        core.save_session();
    }
    Ok(core.public_settings())
}

pub(super) fn reset_settings(core: &Arc<Core>) -> Result<Json, String> {
    let mut defaults = settings::defaults();
    crate::engine::edition::preserve_hidden(&mut defaults, &core.settings());
    core.write_settings_file(&defaults)?;
    *core.settings.lock().unwrap_or_else(|e| e.into_inner()) = defaults;
    Ok(core.public_settings())
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn list_models(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let prov = request_provider(core, p.get("provider"));
    let models = llm::list_models(core.http.as_ref(), &prov)?;
    Ok(Json::obj().with("models", models))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn provider_info(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    // контекст: загруженный и максимальный (для LM Studio — по всем моделям)
    let prov = request_provider(core, p.get("provider"));
    let info = if prov.kind == "lmstudio" {
        ctx_info_json(core, &prov)
    } else {
        Json::arr()
    };
    let current = grader::detect_context(core, &prov);
    Ok(Json::obj()
        .with("models", info)
        .with("current_ctx", current)
        .with("kind", prov.kind.as_str()))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn test_provider(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let prov = request_provider(core, p.get("provider"));
    Ok(grader::test_provider(core, &prov))
}

#[cfg(windows)]
pub(super) fn autostart(p: &Json) -> Result<Json, String> {
    // запуск вместе с Windows: запись в HKCU\...\Run (без прав администратора)
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "ProverkaZadaniy";
    let reg = |args: &[&str]| -> Result<String, String> {
        let mut c = std::process::Command::new("reg");
        c.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000);
        }
        let o = c.output().map_err(|e| e.to_string())?;
        let t = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        if o.status.success() {
            Ok(t)
        } else {
            Err(t)
        }
    };
    if p.get("action").str_or("get") == "set" {
        if p.get("enabled").bool_or(false) {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut val = format!("\"{}\"", exe.display());
            if p.get("minimized").bool_or(true) {
                val.push_str(" --tray");
            }
            reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &val, "/f"])
                .map_err(|e| format!("не удалось включить автозапуск: {}", e.trim()))?;
        } else {
            let _ = reg(&["delete", KEY, "/v", NAME, "/f"]);
        }
    }
    let cur = reg(&["query", KEY, "/v", NAME]).unwrap_or_default();
    let on = cur.contains(NAME);
    Ok(Json::obj()
        .with("supported", true)
        .with("enabled", on)
        .with("minimized", on && cur.contains("--tray")))
}

#[cfg(not(feature = "journal-only"))]
pub(super) fn anon_preview(core: &Arc<Core>, p: &Json) -> Result<Json, String> {
    let names: Vec<String> = p.get("names").str_list();
    let a = if names.is_empty() {
        // берём те же ФИО, что и при проверке (без учёта настройки)
        let mut all: Vec<String> = Vec::new();
        {
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            for w in &ws.works {
                all.extend(core.authors(&ws, w).0);
            }
        }
        all.extend(
            core.journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .rosters
                .values()
                .flatten()
                .cloned(),
        );
        all.retain(|n| !n.trim().is_empty() && !n.starts_with('(') && n != "не определён");
        crate::engine::anon::Anon::new(&all)
    } else {
        crate::engine::anon::Anon::new(&names)
    };
    Ok(Json::obj()
        .with("text", a.apply(&p.get("text").str_or("")))
        .with("people", a.len()))
}

pub(super) fn notify_test(core: &Arc<Core>) -> Result<Json, String> {
    crate::engine::notify::bilingual(core,"test",("Evalvium","Так будут выглядеть уведомления: например, «Проверка завершена — проверено работ: 24»."),("Evalvium","This is a test notification. Example: Grading complete, 24 submissions graded."));
    Ok(Json::obj().with("ok", true))
}
