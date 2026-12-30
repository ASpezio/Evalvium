//! Дополнительные проверяющие: выбор моделей, критерии спорности и сбор мнений.
use super::{direct_verdict, emit_progress, Arc, Core, Json, McpClient, Provider};

/// Вторая модель для двойной проверки (если включена и отличается от основной).
/// Список дополнительных проверяющих из настроек. Старый формат
/// (`double_check.provider` + `model`) превращается в список из одной модели.
pub fn checkers_of(dc: &Json) -> Vec<Json> {
    let list = dc.get("checkers").as_arr().to_vec();
    if !list.is_empty() {
        return list;
    }
    let prov = dc.get("provider").str_or("");
    if prov.is_empty() {
        Vec::new()
    } else {
        vec![Json::obj()
            .with("provider", prov)
            .with("model", dc.get("model").str_or(""))
            .with("num_ctx", 0)]
    }
}

/// Дополнительные модели для проверки: (номер в списке, провайдер).
pub fn checker_providers(core: &Core, primary: &Provider) -> Vec<(usize, Provider)> {
    let dc = core.settings().get("double_check").clone();
    if !dc.get("enabled").bool_or(false) {
        return Vec::new();
    }
    let mut out: Vec<(usize, Provider)> = Vec::new();
    let provs = core.settings().get("providers").clone();
    for (i, c) in checkers_of(&dc).iter().enumerate() {
        // настройки сервера + свои настройки этой модели («Все настройки» у проверяющей модели)
        let Some(base) = provs
            .as_arr()
            .iter()
            .find(|p| p.get("id").str_or("") == c.get("provider").str_or(""))
            .cloned()
        else {
            continue;
        };
        let mut opts = c.get("opts").clone();
        for field in ["id", "kind", "base_url", "api_key"] {
            opts.remove(field);
        }
        let merged = if opts.as_obj().is_empty() {
            base
        } else {
            crate::engine::settings::merge(&base, &opts)
        };
        let mut p = Provider::from_json(&merged);
        let m = c.get("model").str_or("");
        if !m.trim().is_empty() {
            p.model = m;
        }
        p.id = format!("{}#{}", p.id, i + 2);
        let n = c.get("num_ctx").i64_or(0);
        if n > 0 {
            p.num_ctx = n;
        }
        if let Some(b) = c.get("no_think").as_bool() {
            p.no_think = b;
        }
        if p.model.trim().is_empty() || (p.base_url == primary.base_url && p.model == primary.model)
        {
            continue;
        }
        if out
            .iter()
            .any(|(_, x)| x.base_url == p.base_url && x.model == p.model)
        {
            continue;
        }
        out.push((i, p));
    }
    out
}

/// Запомнить найденный контекст у дополнительной модели.
pub(super) fn remember_checker_ctx(core: &Core, idx: usize, n_ctx: i64) {
    let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
    let dc = st.get("double_check").clone();
    let mut list = checkers_of(&dc);
    if let Some(c) = list.get_mut(idx) {
        c.set("num_ctx", n_ctx);
        if let Some(d) = st.get_mut("double_check") {
            d.set("checkers", Json::Arr(list));
        }
    }
    drop(st);
    core.save_settings();
}

/// Спорная ли работа после основной модели (тогда её смотрят остальные модели):
/// оценка на границе (3,5; 4,4…), модель не уверена насчёт ИИ или есть подозрение на ИИ.
/// None — оценка однозначная.
pub fn disputed(core: &Core, wid: &str) -> Option<String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let o = ws.outcomes.get(wid)?;
    let g = o.llm.get("grade").as_f64()?;
    let frac = g - g.floor();
    if (0.25..=0.75).contains(&frac) {
        return Some(format!(
            "оценка на границе: {}",
            crate::engine::core::fmt_grade(g)
        ));
    }
    let conf = o.llm.get("ai_confidence").as_f64().unwrap_or(0.0);
    let conf = if conf > 1.0 { conf / 100.0 } else { conf };
    if o.llm.get("ai_detected").bool_or(false) || (0.35..0.8).contains(&conf) {
        return Some("модель сомневается насчёт ИИ".into());
    }
    if !o.ai_suspect.is_null() && !o.ai_suspect.get("content_grade").is_null() {
        return Some("есть признаки ИИ".into());
    }
    None
}

pub(super) fn second_opinion(
    core: &Arc<Core>,
    p: &Provider,
    wid: &str,
    tag: &str,
    no: usize,
    of: usize,
) -> Result<Option<i64>, String> {
    emit_progress(
        core,
        wid,
        "running",
        "second",
        &format!("Проверка моделью {} из {}: {}", no, of, p.model),
    );
    let checks = core
        .ws
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .outcomes
        .get(wid)
        .map(|o| o.llm.get("subject_check").clone())
        .unwrap_or_default();
    let client = McpClient::with_checks(core.clone(), tag, wid, checks);
    client.initialize()?;
    let (j, learned) = direct_verdict(core, &client, p, wid, false)?;
    core.attach_second_opinion(wid, &j, &format!("{} ({})", p.model, p.name));
    Ok(learned)
}
