//! Pending teacher edits are NOT grades. Keep a separate, profile-local, sealed
//! file; no draft is loaded across a source/identity/manual-grade revision.
use super::{
    core::{Core, Work, Workspace},
    json::{self, Json},
    operations::digest,
    vault,
};
use std::path::Path;
const FILE: &str = "review-drafts.json";
const MAX: u64 = 24 * 1024 * 1024;

fn msg(core: &Core, ru: &str, en: &str) -> String {
    if core.settings().get("ui_language").as_str() == Some("en") {
        en.into()
    } else {
        ru.into()
    }
}
fn scope(core: &Core, ws: &Workspace, w: &Work) -> String {
    let (authors, known) = core.authors(ws, w);
    let mut data = Json::obj()
        .with("submission", &w.submission_id)
        .with("revision", &w.revision)
        .with("group", &w.group)
        .with("semester", &w.semester)
        .with("authors", authors)
        .with("known", known)
        .with("assignment", core.set_for_work(ws, w).map(|s| s.id.clone()))
        .with("note", w.free_note.clone());
    if let Some(o) = ws.outcomes.get(&w.id) {
        data.set("grade", o.override_grade);
        data.set("comment", &o.override_comment);
        data.set("violation", &o.override_violation);
        data.set("final_grade", o.final_grade());
        data.set("checked_at", o.checked_at);
    }
    digest(data.to_string().as_bytes())
}
fn load(path: &Path) -> Result<Json, String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Json::obj()),
        Ok(m) if m.is_file() && m.len() <= MAX + 64 => {}
        _ => return Err("Review drafts file is unavailable or too large.".into()),
    }
    if path.parent().is_some_and(vault::is_on_in) {
        use std::io::Read;
        let mut signature = [0u8; 4];
        std::fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut signature))
            .map_err(|e| e.to_string())?;
        if !vault::is_sealed(&signature) {
            return Err(
                "Encrypted profile contains an unencrypted draft file. Finish vault migration."
                    .into(),
            );
        }
    }
    let text = vault::read_to_string(path).map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX {
        return Err("Review drafts storage limit reached.".into());
    }
    let data = json::parse(&text)?;
    if !matches!(data, Json::Obj(_)) {
        return Err("Invalid review drafts file.".into());
    }
    Ok(data)
}
fn save(path: &Path, rows: &Json) -> Result<(), String> {
    let b = rows.to_string();
    if b.len() as u64 > MAX {
        return Err("Review drafts storage limit reached.".into());
    }
    vault::write_sealed_atomic(path, b.as_bytes()).map_err(|e| e.to_string())
}
fn version(row: &Json) -> String {
    if row.is_null() {
        String::new()
    } else {
        digest(row.to_string().as_bytes())
    }
}
fn validated(p: &Json) -> Option<Json> {
    let preset = p.get("preset");
    if !preset.is_null()
        && !preset.as_f64().is_some_and(|v| {
            (2.0..=5.0).contains(&v) && (v * 100.0 - (v * 100.0).round()).abs() < 1e-8
        })
    {
        return None;
    }
    let exact = p.get("exact").as_str()?;
    let comment = p.get("comment").as_str()?;
    let violation = p.get("violation").as_str()?;
    if exact.len() > 256
        || comment.len() > 80_000
        || !matches!(violation, "" | "none" | "ai" | "plagiarism")
    {
        return None;
    }
    Some(
        Json::obj()
            .with("preset", preset.clone())
            .with("exact", exact)
            .with("custom", p.get("custom").as_bool()?)
            .with("explicit", p.get("explicit").as_bool()?)
            .with("comment", comment)
            .with("violation", violation),
    )
}
pub(super) fn handle(core: &Core, method: &str, p: &Json) -> Result<Json, String> {
    core.ensure_loaded()?;
    if !core.checking_enabled() {
        return Err(msg(
            core,
            "Черновики доступны в модуле проверки.",
            "Drafts are available in the grading module.",
        ));
    }
    let id = p.get("id").str_or("");
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let work = ws
        .works
        .iter()
        .find(|w| w.id == id)
        .ok_or_else(|| msg(core, "Работа не найдена.", "Submission not found."))?;
    let key = work.submission_id.clone();
    if key.is_empty() || work.revision.is_empty() {
        return Err(msg(
            core,
            "Не удалось определить версию работы.",
            "Cannot identify the submission revision.",
        ));
    }
    let current = scope(core, &ws, work);
    let path = core.data_dir.join(FILE);
    let mut rows = load(&path).map_err(|_| {
        msg(
            core,
            "Не удалось прочитать черновики. Данные не перезаписаны.",
            "Could not read review drafts. No data was overwritten.",
        )
    })?;
    let previous = rows.get(&key);
    let v = version(previous);
    let same = previous.get("scope").as_str() == Some(current.as_str());
    match method {
        "review_draft_get" => {
            if p.get("review_token").as_str()
                != Some(super::feedback::card_token(core, &ws, work).as_str())
            {
                return Err(msg(
                    core,
                    "Карточка изменилась. Откройте её заново.",
                    "The review changed. Reopen the submission.",
                ));
            }
            return Ok(Json::obj()
                .with("scope", current)
                .with("version", v)
                .with("stored_scope", previous.get("scope").str_or(""))
                .with("stale", !previous.is_null() && !same)
                .with(
                    "draft",
                    if same {
                        previous.get("draft").clone()
                    } else {
                        Json::Null
                    },
                ));
        }
        "review_draft_set" => {
            if p.get("scope").as_str() != Some(current.as_str())
                || p.get("version").as_str() != Some(v.as_str())
            {
                return Err(msg(
                    core,
                    "Черновик или версия работы изменились. Откройте карточку заново.",
                    "The draft or submission changed. Reopen the review.",
                ));
            }
            let draft = validated(p.get("draft")).ok_or_else(|| {
                msg(
                    core,
                    "Некорректный или слишком большой черновик.",
                    "Invalid or oversized draft.",
                )
            })?;
            rows.set(
                &key,
                Json::obj().with("scope", current).with("draft", draft),
            );
        }
        "review_draft_clear" => {
            // A successful explicit grade changes the manual baseline. Allow clearing
            // only the precise older draft the same submission actually owned.
            if p.get("scope").as_str() != previous.get("scope").as_str()
                || p.get("version").as_str() != Some(v.as_str())
            {
                return Err(msg(
                    core,
                    "Черновик изменился и не удалён.",
                    "The draft has changed and was not discarded.",
                ));
            }
            rows.remove(&key);
        }
        _ => return Err("Unknown draft action".into()),
    }
    save(&path, &rows).map_err(|_| {
        msg(
            core,
            "Черновик не сохранён. Проверьте свободное место и права доступа.",
            "Draft not saved. Check free disk space and permissions.",
        )
    })?;
    Ok(Json::obj().with("version", version(rows.get(&key))))
}

// Removal permanently removes pending edits for the deleted submission as well.
// Never run while data is locked or during a read-only operation preview.
pub(super) fn prune(core: &Core) {
    if core.preview_only || !core.checking_enabled() || core.ensure_loaded().is_err() {
        return;
    }
    let path = core.data_dir.join(FILE);
    if !path.is_file() {
        return;
    }
    let Ok(mut rows) = load(&path) else {
        return;
    };
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let remove: Vec<_> = rows
        .as_obj()
        .iter()
        .filter(|(id, _)| !ws.works.iter().any(|w| w.submission_id == *id))
        .map(|(id, _)| id.clone())
        .collect();
    if remove.is_empty() {
        return;
    }
    for id in remove {
        rows.remove(&id);
    }
    if save(&path, &rows).is_err() {
        core.log("Не удалось удалить черновики удалённых работ.");
    }
}

// Portable drafts are optional, always in an encrypted transfer package and
// independent of confirmed grades. A scope digest contains the source revision
// and manual context, *not* a machine-local path or runtime ID.
const UNDO_IMPORT: &str = "review-drafts-import-v1.json";
fn hash_key(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn bad_package() -> String {
    "Некорректный раздел черновиков / Invalid review drafts section".into()
}
pub(super) fn portable_validate(bytes: &[u8]) -> Result<Json, String> {
    if bytes.len() as u64 > MAX {
        return Err(bad_package());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| bad_package())?;
    let parsed = json::parse(text).map_err(|_| bad_package())?;
    if !matches!(parsed, Json::Obj(_)) {
        return Err(bad_package());
    }
    let mut clean = Json::obj();
    let mut seen = std::collections::HashSet::new();
    for (id, row) in parsed.as_obj() {
        let key = row.get("scope").str_or("");
        if !hash_key(id) || !hash_key(&key) || !seen.insert(id) || row.as_obj().len() != 2 {
            return Err(bad_package());
        }
        let draft = validated(row.get("draft")).ok_or_else(bad_package)?;
        clean.set(id, Json::obj().with("scope", key).with("draft", draft));
    }
    Ok(clean)
}
fn unique<'a>(ws: &'a Workspace, id: &str) -> Option<&'a Work> {
    let mut matches = ws.works.iter().filter(|w| w.submission_id == id);
    let work = matches.next()?;
    matches.next().is_none().then_some(work)
}
pub(super) fn portable_export(core: &Core) -> Result<Json, String> {
    core.ensure_loaded()?;
    let rows = load(&core.data_dir.join(FILE))?;
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut result = Json::obj();
    for (id, row) in rows.as_obj() {
        let Some(work) = unique(&ws, id) else {
            continue;
        };
        if row.get("scope").as_str() != Some(scope(core, &ws, work).as_str())
            || work.require_current().is_err()
        {
            continue;
        }
        if let Some(draft) = validated(row.get("draft")) {
            result.set(
                id,
                Json::obj()
                    .with("scope", row.get("scope").clone())
                    .with("draft", draft),
            );
        }
    }
    portable_validate(result.to_string().as_bytes())
}
pub(super) fn portable_destination(core: &Core) -> Result<(), String> {
    load(&core.data_dir.join(FILE)).map(|_| ())
}
pub(super) fn portable_import(
    core: &Core,
    incoming: &Json,
    record_undo: bool,
) -> Result<(usize, usize), String> {
    core.ensure_loaded()?;
    let path = core.data_dir.join(FILE);
    let mut rows = load(&path)?;
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut added = Json::obj();
    for (id, row) in incoming.as_obj() {
        // Never overwrite an existing local draft, even if stale or identical.
        if rows.as_obj().iter().any(|(key, _)| key == id) {
            continue;
        }
        let Some(work) = unique(&ws, id) else {
            continue;
        };
        if row.get("scope").as_str() != Some(scope(core, &ws, work).as_str())
            || work.require_current().is_err()
        {
            continue;
        }
        rows.set(id, row.clone());
        added.set(id, version(row));
    }
    let count = added.as_obj().len();
    if count > 0 {
        // Record only digests of the rows being added. Undo may remove them only
        // if still untouched; it never replaces later edits or local drafts.
        if record_undo {
            vault::write_sealed_atomic(
                &core.data_dir.join("undo").join(UNDO_IMPORT),
                added.to_string().as_bytes(),
            )
            .map_err(|e| e.to_string())?;
        }
        save(&path, &rows)?;
    }
    Ok((count, incoming.as_obj().len().saturating_sub(count)))
}
fn undo_manifest(dir: &Path) -> Result<Option<Json>, String> {
    let path = dir.join(UNDO_IMPORT);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= MAX + 64 => {}
        _ => return Err(bad_package()),
    }
    let doc = json::parse(&vault::read_to_string(path).map_err(|e| e.to_string())?)?;
    let mut seen = std::collections::HashSet::new();
    if !matches!(doc, Json::Obj(_))
        || doc.as_obj().iter().any(|(key, v)| {
            !hash_key(key) || !seen.insert(key) || !v.as_str().is_some_and(hash_key)
        })
    {
        return Err(bad_package());
    }
    Ok(Some(doc))
}
pub(super) fn check_import_undo(core: &Core, dir: &Path) -> Result<(), String> {
    if undo_manifest(dir)?.is_some() {
        portable_destination(core)?;
    }
    Ok(())
}
pub(super) fn restore_import_undo(core: &Core, dir: &Path) -> Result<(), String> {
    let Some(added) = undo_manifest(dir)? else {
        return Ok(());
    };
    let path = core.data_dir.join(FILE);
    let mut rows = load(&path)?;
    let mut changed = false;
    for (id, v) in added.as_obj() {
        if v.as_str() == Some(version(rows.get(id)).as_str()) {
            rows.remove(id);
            changed = true;
        }
    }
    if changed {
        save(&path, &rows)?;
    }
    Ok(())
}
