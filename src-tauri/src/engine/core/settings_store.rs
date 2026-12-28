//! Настройки, сохранение и восстановление рабочей сессии.
use super::*;

impl Core {
    pub fn public_settings(&self) -> Json {
        let mut st = settings::public(&self.settings());
        st.set("enterprise_policy", crate::engine::enterprise::status());
        let profile = self.app_mode();
        crate::engine::edition::filter_patch(&mut st);
        st.set(
            "platform_capabilities",
            Json::obj()
                .with("os", std::env::consts::OS)
                .with("arch", std::env::consts::ARCH)
                .with(
                    "native_powerpoint",
                    cfg!(windows) && crate::native_desktop_host(),
                )
                .with("desktop_supported", cfg!(windows))
                .with(
                    "microsoft_pdf_reference",
                    cfg!(all(windows, not(feature = "journal-only")))
                        && crate::native_desktop_host(),
                )
                .with("access_database_engine", cfg!(windows))
                .with(
                    "python_execution",
                    crate::native_desktop_host() && cfg!(all(windows, target_arch = "x86_64")),
                )
                .with(
                    "automatic_updates",
                    crate::engine::updater::automatic_updates_available(),
                )
                .with(
                    "automatic_local_install",
                    cfg!(windows) && !crate::engine::enterprise::portable(),
                )
                .with(
                    "system_key_store",
                    if cfg!(windows) {
                        "dpapi"
                    } else if cfg!(target_os = "macos") {
                        "keychain"
                    } else {
                        "secret-service"
                    },
                ),
        );
        st.set("app_mode", profile.name());
        st.set(
            "app_edition",
            crate::engine::edition::FIXED
                .unwrap_or(crate::engine::app_mode::Mode::Full)
                .name(),
        );
        if profile != crate::engine::app_mode::Mode::Full {
            st.set("journal_auto", false);
        }
        // В интерфейсе, предпросмотре и при отправке запроса должен быть один
        // признак локального адреса, в том числе для IPv6 и имён в локальной сети.
        if let Some(Json::Arr(rows)) = st.get_mut("providers") {
            for row in rows {
                let private = crate::engine::llm::Provider::from_json(row).private_endpoint();
                row.set("private_endpoint", private);
            }
        }
        st
    }

    /// Saving a language choice is independent of every secret and every
    /// grading setting. On the lock screen do not open, rewrap or lose a
    /// foreign-service envelope just to change two public characters.
    pub(in crate::engine) fn set_ui_language(&self, language: &str) -> Result<(), String> {
        if !matches!(language, "en" | "ru") {
            return Err("Unsupported interface language".into());
        }
        let mut st = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        if st.get("ui_language").as_str() == Some(language) {
            return Ok(());
        }
        if !self.preview_only {
            let path = self.data_dir.join("settings.json");
            let mut disk = match std::fs::read_to_string(&path) {
                Ok(doc) => json::parse(&doc)
                    .map_err(|_| "Файл настроек повреждён. Исходный файл не изменён.")?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => settings::disk_settings(&st)?,
                Err(e) => return Err(e.to_string()),
            };
            if !matches!(disk, Json::Obj(_)) {
                return Err("Некорректный файл настроек. Файл не изменён.".into());
            }
            disk.set("ui_language", language);
            crate::engine::vault::write_import_file(&path, disk.pretty().as_bytes(), false)
                .map_err(|e| e.to_string())?;
        }
        st.set("ui_language", language);
        Ok(())
    }

    pub(in crate::engine) fn write_settings_file(&self, st: &Json) -> Result<(), String> {
        if self.preview_only {
            return Ok(());
        }
        let disk = settings::disk_settings(st)?.pretty();
        crate::engine::vault::write_import_file(
            &self.data_dir.join("settings.json"),
            disk.as_bytes(),
            false,
        )
        .map_err(|e| format!("не удалось сохранить настройки: {}", e))
    }

    pub fn try_save_settings(&self) -> Result<(), String> {
        let st = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        self.write_settings_file(&st)
    }

    pub fn save_settings(&self) {
        if let Err(e) = self.try_save_settings() {
            self.log(&e);
        }
    }

    pub(super) fn migrate_backup_credentials(&self) {
        let undo = self.data_dir.join("undo");
        let backups = self.data_dir.join("backups");
        let children = std::fs::read_dir(backups)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .map(|entry| entry.path());
        for dir in std::iter::once(undo).chain(children) {
            let path = dir.join("settings.json");
            if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_file()) {
                continue;
            }
            let Some(st) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| json::parse(&text).ok())
            else {
                continue;
            };
            if settings::has_credentials(&st) {
                let result = settings::disk_settings(&st).and_then(|disk| {
                    crate::engine::vault::write_import_file(&path, disk.pretty().as_bytes(), false)
                        .map_err(|e| e.to_string())
                });
                if let Err(e) = result {
                    self.log(&format!(
                        "Не удалось защитить ключи в локальной копии настроек: {}",
                        e
                    ));
                }
            }
        }
    }

    pub fn save_session(&self) {
        if !self.restoring.load(Ordering::SeqCst) {
            if let Err(e) = self.try_save_session() {
                crate::engine::friendly_errors::record(self, "save_session", &e);
                self.log(&e);
            }
        }
    }

    pub fn try_save_session(&self) -> Result<(), String> {
        if cfg!(feature = "journal-only") {
            return Ok(());
        }
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        self.write_session_locked(&ws)
    }

    /// Порядок блокировок: run_transition → queue → ws. Сохраняющая
    /// функция уже держит ws и не должна брать queue или run_transition.
    pub(in crate::engine) fn write_session_locked(&self, ws: &Workspace) -> Result<(), String> {
        if cfg!(feature = "journal-only") {
            return Err(crate::engine::edition::NEED_FULL.into());
        }
        if self.restoring.load(Ordering::SeqCst) {
            return Err("Сохранение сессии приостановлено: восстановите доступ к данным.".into());
        }
        let doc = self.session_document(ws);
        // Не отпускаем блокировку до замены файла: параллельный старый
        // снимок не должен затереть новую оценку.
        crate::engine::vault::write_sealed_atomic(
            &self.data_dir.join("session.json"),
            doc.to_string().as_bytes(),
        )
        .map_err(|e| format!("Не удалось сохранить сессию: {}", e))
    }

    pub fn session_document(&self, ws: &Workspace) -> Json {
        let mut tasks = Json::arr();
        for t in &ws.tasks {
            tasks.push(
                Json::obj()
                    .with("path", t.path.as_str())
                    .with("kind", t.kind.as_str())
                    .with("scope", t.scope.as_str())
                    .with("code", t.code.as_str())
                    .with("semester", t.semester.as_str()),
            );
        }
        let mut works = Json::arr();
        let pause_order: HashMap<_, _> = ws
            .paused
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        for w in &ws.works {
            let mut o = Json::obj()
                .with("path", w.path.as_str())
                .with("group", w.group.as_str())
                .with("assignment", w.assignment.clone())
                .with("semester", w.semester.as_str());
            if let Some(note) = &w.free_note {
                o.set("free_note", note.as_str());
            }
            if !w.review_tags.is_empty() {
                o.set("review_tags", w.review_tags.clone());
            }
            crate::engine::photo_edit::save_refs(w, &mut o);
            o.set("submission_id", &w.submission_id);
            o.set("source_revision", &w.revision);
            if !w.passports.is_empty() {
                o.set("review_passports", w.passports.clone());
            }
            if !w.past_grades.is_empty() {
                o.set("past_grades", w.past_grades.clone());
            }
            if !w.approved_authors.is_empty() {
                o.set(
                    "approved_authors",
                    Json::Arr(w.approved_authors.iter().map(|a| a.to_json()).collect()),
                );
            }
            if !w.student.is_empty() {
                o.set("student", w.student.as_str());
                if w.confirmed_student {
                    o.set("confirmed_student", true);
                }
            }
            if !w.sources.is_empty() {
                o.set("sources", w.sources.clone());
            }
            if w.deadline > 0 {
                o.set("deadline", w.deadline);
            }
            if w.submitted > 0 {
                o.set("submitted", w.submitted);
            }
            ws.checkpoint.save_work(&w.id, &mut o);
            if let Some(&order) = pause_order.get(&w.id) {
                o.set("paused", true);
                o.set("pause_order", order);
            }
            let outcome = match ws.run_originals.get(&w.id) {
                Some(original) => original.as_ref(),
                None => ws.outcomes.get(&w.id),
            };
            if let Some(oc) = outcome {
                if oc.has_review_data() {
                    o.set("outcome", oc.to_json(&w.id, &w.path));
                }
            }
            works.push(o);
        }
        let mut doc = Json::obj()
            .with("version", 1)
            .with("tasks", tasks)
            .with("works", works);
        if !ws.review_presets.is_empty() {
            doc.set("review_presets", ws.review_presets.clone());
        }
        if !ws.paused.is_empty() && ws.paused_fresh {
            doc.set("paused_fresh", true);
        }
        ws.checkpoint.save(&mut doc);
        doc
    }

    pub(super) fn load_session(&self) {
        // Журнал читает оценки и списки, не открывая файлы сессии даже при снятии
        // блокировки. В частности, отсутствие исходников не стирает кэш Проверки.
        if cfg!(feature = "journal-only") {
            self.restoring.store(
                crate::engine::vault::is_locked_in(&self.data_dir),
                Ordering::SeqCst,
            );
            return;
        }
        match self.restore_session() {
            Ok(update) => {
                self.restoring.store(false, Ordering::SeqCst);
                if update { self.save_session(); }
            }
            Err(e) if !crate::engine::vault::is_locked_in(&self.data_dir) => self.log(&format!(
                "Не удалось восстановить сессию: {}. Сохранение сессии и очистка файлов приостановлены.", e
            )),
            Err(_) => {}
        }
    }

    pub(super) fn restore_session(&self) -> Result<bool, String> {
        if crate::engine::vault::is_locked_in(&self.data_dir) {
            return Err("хранилище закрыто".into());
        }
        let text = match crate::engine::vault::read_to_string(self.data_dir.join("session.json")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if self.data_dir.join("session.json.tmp").exists()
                    || ["moodle", "imported", "pages", "tasks_text", "undo"]
                        .iter()
                        .any(|name| match std::fs::read_dir(self.data_dir.join(name)) {
                            Ok(mut entries) => entries.next().is_some(),
                            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
                        })
                {
                    return Err(
                        "файл сессии отсутствует, но сохранённые работы или страницы найдены"
                            .into(),
                    );
                }
                return Ok(false);
            }
            Err(e) => return Err(e.to_string()),
        };
        // файлы из архивов Moodle лежали в старой папке данных `ru.pspu.proverka` — после переноса
        // пути в сессии указывают туда; заменяем на новую папку
        let doc = profile_document(&text, &self.data_dir)?;
        for section in ["tasks", "works"] {
            if !matches!(doc.get(section), Json::Arr(_))
                || doc
                    .get(section)
                    .as_arr()
                    .iter()
                    .any(|entry| entry.get("path").str_or("").is_empty())
            {
                return Err(format!("повреждён раздел «{}» файла сессии", section));
            }
        }
        let mut kinds: TaskMeta = HashMap::new();
        let mut tpaths = Vec::new();
        for t in doc.get("tasks").as_arr() {
            let p = t.get("path").str_or("");
            kinds.insert(
                p.clone(),
                (
                    t.get("kind").str_or("task"),
                    t.get("scope").str_or(""),
                    t.get("code").str_or(""),
                    t.get("semester").str_or(""),
                ),
            );
            tpaths.push(p);
        }
        // Для всех вложений сессии достаточно одной закрытой копии программы
        // чтения. Процессы, каналы, байты документов и лимиты остаются отдельными
        // для каждого запроса; после восстановления копия освобождается.
        #[cfg(windows)]
        let _restore_reader_image = crate::engine::subject_windows::document_batch();
        self.add_tasks(&tpaths, Some(&kinds), "");
        let mut meta: HashMap<String, (String, Option<String>)> = HashMap::new();
        let mut wpaths = Vec::new();
        let mut saved_rows = HashMap::new();
        let mut free_notes = HashMap::new();
        let mut review_tags = HashMap::new();
        let mut semesters = HashMap::new();
        let mut students: HashMap<String, String> = HashMap::new();
        let mut confirmed = HashSet::new();
        let mut identity = HashMap::new();
        let mut sources: HashMap<String, Vec<String>> = HashMap::new();
        let mut deadlines: HashMap<String, u64> = HashMap::new();
        let mut submitted: HashMap<String, u64> = HashMap::new();
        let mut paused = Vec::new();
        for w in doc.get("works").as_arr() {
            let p = w.get("path").str_or("");
            identity.insert(
                p.clone(),
                (
                    w.get("submission_id").str_or(""),
                    w.get("approved_authors")
                        .as_arr()
                        .iter()
                        .filter_map(crate::engine::submission::Author::read)
                        .collect::<Vec<_>>(),
                ),
            );
            if w.get("paused").bool_or(false) {
                paused.push((
                    w.get("pause_order")
                        .as_f64()
                        .map(|i| i as usize)
                        .unwrap_or(usize::MAX),
                    p.clone(),
                ));
            }
            if let Some(d) = w.get("deadline").as_f64().filter(|d| *d > 0.0) {
                deadlines.insert(p.clone(), d as u64);
            }
            if let Some(d) = w.get("submitted").as_f64().filter(|d| *d > 0.0) {
                submitted.insert(p.clone(), d as u64);
            }
            let src = w.get("sources").str_list();
            if !src.is_empty() {
                sources.insert(p.clone(), src);
            }
            if let Some(semester) = w.get("semester").as_str() {
                semesters.insert(p.clone(), semester.to_string());
            }
            if let Some(note) = w.get("free_note").as_str() {
                free_notes.insert(p.clone(), note.to_string());
            }
            if !w.get("review_tags").is_null() {
                review_tags.insert(p.clone(), crate::engine::review::tags(w.get("review_tags")));
            }
            if let Some(s) = w.get("student").as_str() {
                students.insert(p.clone(), s.to_string());
                if w.get("confirmed_student").bool_or(false) {
                    confirmed.insert(p.clone());
                }
            }
            meta.insert(
                p.clone(),
                (
                    w.get("group").str_or(""),
                    w.get("assignment").as_str().map(|s| s.to_string()),
                ),
            );
            saved_rows.insert(p.clone(), w);
            wpaths.push(p);
        }
        self.add_works(&wpaths, Some(&meta), "");
        let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.review_presets = crate::engine::review::restore(doc.get("review_presets"));
        let managed = |path: &str| {
            ["moodle", "imported", "pages", "tasks_text"]
                .iter()
                .any(|name| Path::new(path).starts_with(self.data_dir.join(name)))
        };
        // Недоступный исходник можно вернуть позже, в том числе в папку данных.
        // Сохраняем ссылку, автора и последнюю версию, не выдавая пропажу за правку.
        for path in &wpaths {
            if ws.works.iter().any(|w| w.path == *path) {
                continue;
            }
            let (group, assignment) = &meta[path];
            let work = Work {
                id: self.new_id("w"),
                group: group.clone(),
                assignment: assignment.clone(),
                path: path.clone(),
                name: file_name(path),
                unavailable: format!(
                    "Не удалось прочитать «{}». Верните исходный файл.",
                    file_name(path)
                ),
                ..Default::default()
            };
            ws.works.push(work);
        }
        let mut repaired = HashSet::new();
        for w in ws.works.iter_mut() {
            w.free_note = free_notes.remove(&w.path);
            w.review_tags = review_tags.remove(&w.path).unwrap_or_default();
            w.semester = semesters.remove(&w.path).unwrap_or_default();
            if let Some(s) = students.get(&w.path) {
                w.student = s.clone();
                w.confirmed_student = confirmed.contains(&w.path);
            }
            if let Some(d) = deadlines.get(&w.path) {
                w.deadline = *d;
            }
            if let Some(d) = submitted.get(&w.path) {
                w.submitted = *d;
            }
            let Some(saved) = saved_rows.get(&w.path) else {
                continue;
            };
            w.passports = saved
                .get("review_passports")
                .as_arr()
                .iter()
                .rev()
                .take(5)
                .cloned()
                .collect::<Vec<_>>();
            w.passports.reverse();
            w.past_grades = saved.get("past_grades").as_arr().to_vec();
            if let Some(src) = sources.get(&w.path) {
                if w.unavailable.is_empty() {
                    self.attach_sources(w, src);
                } else {
                    w.sources = src.clone();
                }
            }
            // Только для старых сеансов Moodle, где состав ещё не зафиксирован.
            if saved.get("source_revision").is_null() && w.unavailable.is_empty() {
                let missing: Vec<_> = moodle_siblings(&w.path)
                    .into_iter()
                    .filter(|x| !w.sources.contains(x))
                    .collect();
                if !missing.is_empty() {
                    self.attach_sources(w, &missing);
                    repaired.insert(w.path.clone());
                }
            }
            if let Some((id, authors)) = identity.remove(&w.path) {
                if !id.is_empty() {
                    w.submission_id = id;
                }
                w.approved_authors = authors;
            }
        }
        paused.sort_by_key(|(order, _)| *order);
        let work_ids: HashMap<_, _> = ws.works.iter().map(|w| (&w.path, &w.id)).collect();
        let checkpoint = crate::engine::recovery::Checkpoint::read(&doc, &work_ids);
        ws.paused = paused
            .iter()
            .filter_map(|(_, path)| work_ids.get(path).map(|id| (*id).clone()))
            .collect();
        ws.checkpoint = checkpoint;
        if ws.paused.is_empty()
            && !ws.checkpoint.has_missing()
            && !crate::engine::recovery::journal_auto_pending(self)
        {
            // Ручная запись: после последней оценки уже нечего возобновлять.
            crate::engine::recovery::discard(&mut ws);
        }
        ws.paused_fresh = doc.get("paused_fresh").bool_or(false);
        let mut update = false;
        let Workspace {
            works, outcomes, ..
        } = &mut *ws;
        for w in works.iter_mut() {
            let Some(saved) = saved_rows.get(&w.path) else {
                continue;
            };
            let mut outcome = if saved.get("outcome").is_null() {
                Outcome {
                    status: "pending".into(),
                    ..Default::default()
                }
            } else {
                Outcome::from_json(saved.get("outcome"))
            };
            crate::engine::photo_edit::restore(self, w, saved);
            let old = saved.get("source_revision").str_or("");
            if !w.unavailable.is_empty() {
                // Отсутствие диска не доказывает замену файла. Но если сами байты
                // читаются, то и повреждённый новый документ меняет версию.
                w.revision = w.disk_revision().unwrap_or_else(|_| old.clone());
                if !old.is_empty() && old != w.revision {
                    w.retire(&mut outcome);
                    repaired.insert(w.path.clone());
                    update = true;
                }
            } else {
                // До появления независимого отпечатка ориентируемся только на
                // подтверждаемое изменение. Для прочих записей создаём базу сравнения.
                update |= old.is_empty();
                let changed = if old.is_empty() {
                    repaired.contains(&w.path)
                        || outcome
                            .llm
                            .get("bundle_key")
                            .as_str()
                            .is_some_and(|key| key != w.bundle_key())
                } else {
                    old != w.revision
                };
                if changed {
                    w.retire(&mut outcome);
                    repaired.insert(w.path.clone());
                    update = true;
                }
            }
            outcomes.insert(w.id.clone(), outcome);
        }
        let same_path = |a: &str, b: &str| {
            Path::new(a) == Path::new(b)
                || cfg!(windows)
                    && a.replace('\\', "/")
                        .eq_ignore_ascii_case(&b.replace('\\', "/"))
        };
        if tpaths
            .iter()
            .any(|path| managed(path) && !ws.tasks.iter().any(|t| same_path(&t.path, path)))
            || wpaths.iter().any(|path| {
                managed(path)
                    && !ws.works.iter().any(|w| {
                        same_path(&w.path, path) || w.sources.iter().any(|src| same_path(src, path))
                    })
            })
            || sources.iter().any(|(path, src)| {
                src.iter().any(|source| {
                    managed(source)
                        && !ws.works.iter().any(|w| {
                            same_path(&w.path, path)
                                && w.sources.iter().any(|p| same_path(p, source))
                        })
                })
            })
        {
            return Err("часть файлов из папки данных не удалось восстановить".into());
        }
        self.retire_journal(ws.works.iter().map(|w| (w, repaired.contains(&w.path))));
        Ok(update)
    }
}
