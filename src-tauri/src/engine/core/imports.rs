//! Загрузка заданий, работ и их вложений.
use super::*;

impl Core {
    pub fn add_tasks(
        &self,
        paths: &[String],
        kinds: Option<&TaskMeta>,
        scope: &str,
    ) -> Vec<String> {
        #[cfg(windows)]
        let _reader_image = crate::engine::subject_windows::document_batch();
        self.add_tasks_in(paths, kinds, scope, "")
    }

    pub fn add_tasks_in(
        &self,
        paths: &[String],
        kinds: Option<&TaskMeta>,
        scope: &str,
        semester: &str,
    ) -> Vec<String> {
        // выбрали папку дисциплины целиком («СПО-9»), а в ней есть «Задания» —
        // берём только её: программы, графики и прочие файлы в корне — не задания
        let paths: Vec<String> = paths
            .iter()
            .map(|p| {
                let pb = PathBuf::from(p);
                if pb.is_dir() {
                    if let Ok(rd) = std::fs::read_dir(&pb) {
                        for e in rd.filter_map(|e| e.ok()) {
                            let n = e.file_name().to_string_lossy().to_lowercase();
                            if e.path().is_dir()
                                && (n == "задания"
                                    || n == "практические работы"
                                    || n == "практические")
                            {
                                return e.path().to_string_lossy().to_string();
                            }
                        }
                    }
                }
                p.clone()
            })
            .collect();
        // фото и скриншоты в папке заданий — иллюстрации, а не задания
        let files: Vec<(String, Option<String>)> = Core::expand(&paths)
            .into_iter()
            .filter(|(p, _)| !docx::is_image(p) && !["heic", "heif"].contains(&ext_of(p).as_str()))
            .collect();
        let mut errors = Vec::new();
        let programs = self.settings().get("programs").str_list();
        let (known_paths, known_stems, mut known_hashes) = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            (
                ws.tasks.iter().map(|t| t.path.clone()).collect::<Vec<_>>(),
                ws.tasks
                    .iter()
                    .filter(|t| ext_of(&t.path) != "pdf")
                    .map(|t| {
                        Path::new(&t.path)
                            .with_extension("")
                            .to_string_lossy()
                            .to_lowercase()
                    })
                    .collect::<Vec<_>>(),
                ws.tasks
                    .iter()
                    .filter_map(|t| {
                        crate::engine::vault::read_document(&t.path)
                            .ok()
                            .map(|b| (fnv(&b), b.len(), t.semester.clone()))
                    })
                    .collect::<HashSet<_>>(),
            )
        };
        // pdf пропускаем, если рядом есть docx/odt с тем же именем
        let stems: Vec<String> = files
            .iter()
            .filter(|(p, _)| ext_of(p) != "pdf")
            .map(|(p, _)| {
                Path::new(p)
                    .with_extension("")
                    .to_string_lossy()
                    .to_lowercase()
            })
            .chain(known_stems)
            .collect();
        let mut fresh: Vec<TaskDoc> = Vec::new();
        let mut dupes = 0;
        for (p, _) in files {
            if known_paths.contains(&p) {
                continue;
            }
            if ext_of(&p) == "pdf"
                && stems.contains(
                    &Path::new(&p)
                        .with_extension("")
                        .to_string_lossy()
                        .to_lowercase(),
                )
            {
                continue;
            }
            let bytes = match crate::engine::vault::read_document(&p) {
                Ok(b) => b,
                Err(e) => {
                    errors.push(format!("{}: {}", file_name(&p), e));
                    continue;
                }
            };
            // одинаковые файлы в разных папках («Ответы\ПР1_Ответы.docx» и «ПР1…\ПР1_Ответы.docx»)
            let meta = kinds.and_then(|k| k.get(&p)).cloned();
            let semester = meta
                .as_ref()
                .map(|m| m.3.clone())
                .unwrap_or_else(|| semester.trim().to_owned());
            if !known_hashes.insert((fnv(&bytes), bytes.len(), semester.clone())) {
                dupes += 1;
                continue;
            }
            let ex = match extract_safe(&p, &bytes) {
                Ok(x) => x,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };
            for note in &ex.notes {
                crate::engine::friendly_errors::record(self, "add_paths", note);
            }
            let name = file_name(&p);
            let kind = meta
                .as_ref()
                .map(|m| DocKind::from_code(&m.0))
                .unwrap_or_else(|| DocKind::guess_path(&p));
            let scope = meta.as_ref().map(|m| m.1.clone()).unwrap_or_else(|| {
                if scope.trim().is_empty() {
                    program_in_path(&p, &programs).unwrap_or_default()
                } else {
                    scope.trim().to_string()
                }
            });
            let code = text::find_work_code(&name)
                .or_else(|| text::find_work_code(&parent_name(&p)))
                .or_else(|| {
                    let p2 = Path::new(&p)
                        .parent()
                        .and_then(|x| x.parent())
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_default();
                    text::find_work_code(&parent_name(&format!("{}/x", p2)))
                })
                .or_else(|| {
                    text::find_work_code(
                        &ex.visible().lines().take(3).collect::<Vec<_>>().join(" "),
                    )
                })
                .unwrap_or_else(|| {
                    Path::new(&name)
                        .with_extension("")
                        .to_string_lossy()
                        .to_string()
                });
            let code = meta
                .as_ref()
                .map(|m| m.2.clone())
                .filter(|c| !c.is_empty())
                .unwrap_or(code);
            let id = self.new_id("t");
            fresh.push(TaskDoc {
                id,
                path: p.clone(),
                name,
                kind,
                code,
                scope,
                semester,
                marked: ex.marked,
                notes: ex.notes,
                needs_pdf: ex.needs_pdf,
            });
        }
        // один и тот же файл в двух папках в разных редакциях — оставляем более новый
        let mtime = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut keep: Vec<TaskDoc> = Vec::new();
        for t in fresh {
            match keep.iter().position(|k| {
                k.name.to_lowercase() == t.name.to_lowercase()
                    && k.code == t.code
                    && k.scope == t.scope
                    && k.semester == t.semester
            }) {
                Some(i) => {
                    dupes += 1;
                    if mtime(&t.path) > mtime(&keep[i].path) {
                        keep[i] = t;
                    }
                }
                None => keep.push(t),
            }
        }
        let fresh = keep;
        if dupes > 0 {
            self.log(&format!(
                "Пропущено повторяющихся файлов заданий: {}",
                dupes
            ));
        }
        {
            let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            for t in fresh {
                if !ws.tasks.iter().any(|x| x.path == t.path) {
                    ws.tasks.push(t);
                }
            }
            self.rebuild_sets(&mut ws);
        }
        self.save_session();
        errors
    }

    /// Файл изменён в приложении (просмотр и правка документов): перечитать текст работ
    /// и заданий, которые на него ссылаются. Время сдачи работы не меняется. Возвращает,
    /// сколько работ и заданий обновлено.
    pub fn refresh_file(&self, path: &str) -> usize {
        let mut n = self.refresh_revisions(true, |w| w.contains_path(path));
        if !self
            .ws
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tasks
            .iter()
            .any(|t| t.path == path)
        {
            return n;
        }
        let Ok(bytes) = crate::engine::vault::read_document(path) else {
            return n;
        };
        let Ok(ex) = extract_safe(path, &bytes) else {
            return n;
        };
        {
            let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            let mut tasks = false;
            for t in ws.tasks.iter_mut().filter(|t| t.path == path) {
                t.marked = ex.marked.clone();
                t.notes = ex.notes.clone();
                t.needs_pdf = ex.needs_pdf;
                tasks = true;
                n += 1;
            }
            if tasks {
                self.rebuild_sets(&mut ws);
            }
        }
        if n > 0 {
            self.save_session();
        }
        n
    }

    /// Move teacher instructions only when an entire assignment changes identity. A merge
    /// keeps the destination rule; a split never copies a rule to unrelated new assignments.
    #[cfg(not(feature = "journal-only"))]
    pub(in crate::engine) fn project_set_instructions(
        &self,
        ws: &Workspace,
        commit: bool,
        project: impl Fn(&TaskDoc) -> Option<String>,
    ) -> Result<(), String> {
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let original = settings.get("set_instructions");
        if original.as_obj().is_empty() {
            return Ok(());
        }
        let mut outgoing: BTreeMap<String, HashSet<String>> = BTreeMap::new();
        let mut incoming: BTreeMap<String, HashSet<String>> = BTreeMap::new();
        for doc in &ws.tasks {
            let from = doc.set_id();
            let destinations = outgoing.entry(from.clone()).or_default();
            if let Some(to) = project(doc) {
                destinations.insert(to.clone());
                incoming.entry(to).or_default().insert(from);
            }
        }
        // An imported curriculum can contain instructions for a not-yet-loaded ID:
        // do not silently apply such an unrelated instruction to renamed documents.
        for (target, sources) in &incoming {
            if outgoing.contains_key(target) || original.get(target).is_null() {
                continue;
            }
            let same = sources.len() == 1
                && sources.iter().all(|from| {
                    !incoming.contains_key(from)
                        && outgoing[from].len() == 1
                        && original.get(from) == original.get(target)
                });
            if !same {
                return Err("Для нового шифра уже сохранены другие указания преподавателя. Выберите другой шифр.".into());
            }
        }
        let mut result = original.clone();
        for (from, to) in &outgoing {
            if incoming.contains_key(from) {
                continue;
            }
            let previous = original.get(from);
            if previous.is_null() {
                continue;
            }
            result.remove(from);
            if let Some(target) = to.iter().next() {
                if to.len() == 1 && !outgoing.contains_key(target) && incoming[target].len() == 1 {
                    result.set(target, previous.clone());
                } else if to.iter().any(|dest| original.get(dest) != previous) {
                    return Err("У объединяемых заданий разные указания преподавателя. Сначала согласуйте указания либо выберите другой шифр.".into());
                }
            }
        }
        if commit && &result != original {
            let mut next = settings.clone();
            next.set("set_instructions", result);
            self.write_settings_file(&next)?;
            *settings = next;
        }
        Ok(())
    }

    /// Убираем только один набор (код + область действия + семестр). Варианты, ключи
    /// и маркеры формируются из его файлов, снимок для отмены уже сделан в API.
    pub(in crate::engine) fn remove_set(&self, ws: &mut Workspace, id: &str) -> Result<(), String> {
        if id.is_empty() || !ws.sets.iter().any(|s| s.id == id) {
            return Err("Набор уже удалён".into());
        }
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = settings.clone();
        for key in [
            "set_subjects",
            "set_instructions",
            "rubrics",
            "learning_links",
            "subject_checks",
        ] {
            if let Some(map) = next.get_mut(key) {
                map.remove(id);
            }
        }
        self.write_settings_file(&next)?;
        *settings = next;
        drop(settings);
        ws.tasks.retain(|t| t.set_id() != id);
        self.rebuild_sets(ws);
        Ok(())
    }

    /// Смена семестра — перенос всего набора, включая эталон, настройки и
    /// текущие работы. Уже сохранённый исторический журнал не переписываем.
    pub(in crate::engine) fn move_set_semester(
        &self,
        ws: &mut Workspace,
        id: &str,
        semester: &str,
    ) -> Result<(), String> {
        let set = ws
            .sets
            .iter()
            .find(|s| s.id == id)
            .ok_or("Набор не найден")?;
        if set.semester == semester {
            return Ok(());
        }
        let dest = assign::set_key(&set.code, &set.scope, semester);
        if ws.sets.iter().any(|s| s.id == dest) {
            return Err("В этом семестре уже есть такой набор. Укажите другой код, чтобы не смешать задания и ответы.".into());
        }
        let works: HashSet<_> = ws
            .works
            .iter()
            .filter(|w| self.set_for_work(ws, w).is_some_and(|s| s.id == id))
            .map(|w| w.id.clone())
            .collect();
        {
            let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            let mut next = settings.clone();
            for key in [
                "set_subjects",
                "set_instructions",
                "rubrics",
                "learning_links",
                "subject_checks",
            ] {
                let Some(map) = next.get_mut(key) else {
                    continue;
                };
                let value = map.get(id).clone();
                if !map.get(&dest).is_null() && map.get(&dest) != &value {
                    return Err("Для этого набора в выбранном семестре уже сохранены другие настройки. Измените шифр набора.".into());
                }
                if !value.is_null() {
                    map.set(&dest, value);
                    map.remove(id);
                }
            }
            self.write_settings_file(&next)?;
            *settings = next;
        }
        for doc in ws.tasks.iter_mut().filter(|t| t.set_id() == id) {
            doc.semester = semester.to_owned();
        }
        for w in ws.works.iter_mut().filter(|w| works.contains(&w.id)) {
            w.semester = semester.to_owned();
            w.assignment = Some(dest.clone());
        }
        self.rebuild_sets_preserving_results(ws);
        #[cfg(not(feature = "journal-only"))]
        crate::engine::chat::store::remap_assignment(self, id, &dest)?;
        Ok(())
    }

    /// При переносе целого набора в семестр или переименовании группы
    /// условия проверки не меняются вместе с техническим ключом набора.
    pub(in crate::engine) fn rebuild_sets_preserving_results(&self, ws: &mut Workspace) {
        let markers = self.settings().get("custom_markers").str_list();
        ws.sets = assign::build_sets(&ws.tasks, &markers);
    }

    pub fn rebuild_sets(&self, ws: &mut Workspace) {
        // Автоподбор меняется и без явного выбора на шаге 2: например, если
        // удалить ПР1, для её работ может остаться единственный набор ПР2.
        let prior: Vec<_> = ws
            .works
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                !w.free_check() && ws.outcomes.get(&w.id).is_some_and(Outcome::has_review_data)
            })
            .map(|(i, w)| (i, self.set_for_work(ws, w).map(|s| s.id.clone())))
            .collect();
        self.rebuild_sets_preserving_results(ws);
        for w in &mut ws.works {
            if let Some(id) = &w.assignment {
                if !ws
                    .sets
                    .iter()
                    .any(|s| s.id == *id || w.semester.is_empty() && s.code == *id)
                {
                    w.assignment = None;
                }
            }
        }
        for (i, old) in prior {
            let w = &ws.works[i];
            if self.set_for_work(ws, w).map(|s| &s.id) != old.as_ref() {
                let w = &mut ws.works[i];
                if let Some(o) = ws.outcomes.get_mut(&w.id) {
                    w.retire(o);
                }
            }
        }
    }

    pub fn add_works(
        &self,
        paths: &[String],
        meta: Option<&HashMap<String, (String, Option<String>)>>,
        group: &str,
    ) -> Vec<String> {
        self.add_works_ex(paths, meta, group, meta.is_none())
    }

    /// `auto_pages`: фото рядом с единственным документом присоединяются к нему,
    /// фото одной работы («Лесовиков_1.jpg», «Лесовиков_2.jpg» или папка студента) — в одну работу.
    pub fn add_works_ex(
        &self,
        paths: &[String],
        meta: Option<&HashMap<String, (String, Option<String>)>>,
        group: &str,
        auto_pages: bool,
    ) -> Vec<String> {
        self.add_works_selected(paths, meta, group, auto_pages, None)
    }

    pub fn add_works_selected(
        &self,
        paths: &[String],
        meta: Option<&HashMap<String, (String, Option<String>)>>,
        group: &str,
        auto_pages: bool,
        selection: Option<&Json>,
    ) -> Vec<String> {
        #[cfg(windows)]
        let _reader_image = crate::engine::subject_windows::document_batch();
        let files: Vec<String> = Core::expand(paths).into_iter().map(|x| x.0).collect();
        let mut errors = Vec::new();
        let known: Vec<String> = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            ws.works
                .iter()
                .flat_map(|w| std::iter::once(w.path.clone()).chain(w.sources.iter().cloned()))
                .collect()
        };
        let files: Vec<String> = files
            .into_iter()
            .filter(|p| !known.contains(p))
            .filter(|p| {
                // служебные файлы преподавателя (ведомости, ответы) — не работы студентов
                // (ответы из архива Moodle — всегда работы студентов, даже «Ведомость_зарплаты.xlsx»)
                let lname = file_name(p).to_lowercase();
                p.contains("_assignsubmission_")
                    || !(lname.contains("ведомост")
                        || lname.contains("_ответы")
                        || lname.starts_with("ответы"))
            })
            .collect();
        let (mains, attach) = if auto_pages {
            group_pages(&files, paths)
        } else {
            (files, HashMap::new())
        };
        let mut fresh: Vec<Work> = Vec::new();
        for p in mains {
            let bytes = match crate::engine::vault::read_document(&p) {
                Ok(b) => b,
                Err(e) => {
                    errors.push(format!("{}: {}", file_name(&p), e));
                    continue;
                }
            };
            let (group, assignment) = match meta.and_then(|m| m.get(&p)) {
                Some((g, a)) => (g.clone(), a.clone()),
                None => (
                    if group.trim().is_empty() {
                        parent_name(&p)
                    } else {
                        group.trim().to_string()
                    },
                    None,
                ),
            };
            let mut w = match self.load_work(&p, &bytes, group, assignment, selection) {
                Ok(w) => w,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };
            if let Some(extra) = attach.get(&p) {
                self.attach_sources(&mut w, extra);
            }
            self.load_cached_transcripts(&mut w);
            fresh.push(w);
        }
        {
            let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            for w in fresh {
                if ws.works.iter().any(|x| x.path == w.path) {
                    continue;
                }
                ws.outcomes.entry(w.id.clone()).or_insert_with(|| Outcome {
                    status: "pending".into(),
                    ..Default::default()
                });
                ws.works.push(w);
            }
            ws.works.sort_by(|a, b| {
                a.group
                    .cmp(&b.group)
                    .then(natural_key(&a.name).cmp(&natural_key(&b.name)))
            });
        }
        self.save_session();
        errors
    }

    /// Основной файл проходит один путь извлечения и для старой загрузки, и для подтверждённой партии.
    pub(in crate::engine) fn load_work(
        &self,
        p: &String,
        bytes: &[u8],
        group: String,
        assignment: Option<String>,
        selection: Option<&Json>,
    ) -> Result<Work, String> {
        #[cfg(windows)]
        let _reader_image = crate::engine::subject_windows::document_batch();
        let ex = extract_safe(p, bytes)?;
        let facts = crate::engine::parser_worker::file_facts(p, bytes)?;
        for note in &ex.notes {
            crate::engine::friendly_errors::record(self, "add_paths", note);
        }
        let visible = work_text(p, bytes, &ex);
        let hidden = ex.hidden();
        let (submission_id, revision, file_digest) =
            crate::engine::revision::keys("", "", p, bytes);
        let mut w = Work {
            id: self.new_id("w"),
            submission_id,
            revision,
            source_stamps: vec![crate::engine::revision::stamp(p)],
            unavailable: String::new(),
            past_grades: Vec::new(),
            passports: Vec::new(),
            file_digests: vec![file_digest],
            approved_authors: Vec::new(),
            name: file_name(p),
            group,
            path: p.clone(),
            visible,
            hidden,
            marked: ex.marked,
            notes: ex.notes,
            images: ex.images,
            needs_pdf: ex.needs_pdf,
            hash: fnv(bytes),
            size: bytes.len() as u64,
            assignment,
            semester: String::new(),
            free_note: None,
            review_tags: Vec::new(),
            student: String::new(),
            confirmed_student: false,
            pages: Vec::new(),
            sources: Vec::new(),
            source_hashes: Vec::new(),
            transcribed: false,
            transcript: String::new(),
            urls: facts.urls,
            link_docs: Vec::new(),
            pending_pdf: Vec::new(),
            extra_kinds: facts.kinds,
            xlsx: facts
                .excel
                .map(|f| vec![(file_name(p), f)])
                .unwrap_or_default(),
            deadline: 0,
            submitted: 0,
        };
        if let Some(p) = selection {
            w.select_assignment(p);
        }
        w.submitted = w.file_time(&self.data_dir);
        // файлы в папке студента Moodle, которые не читаются (схема Visio, архив…), — тоже сданы
        for f in moodle_folder_files(p) {
            let k = detect::file_kind(&f);
            if !SUPPORTED.contains(&ext_of(&f).as_str()) && k != "other" {
                w.extra_kinds.push((k.to_string(), file_name(&f)));
            }
        }
        if ex.needs_images {
            w.pages = self.standalone_pages(p, bytes)?;
            w.images = w.pages.len();
        }
        // картинки внутри Word, PowerPoint, Excel: фото тетради, скриншоты, схемы —
        // их распознаёт модель с поддержкой изображений (решение — при проверке)
        if !ex.needs_images
            && !w.needs_pdf
            && facts.may_have_pictures
            && (bytes.starts_with(b"PK") || (ex.images > 0 && ext_of(p) == "ppt"))
        {
            w.pages = self.media_pages(&w.path, bytes)?;
        }
        // Restored PDF material is prepared afresh by the confined native reader.
        // Never reuse legacy unisolated raster cache files as current evidence.
        // ответ из Moodle: ФИО — из имени файла или папки, имя файла — без служебной части
        let parent = Path::new(&w.path)
            .parent()
            .and_then(|x| x.file_name())
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some((s, _)) = crate::engine::moodle::parse_name(&w.name)
            .or_else(|| crate::engine::moodle::parse_name(&parent))
        {
            w.student = s;
        }
        if let Some(i) = w.name.find("_assignsubmission_") {
            let rest = &w.name[i + "_assignsubmission_".len()..];
            let short = rest
                .strip_prefix("file_")
                .or_else(|| rest.strip_prefix("onlinetext_"))
                .unwrap_or(rest)
                .to_string();
            w.name = if short.starts_with("onlinetext") {
                "Текст ответа в Moodle".to_string()
            } else {
                short
            };
        }
        Ok(w)
    }

    // -------------------------------------------------------------- фото, сканы, вложения

    pub(in crate::engine) fn pages_dir(&self) -> PathBuf {
        let d = self.data_dir.join("pages");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    pub(super) fn standalone_pages(&self, path: &str, bytes: &[u8]) -> Result<Vec<Page>, String> {
        if crate::engine::raster_import::is_tiff(path) {
            let source_hash = fnv(bytes);
            let dir = self.pages_dir();
            return crate::engine::raster_import::tiff_pages(bytes)?
                .into_iter()
                .enumerate()
                .map(|(i, b)| {
                    let hash = fnv(&b);
                    let file = dir.join(format!("{hash:016x}-tiff-{source_hash:016x}-{i}.png"));
                    crate::engine::vault::write(&file, &b)
                        .map_err(|e| format!("Не удалось сохранить страницу TIFF: {e}"))?;
                    Ok(Page {
                        src: path.to_owned(),
                        file: file.to_string_lossy().into_owned(),
                        hash,
                        original: None,
                        ready: true,
                    })
                })
                .collect();
        }
        if crate::engine::raster_import::is_avif(path) {
            crate::engine::raster_import::avif_dimensions(bytes)?;
        }
        Ok(vec![self.page_for(path, bytes)])
    }

    /// Страница-изображение из файла; большое фото помечается для уменьшения в интерфейсе.
    pub fn page_for(&self, path: &str, bytes: &[u8]) -> Page {
        let hash = fnv(bytes);
        let cache = self.pages_dir().join(format!("{:016x}.jpg", hash));
        if cache.is_file() {
            return Page {
                src: path.to_string(),
                file: cache.to_string_lossy().to_string(),
                original: Some(path.to_string()),
                hash,
                ready: true,
            };
        }
        if crate::engine::raster_import::is_avif(path) {
            // Vision APIs accept JPEG, not necessarily AVIF. Even before WebView
            // has prepared the cache, do not point model input at the raw AVIF.
            return Page {
                src: path.into(),
                file: cache.to_string_lossy().into_owned(),
                original: Some(path.into()),
                hash,
                ready: false,
            };
        }
        let ext = ext_of(path);
        let ready = bytes.len() as u64 <= PAGE_MAX_BYTES
            && ["jpg", "jpeg", "png", "webp"].contains(&ext.as_str());
        Page {
            src: path.to_string(),
            file: path.to_string(),
            original: None,
            hash,
            ready,
        }
    }

    /// Картинки, вставленные в документ (word/media, ppt/media, Pictures в .odt).
    pub(super) fn media_pages(&self, source: &str, bytes: &[u8]) -> Result<Vec<Page>, String> {
        let dir = self.pages_dir();
        let mut out = Vec::new();
        for (ext, img) in crate::engine::parser_worker::media(source, bytes)? {
            // The child cannot choose a path. Only an allowlisted format plus
            // the parent's own content identifier may select a cache file.
            let file = dir.join(format!("{:016x}-m.{ext}", fnv(&img)));
            if !file.is_file() && crate::engine::vault::write(&file, &img).is_err() {
                continue;
            }
            let mut page = self.page_for(&file.to_string_lossy(), &img);
            page.src = source.to_owned();
            out.push(page);
        }
        Ok(out)
    }

    /// Путь не принимаем из WebView. Снимок страницы берём под блокировкой,
    /// чтение, расшифровку и кодирование выполняем уже без неё.
    pub fn work_image(&self, id: &str, index: usize, preview: bool) -> Result<Json, String> {
        use crate::engine::ipc::Record;
        self.work_image_data(id, index, preview).map(Record::json)
    }
    pub(in crate::engine) fn work_image_data(
        &self,
        id: &str,
        index: usize,
        preview: bool,
    ) -> Result<crate::engine::ipc::Image, String> {
        use crate::engine::ipc::Image;
        if crate::engine::vault::is_locked_in(&self.data_dir) {
            return Err("Сначала откройте хранилище".into());
        }
        let page = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            ws.works
                .iter()
                .find(|w| w.id == id)
                .and_then(|w| w.pages.get(index))
                .cloned()
        }
        .ok_or("Изображение не найдено в работе")?;
        let read = |path: &str| -> Result<Image, String> {
            let bytes = crate::engine::vault::read_document(path)
                .map_err(|e| format!("Не удалось прочитать изображение: {e}"))?;
            let src = crate::engine::docview::raster_url(&bytes)?;
            let mut out = Image {
                src,
                path: None,
                transcript: None,
            };
            if !preview {
                // The gallery displays a decoded TIFF page, but "open original"
                // must still target the submitted scan, not its private cache.
                out.path = Some(
                    if crate::engine::raster_import::is_tiff(&page.src) {
                        &page.src
                    } else {
                        path
                    }
                    .to_owned(),
                );
                let text = crate::engine::vault::read_to_string(self.transcript_cache(page.hash))
                    .unwrap_or_default();
                out.transcript = Some(text);
            }
            Ok(out)
        };
        #[cfg(not(feature = "journal-only"))]
        if preview && crate::engine::photo_edit::reference(&page).is_some() {
            return Ok(Image {
                src: crate::engine::docview::raster_url(
                    &crate::engine::photo_edit::read_prepared(&page)?,
                )?,
                path: None,
                transcript: None,
            });
        }
        let original = page.original.as_deref().unwrap_or(&page.file);
        let (first, second) = if preview {
            (page.file.as_str(), original)
        } else {
            (original, page.file.as_str())
        };
        let result = read(first).or_else(|e| {
            if first == second {
                Err(e)
            } else {
                read(second)
            }
        });
        // Если кэш был очищен при открытой работе, восстановим рисунок по хэшу,
        // не подставляя другой рисунок при изменении порядка или самого документа.
        if result.is_err()
            && !Path::new(original).is_file()
            && !docx::is_image(&page.src)
            && ext_of(&page.src) != "pdf"
        {
            if let Ok(bytes) = crate::engine::vault::read_document(&page.src) {
                if self
                    .media_pages(&page.src, &bytes)
                    .is_ok_and(|pages| pages.iter().any(|p| p.hash == page.hash))
                {
                    return read(original);
                }
            }
        }
        result
    }

    pub fn set_page_image(&self, w: &mut Work, idx: usize, jpeg: Option<&[u8]>) {
        let dir = self.pages_dir();
        if let Some(pg) = w.pages.get_mut(idx) {
            if crate::engine::raster_import::is_avif(&pg.src) {
                let note = format!("{}: WebView не подготовил JPEG для модели. Пересохраните изображение как PNG или JPEG.",file_name(&pg.src));
                let valid = jpeg.filter(|b| {
                    b.starts_with(&[0xff, 0xd8, 0xff])
                        && b.ends_with(&[0xff, 0xd9])
                        && b.len() <= 8 << 20
                        && crate::engine::imgfit::dims(b)
                            .is_some_and(|(x, y)| x > 0 && y > 0 && x.max(y) <= 2000)
                });
                pg.ready = valid.is_some_and(|b| crate::engine::vault::write(&pg.file, b).is_ok());
                if !pg.ready && !w.notes.contains(&note) {
                    w.notes.push(note);
                } else if pg.ready {
                    w.notes.retain(|n| n != &note);
                }
                return;
            }
            if let Some(b) = jpeg {
                let f = dir.join(format!("{:016x}.jpg", pg.hash));
                if crate::engine::vault::write(&f, b).is_ok() {
                    if pg.original.is_none() {
                        pg.original = Some(pg.file.clone());
                    }
                    pg.file = f.to_string_lossy().to_string();
                }
            }
            pg.ready = true;
        }
    }

    /// Присоединяет к работе другие файлы: фото — как страницы, документы — текстом.
    pub fn attach_sources(&self, w: &mut Work, paths: &[String]) {
        #[cfg(windows)]
        let _reader_image = crate::engine::subject_windows::document_batch();
        for p in paths {
            if *p == w.path || w.sources.contains(p) {
                continue;
            }
            let bytes = match crate::engine::vault::read_document(p) {
                Ok(b) => b,
                Err(e) => {
                    w.unavailable = format!("Не удалось открыть «{}»: {}", file_name(p), e);
                    w.notes.push(w.unavailable.clone());
                    // Не потерять путь при следующем сохранении сеанса.
                    w.sources.push(p.clone());
                    w.source_stamps.push(crate::engine::revision::stamp(p));
                    continue;
                }
            };
            if let Err(e) = self.attach_one(w, p, &bytes) {
                w.unavailable = e.clone();
                w.notes.push(e);
            }
        }
        self.finish_bundle(w);
    }

    pub(in crate::engine) fn finish_bundle(&self, w: &mut Work) {
        self.reset_transcript(w);
        self.load_cached_transcripts(w);
    }

    /// При подтверждении ошибка не проглатывается: неполный комплект в список не попадает.
    pub(in crate::engine) fn attach_one(
        &self,
        w: &mut Work,
        p: &String,
        bytes: &[u8],
    ) -> Result<(), String> {
        let (sid, rev, sha) =
            crate::engine::revision::keys(&w.submission_id, &w.revision, p, bytes);
        w.submission_id = sid;
        w.revision = rev;
        w.file_digests.push(sha);
        w.source_stamps.push(crate::engine::revision::stamp(p));
        w.sources.push(p.clone());
        w.source_hashes.push((fnv(bytes), bytes.len() as u64));
        w.size += bytes.len() as u64;
        let facts = crate::engine::parser_worker::file_facts(p, bytes)?;
        for k in facts.kinds {
            if !w.extra_kinds.contains(&k) {
                w.extra_kinds.push(k);
            }
        }
        if let Some(f) = facts.excel {
            w.xlsx.push((file_name(p), f));
        }
        if docx::is_image(p) {
            let pages = self.standalone_pages(p, bytes)?;
            w.images += pages.len();
            w.pages.extend(pages);
            return Ok(());
        }
        let ex = extract_safe(p, bytes)?;
        if ex.needs_pdf {
            // текст PDF прочитает интерфейс и пришлёт через set_source_text
            w.pending_pdf.push(p.clone());
            return Ok(());
        }
        if facts.may_have_pictures
            && (bytes.starts_with(b"PK") || (ex.images > 0 && ext_of(p) == "ppt"))
        {
            w.pages.extend(self.media_pages(p, bytes)?);
        }
        for u in facts.urls {
            if !w.urls.contains(&u) {
                w.urls.push(u);
            }
        }
        let head = format!("\n\n=== Файл «{}» ===\n", file_name(p));
        self.reset_transcript(w);
        w.visible = format!("{}{}{}", w.visible, head, work_text(p, bytes, &ex))
            .trim()
            .to_string();
        w.marked = format!("{}{}{}", w.marked, head, ex.marked)
            .trim()
            .to_string();
        w.hidden.extend(ex.hidden());
        w.images += ex.images;
        for n in ex.notes {
            w.notes.push(format!("{}: {}", file_name(p), n));
        }
        Ok(())
    }

    pub fn transcript_cache(&self, hash: u64) -> PathBuf {
        self.pages_dir()
            .join(format!("{:016x}-ocr-latex-v3.txt", hash))
    }

    pub(super) fn load_cached_transcripts(&self, w: &mut Work) {
        if w.pages.is_empty() || w.transcribed {
            return;
        }
        let mut texts = Vec::new();
        for pg in &w.pages {
            match crate::engine::vault::read_to_string(self.transcript_cache(pg.hash)) {
                Ok(t) if !t.trim().is_empty() => texts.push(t),
                _ => return,
            }
        }
        apply_transcript(w, &texts);
    }

    pub(in crate::engine) fn reset_transcript(&self, w: &mut Work) {
        if !w.transcript.is_empty() {
            if let Some(b) = w.visible.strip_suffix(&w.transcript) {
                w.visible = b.to_string();
            }
            if let Some(b) = w.marked.strip_suffix(&w.transcript) {
                w.marked = b.to_string();
            }
            w.transcript.clear();
        }
        w.transcribed = false;
    }
}
