//! Optional, ephemeral semantic comparison. No provider settings, grade
//! objects, LLM prompts, archives, or persistent vector store are involved.
use super::{
    core::{Core, Work, Workspace},
    http::StdHttp,
    json::{self, Json},
};
use std::{
    collections::HashSet,
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};
const MAX_WORKS: usize = 24;
const MAX_INPUTS: usize = MAX_WORKS * 3;
const MAX_DIM: usize = 4096;
const MAX_WIRE: usize = 4 * 1024 * 1024;
type Registry = std::collections::HashMap<std::path::PathBuf, std::sync::Arc<AtomicBool>>;
fn registry() -> &'static Mutex<Registry> {
    static R: std::sync::OnceLock<Mutex<Registry>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(Registry::new()))
}
pub(super) fn busy(core: &Core) -> bool {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&core.data_dir)
}
pub(super) fn invalidate(core: &Core) {
    if let Some(token) = registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&core.data_dir)
    {
        token.store(true, std::sync::atomic::Ordering::Release);
    }
}
struct Lease<'a>(&'a Core);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0.data_dir);
    }
}
fn occupied(core: &Core) -> bool {
    core.running.load(std::sync::atomic::Ordering::Acquire)
        || super::grader::TRIAL.load(std::sync::atomic::Ordering::Acquire)
        || super::chat::busy(core)
        || super::validation::busy(core)
}
fn reserve(core: &Core) -> Result<Lease<'_>, String> {
    // Same short transition as the grade/chat launch, never held during model
    // I/O. Journal edits and vault locking remain available throughout.
    let _transition = core
        .run_transition
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    core.ensure_loaded()?;
    if !core.checking_enabled() {
        return Err("Откройте модуль проверки / Open the grading workspace".into());
    }
    if occupied(core) {
        return Err("Модель занята проверкой, чатом или валидацией / The model is busy grading, chatting or validating".into());
    }
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    if r.contains_key(&core.data_dir) {
        return Err("Сравнение уже идёт / A comparison is already running".into());
    }
    r.insert(
        core.data_dir.clone(),
        std::sync::Arc::new(AtomicBool::new(false)),
    );
    Ok(Lease(core))
}
/// Other explicitly requested local model helpers use the same per-profile lane.
pub(super) fn exclusive<T>(
    core: &Core,
    f: impl FnOnce(&AtomicBool) -> Result<T, String>,
) -> Result<T, String> {
    let _lease = reserve(core).map_err(|e| localized(core, e))?;
    let token = registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&core.data_dir)
        .cloned()
        .ok_or("Comparison cancelled")?;
    let result = f(&token);
    if token.load(std::sync::atomic::Ordering::Acquire) || core.ensure_loaded().is_err() {
        return Err(language(
            core,
            "Локальный запрос отменён.",
            "Local request cancelled.",
        ));
    }
    result
}
/// Select a single localized message. Inputs to this helper are application
/// messages, never model output, file contents or names.
pub(super) fn language(core: &Core, ru: &str, en: &str) -> String {
    if core.settings().get("ui_language").as_str() == Some("en") {
        en.into()
    } else {
        ru.into()
    }
}
fn localized(core: &Core, s: String) -> String {
    if let Some((ru, en)) = s.split_once(" / ") {
        return language(core, ru, en);
    }
    let (ru, en) = match s.as_str() {
        "Invalid embedding dimensions"
        | "Inconsistent embedding dimensions"
        | "Invalid embedding number"
        | "Empty embedding vector" => (
            "Ollama вернул некорректный вектор. Результат не рассчитан.",
            "Ollama returned an invalid embedding. No similarity was calculated.",
        ),
        "Ollama returned unexpected embedding metadata" => (
            "Ответ Ollama не соответствует выбранной модели или числу фрагментов.",
            "The Ollama response does not match the model or the number of excerpts.",
        ),
        "Too many chunks" => ("Слишком много фрагментов.", "Too many excerpts."),
        "Сначала откройте хранилище и восстановите сессию." => {
            (
                "Сначала откройте хранилище и восстановите сессию.",
                "Unlock the profile and restore the session first.",
            )
        }
        "Unknown operation" | "Invalid local operation" => (
            "Неизвестная операция локального сравнения.",
            "Unknown comparison operation.",
        ),
        _ => return s,
    };
    language(core, ru, en)
}
type Res<T> = Result<T, String>;
type Call<'a> = dyn Fn(&str, Option<Json>, u64) -> Res<Json> + 'a;

fn local_at(path: &str, body: Option<Json>, seconds: u64, cancel: &AtomicBool) -> Res<Json> {
    // Only the three fixed Ollama endpoints are reachable. Numeric IP and
    // StdHttp bypass system/HTTP proxies and never follow a redirect.
    if !matches!(path, "/api/tags" | "/api/show" | "/api/embed") {
        return Err("Invalid local operation".into());
    }
    let body = body.map(|j| j.to_string());
    let r=StdHttp::bounded_request(if body.is_some(){"POST"}else{"GET"},
        &format!("http://127.0.0.1:11434{path}"),&[("Content-Type".into(),"application/json".into())],
        body.as_deref(),seconds,cancel,MAX_WIRE)
        .map_err(|_|"Локальный Ollama недоступен или превысил лимит ответа / Local Ollama is unavailable or exceeded the response limit".to_owned())?;
    if r.status != 200 {
        return Err(format!(
            "Локальный Ollama: HTTP {0}. / Local Ollama: HTTP {0}.",
            r.status
        ));
    }
    json::parse(&r.body)
        .map_err(|_| "Некорректный ответ Ollama / Invalid Ollama response".to_owned())
}
fn remote(j: &Json) -> bool {
    ["remote_model", "remote_host", "remote_url"]
        .iter()
        .any(|k| j.get(k).as_str().is_some_and(|s| !s.trim().is_empty()))
}
fn installed(call: &Call) -> Res<Vec<(String, String)>> {
    let tags = call("/api/tags", None, 3)?;
    let mut list = Vec::new();
    for m in tags.get("models").as_arr().iter().take(256) {
        let name = m.get("name").str_or("");
        let digest = m.get("digest").str_or("");
        let hash = digest.strip_prefix("sha256:").unwrap_or(&digest);
        if super::localsrv::valid_model(&name)
            && !name.to_ascii_lowercase().contains("cloud")
            && !remote(m)
            && !remote(m.get("details"))
            && m.get("details").get("format").as_str() == Some("gguf")
            && m.get("size").i64_or(0) > 1024 * 1024
            && hash.len() == 64
            && hash.bytes().all(|c| c.is_ascii_hexdigit())
        {
            list.push((name, digest));
        }
    }
    // Discover embedding-like names first, but accept custom local aliases if
    // Ollama confirms their actual capability. Never pull/load to probe them.
    list.sort_by_key(|(n, _)| (!n.to_lowercase().contains("embed"), n.clone()));
    Ok(list)
}
fn verified(call: &Call, name: &str) -> Res<bool> {
    let s = call("/api/show", Some(Json::obj().with("model", name)), 4)?;
    Ok(!remote(&s)
        && !remote(s.get("details"))
        && s.get("details").get("format").as_str() == Some("gguf")
        && s.get("model_info")
            .get("general.architecture")
            .as_str()
            .is_some_and(|s| !s.is_empty())
        && s.get("capabilities")
            .as_arr()
            .iter()
            .any(|c| c.as_str() == Some("embedding")))
}
fn models(call: &Call) -> Res<Json> {
    let start = Instant::now();
    let local = installed(call)?;
    let count = local.len();
    let mut inspected = 0usize;
    let mut out = Json::arr();
    for (name, digest) in local.into_iter().take(40) {
        if start.elapsed() > Duration::from_secs(12) {
            break;
        }
        inspected += 1;
        if verified(call, &name).unwrap_or(false) {
            out.push(Json::obj().with("name", name).with("digest", digest));
        }
    }
    Ok(Json::obj()
        .with("models", out)
        .with("partial", inspected < count))
}

fn words(line: &str) -> String {
    line.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
fn chunks(text: &str, prompts: &HashSet<String>) -> (Vec<String>, bool) {
    // Visible prose only, no hidden markers, journal, page images or paths.
    // Budget splitting by Unicode characters keeps Cyrillic words intact.
    let mut chunks = Vec::new();
    let mut buf = Vec::new();
    let mut len = 0;
    let mut total = 0;
    let mut truncated = false;
    let bounded: String = text.chars().take(32769).collect();
    if bounded.chars().count() > 32768 {
        truncated = true
    }
    'outer: for line in bounded.lines() {
        let line = line.trim();
        if line.is_empty() || line.contains('\t') || prompts.contains(&words(line)) {
            continue;
        }
        for token in line.split_whitespace() {
            if token.contains('@')
                || token.contains("://")
                || token.contains('\\')
                || token.starts_with('/')
            {
                continue;
            }
            let n = token.chars().count();
            if n > 80 || !token.chars().any(|c| c.is_alphabetic()) {
                continue;
            }
            if len + n + 1 > 900 && !buf.is_empty() {
                chunks.push(buf.join(" "));
                buf.clear();
                len = 0;
                if chunks.len() == 3 {
                    truncated = true;
                    break 'outer;
                }
            }
            buf.push(token);
            len += n + 1;
            total += 1;
        }
    }
    if !buf.is_empty() {
        chunks.push(buf.join(" "));
    }
    if total < 25
        || chunks
            .iter()
            .map(|s| s.chars().filter(|c| c.is_alphabetic()).count())
            .sum::<usize>()
            < 110
    {
        chunks.clear()
    }
    (chunks, truncated)
}
#[derive(Clone, PartialEq)]
struct Candidate {
    id: String,
    revision: String,
    label: String,
    author: String,
    author_id: String,
    submission_id: String,
    data: Vec<String>,
    cut: bool,
}
#[derive(PartialEq)]
struct Group {
    group: String,
    assignment: String,
    term: String,
    items: Vec<Candidate>,
    skipped: usize,
}
fn fixed_set<'a>(ws: &'a Workspace, w: &Work) -> Option<&'a super::assign::AssignmentSet> {
    let picked = w.assignment.as_deref()?.trim();
    if picked.is_empty() || w.free_check() {
        return None;
    }
    let mut by_id = ws
        .sets
        .iter()
        .filter(|s| s.semester == w.semester && s.id == picked);
    if let Some(first) = by_id.next() {
        return by_id.next().is_none().then_some(first);
    }
    // A legacy short code is accepted only when it is unambiguous in the
    // semester and explicitly scoped to this group or to everyone.
    let mut by_code = ws.sets.iter().filter(|s| {
        s.semester == w.semester && s.code == picked && (s.scope.is_empty() || s.scope == w.group)
    });
    let first = by_code.next()?;
    by_code.next().is_none().then_some(first)
}
fn candidate(w: &Work, prompts: &HashSet<String>) -> Option<Candidate> {
    let prose = |p: &str| {
        matches!(
            super::core::ext_of(p).as_str(),
            "txt" | "md" | "docx" | "doc" | "odt" | "rtf" | "pdf"
        )
    };
    if !w.unavailable.is_empty()
        || w.needs_pdf
        || !w.pending_pdf.is_empty()
        || w.revision.is_empty()
        || !prose(&w.path)
        || w.sources.iter().any(|s| !prose(s))
        || !w.xlsx.is_empty()
        || !w.extra_kinds.is_empty()
    {
        return None;
    }
    // Unknown inferred authors and team submissions are not individual,
    // confirmed evidence; do not compare one attempt with its own author.
    let who = match w.approved_authors.as_slice() {
        [] => w.student.trim(),
        [a] => a.name.trim(),
        _ => return None,
    };
    if who.is_empty() {
        return None;
    }
    let (data, cut) = chunks(w.comparison_source(), prompts);
    let who = words(who);
    if who.is_empty() {
        return None;
    }
    let author_id = w
        .approved_authors
        .first()
        .map(|a| a.id.clone())
        .unwrap_or_default();
    // The consent token also binds the visible excerpts and scope. Manual
    // text edits and reassignment can occur without a new on-disk revision.
    let fingerprint = Json::obj()
        .with("rev", &w.revision)
        .with("author", &who)
        .with("author_id", &author_id)
        .with("submission", &w.submission_id)
        .with("term", &w.semester)
        .with("group", &w.group)
        .with("assignment", w.assignment.as_deref().unwrap_or(""))
        .with("text", data.clone());
    let revision = super::vault::hex(&super::crypto::sha256(fingerprint.to_string().as_bytes()));
    (!data.is_empty()).then(|| Candidate {
        id: w.id.clone(),
        revision,
        label: w.name.clone(),
        author: who,
        author_id,
        submission_id: w.submission_id.clone(),
        data,
        cut,
    })
}
fn group(core: &Core, id: &str) -> Res<Group> {
    core.ensure_loaded()?;
    if !core.checking_enabled() {
        return Err("Откройте модуль проверки / Open the grading workspace".into());
    }
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let anchor = ws
        .works
        .iter()
        .find(|w| w.id == id)
        .ok_or("Работа не найдена / Submission not found")?;
    let set = fixed_set(&ws, anchor)
        .ok_or("Сначала привяжите работу к заданию / Assign a task to the submission first")?;
    if anchor.group.trim().is_empty() || anchor.semester.trim().is_empty() {
        return Err("Укажите группу и семестр работ / Set the group and semester first".into());
    }
    let mut prompts = HashSet::new();
    for v in set.variants.values().take(256) {
        for l in v.task_visible.lines().take(512) {
            if prompts.len() >= 4096 {
                break;
            }
            if (4..=1600).contains(&l.len()) {
                prompts.insert(words(l));
            }
        }
    }
    let mut g = Group {
        group: anchor.group.clone(),
        assignment: set.id.clone(),
        term: anchor.semester.clone(),
        items: Vec::new(),
        skipped: 0,
    };
    for w in std::iter::once(anchor).chain(ws.works.iter().filter(|w| w.id != id)) {
        if w.group != anchor.group
            || w.semester != anchor.semester
            || fixed_set(&ws, w).map(|s| s.id.as_str()) != Some(set.id.as_str())
        {
            continue;
        }
        if g.items.len() >= 128 {
            g.skipped += 1;
            continue;
        }
        if let Some(c) = candidate(w, &prompts) {
            g.items.push(c)
        } else {
            g.skipped += 1
        }
    }
    if !g.items.iter().any(|c| c.id == id) {
        return Err("Для работы нужен подтверждённый автор и достаточно видимого текста / A confirmed individual author and enough visible prose are required".into());
    }
    Ok(g)
}
fn plan(g: &Group, anchor: &str, blind: bool) -> Json {
    let mut authors = HashSet::new();
    if let Some(a) = g.items.iter().find(|c| c.id == anchor) {
        authors.insert(a.author.clone());
    }
    let mut count = 1;
    let rows = g
        .items
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let selected = c.id == anchor
                || count < MAX_WORKS && authors.insert(c.author.clone()) && {
                    count += 1;
                    true
                };
            Json::obj()
                .with("id", &c.id)
                .with(
                    "name",
                    if blind {
                        format!("#{:02}", i + 1)
                    } else {
                        c.label.clone()
                    },
                )
                .with("revision", &c.revision)
                .with("selected", selected)
                .with("truncated", c.cut)
        })
        .collect();
    Json::obj()
        .with("works", Json::Arr(rows))
        .with(
            "scope",
            Json::obj()
                .with("group", &g.group)
                .with("assignment", &g.assignment)
                .with("semester", &g.term),
        )
        .with("skipped", g.skipped)
        .with("max_works", MAX_WORKS)
}
fn normalized(mut v: Vec<f64>) -> Res<Vec<f64>> {
    if v.is_empty() || v.len() > MAX_DIM || v.iter().any(|x| !x.is_finite()) {
        return Err("Invalid embedding dimensions".into());
    }
    let max = v.iter().map(|x| x.abs()).fold(0., f64::max);
    if max == 0. {
        return Err("Empty embedding vector".into());
    }
    for x in &mut v {
        *x /= max;
    }
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    for x in &mut v {
        *x /= norm;
    }
    Ok(v)
}
fn run(core: &Core, p: &Json, call: &Call) -> Res<Json> {
    if p.get("confirmed").as_bool() != Some(true) {
        return Err("Подтвердите локальную обработку / Confirm local text processing".into());
    }
    let _active = reserve(core)?;
    let id = p.get("id").str_or("");
    let ids = p.get("work_ids").str_list();
    if p.get("work_ids")
        .as_arr()
        .iter()
        .any(|id| id.as_str().is_none())
        || !(2..=MAX_WORKS).contains(&ids.len())
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        || !ids.contains(&id)
    {
        return Err("Выберите от 2 до 24 разных работ / Select 2–24 distinct submissions".into());
    }
    let g = group(core, &id)?;
    let selected = |g: &Group| -> Res<Vec<Candidate>> {
        let mut authors = HashSet::new();
        let mut identities = HashSet::new();
        let mut submissions = HashSet::new();
        ids.iter().map(|id|{
            let c=g.items.iter().find(|c|c.id==*id).ok_or("Состав группы или задания изменился / Scope changed")?;
            if !authors.insert(&c.author) || (!c.author_id.is_empty()&&!identities.insert(&c.author_id)) ||
                (!c.submission_id.is_empty()&&!submissions.insert(&c.submission_id)) || p.get("revisions").get(id).as_str()!=Some(&c.revision){return Err("Выберите разные авторства и актуальные попытки / Select distinct authors and current revisions".into())}
            Ok(c.clone())
        }).collect()
    };
    let rows = selected(&g)?;
    let model = p.get("model").str_or("");
    let digest = p.get("digest").str_or("");
    if !installed(call)?.contains(&(model.clone(), digest.clone())) || !verified(call, &model)? {
        return Err("Нужна установленная локальная embedding-модель с тем же digest / Select an installed local embedding model".into());
    }
    let same = || -> Res<()> {
        let next = group(core, &id)?;
        if g.group != next.group
            || g.term != next.term
            || g.assignment != next.assignment
            || selected(&next)? != rows
        {
            return Err("Работы изменились: откройте сравнение заново / Submissions changed; reopen comparison".into());
        }
        Ok(())
    };
    same()?;
    let inputs: Vec<String> = rows.iter().flat_map(|c| c.data.iter().cloned()).collect();
    let n = inputs.len();
    if n > MAX_INPUTS {
        return Err("Too many chunks".into());
    }
    let response = call(
        "/api/embed",
        Some(
            Json::obj()
                .with("model", &model)
                .with("input", inputs)
                .with("truncate", false)
                .with("keep_alive", "0s"),
        ),
        60,
    )?;
    if remote(&response)
        || response.get("model").as_str() != Some(&model)
        || response.get("embeddings").as_arr().len() != n
    {
        return Err("Ollama returned unexpected embedding metadata".into());
    }
    let mut vectors = Vec::new();
    let mut dim = 0;
    for row in response.get("embeddings").as_arr() {
        let raw = row.as_arr();
        if raw.is_empty() || raw.len() > MAX_DIM || dim != 0 && dim != raw.len() {
            return Err("Inconsistent embedding dimensions".into());
        }
        dim = raw.len();
        vectors.push(normalized(
            raw.iter()
                .map(|x| x.as_f64().ok_or("Invalid embedding number".to_owned()))
                .collect::<Res<_>>()?,
        )?);
    }
    let mut vectors = vectors.into_iter();
    let mut work = Vec::new();
    for c in &rows {
        let mut v = vec![0.; dim];
        for chunk in vectors.by_ref().take(c.data.len()) {
            for (x, y) in v.iter_mut().zip(chunk) {
                *x += y;
            }
        }
        work.push(normalized(v)?);
    }
    same()?;
    let mut pairs = Vec::new();
    for i in 0..rows.len() {
        for j in i + 1..rows.len() {
            let sim = work[i]
                .iter()
                .zip(&work[j])
                .map(|(a, b)| a * b)
                .sum::<f64>()
                .clamp(-1., 1.);
            pairs.push((
                sim,
                Json::obj()
                    .with("a", &rows[i].id)
                    .with("b", &rows[j].id)
                    .with("cosine", sim)
                    .with("percent", (100.0 * sim).round() as i64),
            ));
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(Json::obj()
        .with("pairs", Json::Arr(pairs.into_iter().map(|x| x.1).collect()))
        .with("model", model)
        .with("compared", rows.len())
        .with("chunks", n)
        .with("truncated", rows.iter().filter(|x| x.cut).count())
        .with("method", "cosine_mean_chunk_vectors"))
}
pub(super) fn handle(core: &Core, name: &str, p: &Json) -> Res<Json> {
    handle_inner(core, name, p).map_err(|s| localized(core, s))
}
fn handle_inner(core: &Core, name: &str, p: &Json) -> Res<Json> {
    core.ensure_loaded()?;
    if !core.checking_enabled() {
        return Err("Откройте модуль проверки / Open the grading workspace".into());
    }
    match name {
        "semantic_plan" => {
            let id = p.get("id").str_or("");
            Ok(plan(
                &group(core, &id)?,
                &id,
                core.settings().get("blind_review").bool_or(false),
            ))
        }
        "semantic_models" | "semantic_compare" => {
            let call = |path: &str, body: Option<Json>, secs: u64| {
                let token = registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&core.data_dir)
                    .cloned()
                    .ok_or("Сравнение прервано / Comparison cancelled")?;
                local_at(path, body, secs, &token)
            };
            if name == "semantic_models" {
                let _active = reserve(core)?;
                models(&call)
            } else {
                run(core, p, &call)
            }
        }
        _ => Err("Unknown operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, sync::Arc};
    fn text() -> String {
        "Обсудим наблюдения и запишем причины изменения результата для каждой независимой серии учебного эксперимента. ".repeat(4)
    }
    fn work(id: &str, who: &str) -> Work {
        Work {
            id: id.into(),
            student: who.into(),
            name: format!("отчёт {who}"),
            path: format!("/fixture/{id}.docx"),
            group: "Т-1".into(),
            semester: "term-1".into(),
            assignment: Some("set1".into()),
            submission_id: format!("submission-{id}"),
            revision: "rev1".into(),
            visible: text(),
            ..Default::default()
        }
    }
    fn core() -> (tempfile::TempDir, Arc<Core>) {
        let dir = tempfile::tempdir().unwrap();
        let c = Core::new(
            dir.path().to_owned(),
            Arc::new(StdHttp),
            Arc::new(|_, _| {}),
        );
        {
            let mut ws = c.ws.lock().unwrap();
            ws.sets.push(super::super::assign::AssignmentSet {
                id: "set1".into(),
                code: "ПР1".into(),
                semester: "term-1".into(),
                ..Default::default()
            });
            ws.works = vec![
                work("a", "Student One"),
                work("b", "Student Two"),
                work("retry", "Student One"),
                Work {
                    group: "other group".into(),
                    ..work("group", "Other")
                },
                Work {
                    semester: "term-2".into(),
                    ..work("term", "Other")
                },
                Work {
                    assignment: None,
                    ..work("unassigned", "Other")
                },
                Work {
                    path: "/fixture/sheet.xlsx".into(),
                    ..work("excel", "Other")
                },
                Work {
                    visible: "Да".into(),
                    ..work("short", "Other")
                },
            ];
        }
        (dir, c)
    }
    static TEST_SERIAL: Mutex<()> = Mutex::new(());
    const MODEL: &str = "nomic-embed-text:latest";
    fn tags() -> Json {
        Json::obj().with(
            "models",
            Json::Arr(vec![Json::obj()
                .with("name", MODEL)
                .with("digest", "e".repeat(64))
                .with("size", 100_000_000)
                .with("details", Json::obj().with("format", "gguf"))]),
        )
    }
    fn info() -> Json {
        Json::obj()
            .with("details", Json::obj().with("format", "gguf"))
            .with(
                "model_info",
                Json::obj().with("general.architecture", "nomic-bert"),
            )
            .with("capabilities", vec!["embedding".to_string()])
    }
    fn input(g: &Group, ids: &[&str]) -> Json {
        let mut rev = Json::obj();
        for c in &g.items {
            rev.set(&c.id, &c.revision);
        }
        Json::obj()
            .with("id", "a")
            .with(
                "work_ids",
                ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
            .with("revisions", rev)
            .with("model", MODEL)
            .with("digest", "e".repeat(64))
            .with("confirmed", true)
    }
    #[test]
    fn semantic_scope_visibility_and_consent_are_grading_independent() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (_d, c) = core();
        let g = group(&c, "a").unwrap();
        assert_eq!(
            g.items.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "retry"]
        );
        assert!(!plan(&g, "a", true).to_string().contains("Student"));
        let fired = RefCell::new(Vec::new());
        let provider = |path: &str, body: Option<Json>, _: u64| {
            fired.borrow_mut().push(path.to_owned());
            Ok(match path {
                "/api/tags" => tags(),
                "/api/show" => info(),
                "/api/embed" => {
                    let b = body.unwrap();
                    assert_eq!(b.get("model").as_str(), Some(MODEL));
                    assert!(!b.to_string().contains("Student"));
                    assert!(!b.to_string().contains("/fixture"));
                    assert!(b.get("truncate").as_bool() == Some(false));
                    Json::obj().with("model", MODEL).with(
                        "embeddings",
                        Json::Arr(
                            b.get("input")
                                .as_arr()
                                .iter()
                                .map(|_| Json::Arr(vec![3.0.into(), 4.0.into()]))
                                .collect(),
                        ),
                    )
                }
                _ => panic!("unexpected endpoint"),
            })
        };
        let p = input(&g, &["a", "b"]);
        let before = super::super::vault::read_to_string(c.data_dir.join("journal.json")).ok();
        for bad in [
            p.clone().with("confirmed", false),
            input(&g, &["a", "group"]),
            input(&g, &["a", "retry"]),
            input(&g, &["a", "a"]),
            p.clone().with("revisions", Json::obj()),
        ] {
            assert!(run(&c, &bad, &provider).is_err());
            assert!(fired.borrow().is_empty());
        }
        let result = run(&c, &p, &provider).unwrap();
        assert_eq!(
            fired.borrow().as_slice(),
            ["/api/tags", "/api/show", "/api/embed"]
        );
        assert_eq!(
            result.get("pairs").as_arr()[0].get("percent").i64_or(0),
            100
        );
        assert!(c.ws.lock().unwrap().outcomes.is_empty());
        assert_eq!(
            before,
            super::super::vault::read_to_string(c.data_dir.join("journal.json")).ok()
        );
        fired.borrow_mut().clear();
        c.ws.lock().unwrap().works[1]
            .visible
            .push_str("extra revision");
        assert!(run(&c, &p, &provider).is_err());
        assert!(fired.borrow().is_empty());
    }
    #[test]
    fn semantic_journal_mode_model_lane_and_language() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (_d, c) = core();
        let invoke =
            |method: &str, p: Json| super::super::api::dispatch(&c, method, &p.to_string());
        c.set_ui_language("en").unwrap();
        let en = invoke("semantic_plan", Json::obj().with("id", "missing")).unwrap_err();
        assert_eq!(en, "Submission not found");
        c.set_ui_language("ru").unwrap();
        assert_eq!(
            invoke("semantic_plan", Json::obj().with("id", "missing")).unwrap_err(),
            "Работа не найдена"
        );
        c.running.store(true, std::sync::atomic::Ordering::Release);
        assert!(
            invoke("semantic_compare", Json::obj().with("confirmed", true))
                .unwrap_err()
                .starts_with("Модель занята")
        );
        c.running.store(false, std::sync::atomic::Ordering::Release);
        {
            let _lease = reserve(&c).unwrap();
            for method in [
                "start_check",
                "resume_check",
                "trial_start",
                "validation_start",
                "chat_send",
            ] {
                assert_eq!(
                    invoke(method, Json::obj()).unwrap_err(),
                    "Дождитесь окончания локального сравнения текстов.",
                    "{method}"
                );
            }
            #[cfg(not(feature = "checking-only"))]
            assert!(invoke("journal_storage_status", Json::obj()).is_ok());
            #[cfg(feature = "checking-only")]
            assert!(invoke(
                "journal_roster",
                Json::obj()
                    .with("group", "QA")
                    .with("names", vec!["Synthetic Student".to_owned()])
            )
            .is_ok());
            let token = registry().lock().unwrap().get(&c.data_dir).unwrap().clone();
            invalidate(&c);
            assert!(token.load(std::sync::atomic::Ordering::Acquire));
        }
        assert!(!busy(&c));
        #[cfg(not(feature = "checking-only"))]
        {
            invoke("set_app_mode", Json::obj().with("app_mode", "journal")).unwrap();
            assert!(matches!(reserve(&c), Err(e) if e.starts_with("Откройте модуль")));
            for method in ["semantic_plan", "semantic_models", "semantic_compare"] {
                assert_eq!(
                    invoke(method, Json::obj()).unwrap_err(),
                    "Откройте модуль проверки"
                );
            }
        }
    }

    #[test]
    fn semantic_cloud_tags_chat_models_limits_and_invalid_vectors() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (_d, c) = core();
        let p = input(&group(&c, "a").unwrap(), &["a", "b"]);
        let fake = |path: &str, _: Option<Json>, _: u64| {
            Ok(match path {
                "/api/tags" => tags(),
                "/api/show" => info().with("remote_host", "ollama.com"),
                _ => panic!("must not send any excerpts"),
            })
        };
        assert!(models(&fake).unwrap().get("models").as_arr().is_empty());
        assert!(run(&c, &p, &fake).is_err());
        let no_cap = |path: &str, _: Option<Json>, _: u64| {
            Ok(if path == "/api/tags" {
                tags()
            } else {
                info().with("capabilities", vec!["completion".to_string()])
            })
        };
        assert!(run(&c, &p, &no_cap).is_err());
        let (v, cut) = chunks(&text().repeat(1000), &HashSet::new());
        assert!(cut);
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|s| s.chars().count() <= 900));
        assert!(normalized(vec![0., 0.]).is_err());
        assert!(normalized(vec![f64::NAN]).is_err());
        assert!(normalized(vec![1.; MAX_DIM + 1]).is_err());
    }
}
