//! Пробный прогон: сравнение моделей без перезаписи результата преподавателя.
use super::{
    active_provider, detect_run_context, direct_verdict, emit_progress, Arc, AtomicBool, Core,
    Json, McpClient, Ordering, CURRENT, STOPPED,
};
use std::time::Instant;

pub static TRIAL: AtomicBool = AtomicBool::new(false);

/// Работы для пробного прогона: уже оценённые, сначала с оценкой преподавателя, с разными
/// оценками (от «2» до «5»), разных вариантов.
pub fn trial_pick(core: &Core, n: usize) -> Vec<String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut cands: Vec<(bool, f64, String, String)> = ws
        .works
        .iter()
        .filter_map(|w| {
            let o = ws.outcomes.get(&w.id)?;
            if o.status != "done" || o.llm.is_null() || w.visible.trim().is_empty() {
                return None;
            }
            let g = o.final_grade()?;
            Some((
                o.override_grade.is_some(),
                g,
                w.assignment.clone().unwrap_or_default(),
                w.id.clone(),
            ))
        })
        .collect();
    // преподаватель проверил сам — такие работы лучше всего показывают, можно ли модели доверять
    cands.sort_by_key(|row| std::cmp::Reverse(row.0));
    let mut out: Vec<String> = Vec::new();
    let mut grades: Vec<i64> = Vec::new();
    // сначала по одной работе на каждую оценку, потом остальные
    for pass in 0..2 {
        for c in &cands {
            if out.len() >= n {
                break;
            }
            let g = c.1.round() as i64;
            if out.contains(&c.3) || (pass == 0 && grades.contains(&g)) {
                continue;
            }
            grades.push(g);
            out.push(c.3.clone());
        }
    }
    out
}

/// Пробный прогон: те же работы проверяются текущей моделью заново, но результат не
/// сохраняется — только сравнивается с прежней оценкой (и оценкой преподавателя).
/// События: trial_progress {i, n, name}, trial_done {rows, model, error?}.
pub fn trial(core: Arc<Core>, ids: Vec<String>) {
    let done = |rows: Vec<Json>, model: &str, err: &str| {
        (core.emit)(
            "trial_done",
            Json::obj()
                .with("rows", Json::Arr(rows))
                .with("model", model)
                .with("error", err)
                .to_string(),
        );
    };
    let Some(mut p) = active_provider(&core) else {
        TRIAL.store(false, Ordering::SeqCst);
        return done(vec![], "", "Не выбрана нейросеть");
    };
    let other = match crate::engine::course_assist::ab(&core, &p) {
        Ok(p) => p,
        Err(e) => {
            TRIAL.store(false, Ordering::SeqCst);
            return done(vec![], &p.model, &e);
        }
    };
    if let Some(n) = detect_run_context(&core, &p) {
        p.num_ctx = n;
    }
    let mut rows = Vec::new();
    let n = ids.len();
    for (i, wid) in ids.iter().enumerate() {
        if core.cancel.load(Ordering::SeqCst) {
            break;
        }
        let (name, before, old_grade, teacher, old_model) = {
            let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            let Some(w) = ws.works.iter().find(|w| &w.id == wid) else {
                continue;
            };
            let o = ws.outcomes.get(wid).cloned().unwrap_or_default();
            let name = if w.student.is_empty() {
                w.name.clone()
            } else {
                w.student.clone()
            };
            (name, o.clone(), o.grade, o.override_grade, o.model.clone())
        };
        (core.emit)(
            "trial_progress",
            Json::obj()
                .with("i", i + 1)
                .with("n", n)
                .with("name", name.as_str())
                .to_string(),
        );
        let t0 = Instant::now();
        CURRENT.with(|c| *c.borrow_mut() = wid.clone());
        let r = (|| -> Result<f64, String> {
            let client = McpClient::for_work(core.clone(), "пробный прогон", wid);
            client.initialize()?;
            let (j, _) = direct_verdict(&core, &client, &p, wid, true)?;
            crate::engine::mcp::preview_grade(&core, wid, &j, client.checks())
        })();
        let second = other.as_ref().map(|model| {
            (|| -> Result<f64, String> {
                let client = McpClient::for_work(core.clone(), "A/B", wid);
                client.initialize()?;
                let (j, _) = direct_verdict(&core, &client, model, wid, false)?;
                crate::engine::mcp::preview_grade(&core, wid, &j, client.checks())
            })()
        });
        CURRENT.with(|c| c.borrow_mut().clear());
        // прогон ничего не меняет: состояние работы — как было (правки преподавателя за это время — сохраняются)
        {
            let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(o) = ws.outcomes.get_mut(wid) {
                o.status = before.status.clone();
                o.phase = before.phase.clone();
                o.message = before.message.clone();
                o.log = before.log.clone();
                o.tokens_in = before.tokens_in;
                o.tokens_out = before.tokens_out;
            }
        }
        emit_progress(&core, wid, &before.status, &before.phase, "");
        let mut row = Json::obj()
            .with("id", wid.as_str())
            .with("name", name.as_str())
            .with("secs", (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0)
            .with("old_model", old_model.as_str());
        if let Some(g) = old_grade {
            row.set("old", g);
        }
        if let Some(t) = teacher {
            row.set("teacher", t);
        }
        match r {
            Ok(g) => row.set("new", g),
            Err(e) if e == STOPPED => break,
            Err(e) => row.set("error", e.as_str()),
        }
        if let (Some(model), Some(result)) = (&other, second) {
            row.set("ab_model", &model.model);
            match result {
                Ok(g) => row.set("ab_grade", g),
                Err(_) => row.set("ab_error", true),
            }
        }
        rows.push(row);
    }
    core.save_session();
    TRIAL.store(false, Ordering::SeqCst);
    done(rows, &p.model, "");
}
