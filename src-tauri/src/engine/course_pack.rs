//! Teaching material exchange. Never serialize the profile or replace active grading policy.
use super::*;
use std::io::Write;
use std::path::Path;
const RULES: &[&str] = &[
    "sections",
    "font",
    "size",
    "margin",
    "min_words",
    "min_pages",
    "title_page",
];
const MAX: usize = 6 * 1024 * 1024;
fn values(j: &Json, ks: &[&str]) -> Json {
    let mut x = Json::obj();
    for k in ks {
        if !j.get(k).is_null() {
            x.set(k, j.get(k).clone())
        }
    }
    x
}
pub(super) fn checked_rules(r: &Json) -> Result<(), String> {
    if !exact_keys(r, RULES)
        || (!r.get("font").is_null() && r.get("font").as_str().is_none())
        || (!r.get("title_page").is_null() && r.get("title_page").as_bool().is_none())
        || (!r.get("sections").is_null() && !matches!(r.get("sections"), Json::Arr(_)))
    {
        return Err("Invalid formatting rules".into());
    }
    super::super::document_review::validate(&Json::obj().with(
        "profiles",
        Json::Arr(vec![r.clone().with("assignment_id", "pack")]),
    ))
}
fn unique_tpl(raw: Json) -> Json {
    let id = identity(raw.clone());
    raw.with("id", id)
}
fn validate(pack: &Json) -> Result<(), String> {
    if !exact_keys(
        pack,
        &["format", "version", "template", "rules", "materials"],
    ) || pack.get("format").as_str() != Some("evalvium-course")
        || pack.get("version").as_f64() != Some(1.)
        || pack.to_string().len() > MAX
    {
        return Err("Invalid course pack or size limit exceeded".into());
    }
    checked_rules(pack.get("rules"))?;
    let t = pack.get("template");
    if !exact_keys(t, &["title", "prompt", "tags", "rubric"]) {
        return Err("Unknown template field".into());
    }
    let rubric = t.get("rubric");
    for (_, v) in rubric.get("scale").as_obj() {
        if v.as_f64().is_none() {
            return Err("Invalid rubric scale".into());
        }
    }
    for row in rubric.get("items").as_arr() {
        let cs = row.get("competencies");
        if !cs.is_null()
            && (!matches!(cs, Json::Arr(_))
                || cs.as_arr().len() > 100
                || cs
                    .as_arr()
                    .iter()
                    .any(|c| c.as_str().is_none_or(|s| s.chars().count() > 250)))
        {
            return Err("Invalid competency names".into());
        }
    }
    let Json::Arr(materials) = pack.get("materials") else {
        return Err("Invalid materials".into());
    };
    let mut docs = Vec::new();
    for m in materials {
        if !exact_keys(m, &["name", "pages"]) {
            return Err("Unknown material field".into());
        }
        let n = text(m.get("name"), 180)?;
        if n.contains(['/', ':', '\\']) {
            return Err("Use a material title, not a local path".into());
        }
        docs.push(unique_tpl(
            m.clone()
                .with("scope", "course-pack")
                .with("binding", "0".repeat(64)),
        ));
    }
    validate_portable(
        &Json::obj()
            .with("schema", 1)
            .with("library", Json::Arr(vec![unique_tpl(t.clone())]))
            .with("materials", Json::Arr(docs)),
    )
}
fn pack(core: &Core, d: &Json, p: &Json) -> Result<Json, String> {
    let s = scope(core, p)?;
    let st = core.settings();
    let title = text(p.get("title"), 100)?;
    let template = Json::obj()
        .with("title", title)
        .with("prompt", st.get("set_instructions").get(&s).str_or(""))
        .with("tags", Json::arr())
        .with("rubric", st.get("rubrics").get(&s).clone());
    let rule = st
        .get("document_review")
        .get("profiles")
        .as_arr()
        .iter()
        .find(|r| r.get("assignment_id").as_str() == Some(&s))
        .map(|r| values(r, RULES))
        .unwrap_or_else(Json::obj);
    let include = p.get("materials").bool_or(false);
    let binding = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        assignment_binding(
            ws.sets
                .iter()
                .find(|x| x.id == s)
                .ok_or("Select a current assignment")?,
        )
    };
    let docs = if include {
        d.get("materials")
            .as_arr()
            .iter()
            .filter(|x| {
                x.get("scope").as_str() == Some(&s) && x.get("binding").as_str() == Some(&binding)
            })
            .map(|x| values(x, &["name", "pages"]))
            .collect()
    } else {
        vec![]
    };
    let value = Json::obj()
        .with("format", "evalvium-course")
        .with("version", 1)
        .with("template", template)
        .with("rules", rule)
        .with("materials", Json::Arr(docs));
    validate(&value)?;
    Ok(value)
}
fn contents(x: &Json) -> Result<Vec<&Json>, String> {
    if x.get("format").as_str() != Some("evalvium-discipline") {
        validate(x)?;
        return Ok(vec![x]);
    }
    if !exact_keys(x, &["format", "version", "title", "units"])
        || x.get("version").as_f64() != Some(1.)
        || text(x.get("title"), 100).is_err()
        || !matches!(x.get("units"), Json::Arr(_))
        || x.to_string().len() > MAX
    {
        return Err("Invalid discipline pack".into());
    }
    let units = x.get("units").as_arr();
    if !(2..=20).contains(&units.len()) {
        return Err("Choose 2–20 assignments for a discipline pack".into());
    }
    let mut ids = BTreeSet::new();
    for unit in units {
        validate(unit)?;
        if !ids.insert(identity(unit.clone())) {
            return Err("Duplicate teaching unit".into());
        }
    }
    Ok(units.iter().collect())
}
fn make_export(core: &Core, d: &Json, p: &Json) -> Result<Json, String> {
    if p.get("units").is_null() {
        return pack(core, d, p);
    }
    let input = p.get("units").as_arr();
    if !(2..=20).contains(&input.len()) {
        return Err("Choose 2–20 assignments for a discipline pack".into());
    }
    let mut out = Vec::new();
    let mut scopes = BTreeSet::new();
    for unit in input {
        if !exact_keys(unit, &["scope", "title"]) || !scopes.insert(unit.get("scope").str_or("")) {
            return Err("Invalid or duplicate assignment".into());
        }
        out.push(pack(
            core,
            d,
            &unit
                .clone()
                .with("materials", p.get("materials").bool_or(false)),
        )?);
    }
    let x = Json::obj()
        .with("format", "evalvium-discipline")
        .with("version", 1)
        .with("title", text(p.get("title"), 100)?)
        .with("units", Json::Arr(out));
    contents(&x)?;
    Ok(x)
}
fn confirmed(p: &Json, pack: &Json) -> Result<(), String> {
    if !p.get("confirmed").bool_or(false)
        || p.get("digest").as_str() != Some(&identity(pack.clone()))
    {
        return Err("Confirm the unchanged preview of this course pack".into());
    }
    Ok(())
}
fn preview(pack: &Json) -> Json {
    Json::obj()
        .with("digest", identity(pack.clone()))
        .with("pack", pack.clone())
}
pub(super) fn handle(core: &Core, d: &mut Json, method: &str, p: &Json) -> Result<Json, String> {
    if matches!(
        method,
        "course_assist_pack_export_preview" | "course_assist_pack_save"
    ) {
        let x = make_export(core, d, p)?;
        if method == "course_assist_pack_export_preview" {
            return Ok(preview(&x));
        }
        confirmed(p, &x)?;
        let name = p.get("path").str_or("");
        let to = Path::new(&name);
        if !to.is_absolute()
            || !to
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.ends_with(".evalcourse.json"))
        {
            return Err("Choose a new .evalcourse.json outside the profile".into());
        }
        let parent = to
            .parent()
            .ok_or("Invalid output path")?
            .canonicalize()
            .map_err(|_| "Cannot open the destination folder")?;
        if parent.starts_with(
            core.data_dir
                .canonicalize()
                .map_err(|_| "Cannot open the profile")?,
        ) {
            return Err("Choose a folder outside the profile".into());
        }
        let mut f =
            tempfile::NamedTempFile::new_in(&parent).map_err(|_| "Cannot create course pack")?;
        f.write_all(x.to_string().as_bytes())
            .and_then(|_| f.as_file().sync_all())
            .map_err(|_| "Could not write course pack")?;
        f.persist_noclobber(parent.join(to.file_name().ok_or("Invalid output name")?))
            .map_err(|_| "Choose a new filename; existing files are not replaced")?;
        return Ok(Json::obj().with("saved", true));
    }
    let incoming = p.get("pack");
    let units = contents(incoming)?;
    if method == "course_assist_pack_inspect" {
        return Ok(preview(incoming));
    }
    if method != "course_assist_pack_import" {
        return Err("Unknown course-pack action".into());
    }
    confirmed(p, incoming)?;
    let targets = if units.len() == 1 {
        vec![scope(core, p)?]
    } else {
        let targets = p.get("targets").as_arr();
        if targets.len() != units.len() {
            return Err("Select a local assignment for each unit".into());
        }
        let mut unique = BTreeSet::new();
        let mut ids = Vec::new();
        for t in targets {
            let id = scope(core, &Json::obj().with("scope", t.clone()))?;
            if !unique.insert(id.clone()) {
                return Err("Choose a different target for each unit".into());
            }
            ids.push(id)
        }
        ids
    };
    let mut staged = d.clone();
    let mut count = 0;
    for (unit, id) in units.iter().zip(targets) {
        count += merge(core, &mut staged, unit, &id)?;
    }
    if count > 0 {
        write(core, &staged)?;
        *d = staged;
    }
    Ok(Json::obj().with("added", count))
}
fn merge(core: &Core, d: &mut Json, incoming: &Json, id: &str) -> Result<usize, String> {
    let binding = {
        let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
        assignment_binding(
            ws.sets
                .iter()
                .find(|x| x.id == id)
                .ok_or("Select a current assignment")?,
        )
    };
    let mut library = d.get("library").as_arr().to_vec();
    let mut documents = d.get("materials").as_arr().to_vec();
    let mut presets = d.get("rule_presets").as_arr().to_vec();
    let t = unique_tpl(incoming.get("template").clone());
    let r = unique_tpl(
        Json::obj()
            .with("title", t.get("title").clone())
            .with("rules", incoming.get("rules").clone()),
    );
    let mut added = 0;
    for (list, x, maximum) in [
        (&mut library, t, MAX_LIBRARY),
        (&mut presets, r, MAX_LIBRARY),
    ] {
        if !list.iter().any(|v| v.get("id") == x.get("id")) {
            if list.len() >= maximum {
                return Err("Course library is full".into());
            }
            list.push(x);
            added += 1;
        }
    }
    for m in incoming.get("materials").as_arr() {
        let doc = unique_tpl(
            m.clone()
                .with("scope", id)
                .with("binding", binding.as_str()),
        );
        if !documents.iter().any(|v| v.get("id") == doc.get("id")) {
            if documents.len() >= MAX_DOCS {
                return Err("Course material library is full".into());
            }
            documents.push(doc);
            added += 1;
        }
    }
    if added > 0 {
        d.set("materials", Json::Arr(documents));
        d.set("library", Json::Arr(library));
        d.set("rule_presets", Json::Arr(presets));
        // New material must never inherit existing course consent without review.
        let mut scopes = d.get("scopes").clone();
        scopes.remove(id);
        d.set("scopes", scopes);
        if d.to_string().len() > 12 * 1024 * 1024 {
            return Err("Course library exceeds size limit".into());
        }
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::Arc};
    fn fake(parent: &Path, name: &str) -> (Arc<Core>, String) {
        let dir = parent.join(name);
        fs::create_dir_all(&dir).unwrap();
        let task = dir.join("ПР1.txt");
        fs::write(
            &task,
            "Вариант 1\nSynthetic assignment: compare school attendance for each term.",
        )
        .unwrap();
        let c = Core::new(
            dir.clone(),
            Arc::new(super::super::super::http::StdHttp),
            Arc::new(|_, _| {}),
        );
        c.add_tasks_in(&[task.to_string_lossy().into_owned()], None, "QA", "1");
        let key = c.ws.lock().unwrap().sets[0].id.clone();
        (c, key)
    }
    #[test]
    fn multi_assignment_bundle_rejects_bad_mapping_without_partial_import() {
        let d = tempfile::tempdir().unwrap();
        let (a, a1) = fake(d.path(), "source");
        let (b, b1) = fake(d.path(), "destination");
        fn second(c: &Arc<Core>) -> String {
            let f = c.data_dir.join("ПР2.txt");
            std::fs::write(
                &f,
                "Вариант 2\nSynthetic second assignment with different requirements.",
            )
            .unwrap();
            c.add_tasks_in(&[f.to_string_lossy().to_string()], None, "QA", "1");
            let ws = c.ws.lock().unwrap();
            ws.sets.iter().find(|x| x.code == "ПР2").unwrap().id.clone()
        }
        let a2 = second(&a);
        let b2 = second(&b);
        let units = Json::Arr(vec![
            Json::obj().with("scope", a1).with("title", "Unit A"),
            Json::obj().with("scope", a2).with("title", "Unit B"),
        ]);
        let p = Json::obj()
            .with("title", "Two-unit discipline")
            .with("units", units);
        let x = super::super::handle(&a, "course_assist_pack_export_preview", &p).unwrap();
        assert_eq!(x.get("pack").get("units").as_arr().len(), 2);
        let q = Json::obj()
            .with("pack", x.get("pack").clone())
            .with("digest", x.get("digest").clone())
            .with("confirmed", true);
        let original = read(&b).unwrap();
        for bad in [
            vec![b1.clone()],
            vec![b1.clone(), b1.clone()],
            vec![b1.clone(), "absent".to_owned()],
        ] {
            assert!(super::super::handle(
                &b,
                "course_assist_pack_import",
                &q.clone().with("targets", bad)
            )
            .is_err());
            assert_eq!(read(&b).unwrap(), original);
        }
        let ok = super::super::handle(
            &b,
            "course_assist_pack_import",
            &q.with("targets", vec![b1, b2]),
        )
        .unwrap();
        assert_eq!(ok.get("added").i64_or(-1), 4);
        assert_eq!(read(&b).unwrap().get("library").as_arr().len(), 2);
    }
    #[test]
    fn allowlist_preview_atomic_save_new_only_rebind_and_no_gradebook() {
        let d = tempfile::tempdir().unwrap();
        let (a, ida) = fake(d.path(), "a");
        let (b, idb) = fake(d.path(), "b");
        let p = Json::obj()
            .with("scope", ida.as_str())
            .with("title", "Synthetic teaching pack")
            .with("materials", true);
        super::super::handle(
            &a,
            "course_assist_add",
            &Json::obj()
                .with("scope", ida.as_str())
                .with("name", "Synthetic reading")
                .with(
                    "pages",
                    Json::Arr(vec![Json::obj().with("page", 1).with(
                        "text",
                        "A made-up course reading, used only with synthetic test profiles.",
                    )]),
                ),
        )
        .unwrap();
        let call = |core: &Core, k: &str, p: &Json| super::super::handle(core, k, p);
        let x = call(&a, "course_assist_pack_export_preview", &p).unwrap();
        let pack = x.get("pack");
        assert_eq!(pack.get("materials").as_arr().len(), 1);
        assert!(!x.to_string().contains(d.path().to_str().unwrap()));
        assert!(validate(&pack.clone().with("journal", "not allowed")).is_err());
        let target = d.path().join("pack.evalcourse.json");
        let q = p
            .clone()
            .with("path", target.to_str().unwrap())
            .with("digest", x.get("digest").clone());
        assert!(call(&a, "course_assist_pack_save", &q).is_err());
        assert!(!target.exists());
        let q = q.with("confirmed", true);
        call(&a, "course_assist_pack_save", &q).unwrap();
        assert!(call(&a, "course_assist_pack_save", &q).is_err());
        let stored = json::parse(&fs::read_to_string(&target).unwrap()).unwrap();
        assert_eq!(&stored, pack);
        let ask = Json::obj().with("scope", idb.as_str()).with("pack", stored);
        let v = call(&b, "course_assist_pack_inspect", &ask).unwrap();
        assert!(read(&b).unwrap().get("materials").as_arr().is_empty());
        let confirmed = ask
            .with("digest", v.get("digest").clone())
            .with("confirmed", true);
        assert!(call(
            &b,
            "course_assist_pack_import",
            &confirmed.clone().with("digest", "stale")
        )
        .is_err());
        assert_eq!(
            call(&b, "course_assist_pack_import", &confirmed)
                .unwrap()
                .get("added")
                .i64_or(-1),
            3
        );
        assert_eq!(
            call(&b, "course_assist_pack_import", &confirmed)
                .unwrap()
                .get("added")
                .i64_or(-1),
            0
        );
        let state = read(&b).unwrap();
        assert_eq!(
            state.get("materials").idx(0).get("scope").as_str(),
            Some(idb.as_str())
        );
        assert!(!scoped(&state, &idb));
        assert_eq!(state.get("rule_presets").as_arr().len(), 1);
    }
}
