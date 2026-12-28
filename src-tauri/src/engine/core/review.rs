//! Оценивание, подтверждения и снимки предложенного решения.
use super::*;

impl Core {
    pub fn free_rubric(&self, w: &Work) -> Json {
        if !w.free_check() {
            return Json::Null;
        }
        let st = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        crate::engine::free_rubric::selected(w, st.get("free_rubric"))
    }

    /// Шаблон свободной проверки никогда не заимствует ключ или рубрику задания.
    pub fn rubric_for(&self, ws: &Workspace, w: &Work) -> Rubric {
        if w.free_check() {
            return Rubric::from_json(&self.free_rubric(w));
        }
        let Some(set) = self.set_for_work(ws, w) else {
            return Rubric::default();
        };
        Rubric::from_json(self.settings().get("rubrics").get(&set.id))
    }

    /// Подходит ли набор заданий группе работы: «для всех», для этой группы или её направления.
    pub fn set_fits(&self, s: &AssignmentSet, group: &str, program: &str) -> bool {
        s.scope.is_empty() || s.scope == group || (!program.is_empty() && s.scope == program)
    }

    pub fn program_of(&self, group: &str) -> String {
        self.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .program_of(group)
    }

    pub fn free_check(&self, wid: &str) -> bool {
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.works.iter().any(|w| w.id == wid && w.free_check())
    }

    /// Строгая граница семестра действует и при прямом вызове API.
    pub(in crate::engine) fn check_work_selection(
        ws: &Workspace,
        p: &Json,
        current: &str,
    ) -> Result<(), String> {
        if p.get("free_check").bool_or(false) {
            return Ok(());
        }
        let semester = p.get("semester").as_str().unwrap_or(current).trim();
        let code = p.get("code").as_str().unwrap_or("");
        if !code.is_empty()
            && !ws.sets.iter().any(|s| {
                s.semester == semester && (s.id == code || (semester.is_empty() && s.code == code))
            })
        {
            return Err("Задание не относится к выбранному семестру. Выберите его заново.".into());
        }
        if (!semester.is_empty() || !ws.sets.is_empty())
            && !ws.sets.iter().any(|s| s.semester == semester)
        {
            return Err(
                "Выберите семестр с загруженными заданиями или режим «Без задания».".into(),
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn check_work_semesters(
        &self,
        ws: &Workspace,
        ids: &[String],
    ) -> Result<(), String> {
        for w in ws.works.iter().filter(|w| ids.contains(&w.id)) {
            if !w.unavailable.is_empty() {
                return Err(w.unavailable.clone());
            }
            if w.free_check() {
                continue;
            }
            if (!w.semester.is_empty() || ws.sets.iter().any(|s| !s.semester.is_empty()))
                && self.set_for_work(ws, w).is_none()
            {
                return Err(format!("Для «{}» нет задания в выбранном семестре. Уточните семестр на шаге 2 или выберите «Без задания».", w.name));
            }
        }
        Ok(())
    }

    /// Набор заданий, к которому относится работа.
    pub fn set_for_work<'a>(&self, ws: &'a Workspace, w: &Work) -> Option<&'a AssignmentSet> {
        if w.free_check() || ws.sets.is_empty() {
            return None;
        }
        // Даже запасной подбор по тексту и группе не выходит за границы партии.
        let in_term = || ws.sets.iter().filter(|s| s.semester == w.semester);
        if let Some(id) = &w.assignment {
            if let Some(s) = in_term().find(|s| &s.id == id) {
                return Some(s);
            }
            // В старых сессиях ручной выбор мог хранить шифр, а не ключ.
            if let Some(s) = in_term().find(|s| w.semester.is_empty() && &s.code == id) {
                return Some(s);
            }
            if ws.sets.iter().any(|s| &s.id == id) {
                return None;
            }
        }
        let program = self.program_of(&w.group);
        let mut cands: Vec<_> = in_term()
            .filter(|s| self.set_fits(s, &w.group, &program))
            .collect();
        if cands.is_empty() {
            cands.extend(in_term());
        }
        // точное совпадение группы важнее направления, направление важнее «для всех»
        let rank = |s: &AssignmentSet| {
            if s.scope == w.group {
                0
            } else if !s.scope.is_empty() {
                1
            } else {
                2
            }
        };
        if let Some(code) = text::find_work_code(&w.name).or_else(|| text::find_work_code(&w.group))
        {
            if let Some(s) = cands
                .iter()
                .filter(|s| s.code == code)
                .min_by_key(|s| rank(s))
            {
                return Some(s);
            }
        }
        if cands.len() == 1 {
            return cands.first().copied();
        }
        // по содержимому
        let mut best: Option<&AssignmentSet> = None;
        let mut best_s = -1.0;
        for s in cands {
            let t: String = s
                .variants
                .values()
                .map(|v| v.task_visible.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let sc = text::word_overlap(&t, &w.visible);
            if sc > best_s {
                best_s = sc;
                best = Some(s);
            }
        }
        best
    }

    /// Автор файла (или кто его менял) — другой студент той же группы, а не владелец работы.
    pub(super) fn foreign_author(
        &self,
        ws: &Workspace,
        w: &Work,
        metas: &[crate::engine::meta::FileMeta],
    ) -> Option<detect::Evidence> {
        let norm = |s: &str| s.to_lowercase().replace('ё', "е");
        let words = |s: &str| {
            norm(s)
                .split(|c: char| !c.is_alphabetic())
                .filter(|x| x.chars().count() >= 3)
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
        };
        let me = self.quick_student(w);
        let mine: Vec<String> = words(&me);
        let my_surname = mine.first().cloned().unwrap_or_default();
        for m in metas {
            for person in [&m.creator, &m.last_by] {
                let pw = words(person);
                if pw.is_empty() || (!my_surname.is_empty() && pw.contains(&my_surname)) {
                    continue;
                }
                for o in ws
                    .works
                    .iter()
                    .filter(|o| o.id != w.id && o.group == w.group)
                {
                    let other = self.quick_student(o);
                    let ow = words(&other);
                    let Some(sur) = ow.first() else { continue };
                    if sur == &my_surname || sur.chars().count() < 4 {
                        continue;
                    }
                    // «Пряничков Семён», «Семён Пряничков», «Пряничков С.» или одна фамилия
                    let first_ok = ow
                        .get(1)
                        .map(|f| {
                            pw.contains(f)
                                || pw.len() == 1
                                || norm(person)
                                    .contains(&format!(" {}.", f.chars().next().unwrap_or(' ')))
                        })
                        .unwrap_or(true);
                    if pw.contains(sur) && first_ok {
                        return Some(detect::Evidence {
                            kind: "author".into(),
                            weight: "medium".into(),
                            what: format!("В свойствах файла «{}» {} — «{}», а это другой студент группы ({}). Проверьте, не чужая ли работа", m.file, if person == &m.creator { "автор" } else { "последним изменял" }, person.trim(), other),
                            snippet: String::new(),
                        });
                    }
                }
            }
        }
        None
    }

    /// Студент работы без полного разбора (scan сам зовёт это — нельзя звать student_of).
    pub(super) fn quick_student(&self, w: &Work) -> String {
        if let Some(author) = w.approved_authors.first() {
            return self
                .journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .author_name(&w.group, author);
        }
        if !w.student.is_empty() {
            return w.student.clone();
        }
        let v = text::find_variant_in_name(&w.name);
        self.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .student_for(&w.group, &w.name, v.as_deref())
            .0
    }

    pub fn scan(&self, ws: &Workspace, w: &Work) -> Scan {
        let set = self.set_for_work(ws, w);
        let markers = if w.free_check() {
            Vec::new()
        } else {
            self.settings().get("custom_markers").str_list()
        };
        let mut sc = detect::scan_work(&w.visible, &w.hidden, &w.name, set, &markers);
        if w.free_check() {
            // Невидимый текст не является копией условия. Инъекции и признаки ИИ сохраняем.
            sc.evidence.retain(|e| e.kind != "hidden_copy");
            sc.variant_notes.clear();
            sc.variant_source.clear();
            sc.variant_used = None;
            sc.variant_in_name = None;
            sc.variant_in_text = None;
        }
        // свойства файлов: автор, программа, примечания; следы генераторов и нейросетей
        let metas: Vec<crate::engine::meta::FileMeta> = std::iter::once(&w.path)
            .chain(w.sources.iter())
            .filter_map(|p| crate::engine::meta::cached(p))
            .collect();
        let task_all: String = set
            .map(|s| {
                s.variants
                    .values()
                    .map(|v| v.task_visible.to_lowercase().replace('ё', "е"))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let template_gens: Vec<&str> = match set {
            Some(st) => ws
                .tasks
                .iter()
                .filter(|t| t.set_id() == st.id)
                .filter_map(|t| crate::engine::meta::cached(&t.path))
                .filter_map(|m| m.generator().map(|g| g.label))
                .collect(),
            None => Vec::new(),
        };
        detect::meta_evidence(&metas, sc.word_count, &task_all, &template_gens, &mut sc);
        // автор файла — другой студент той же группы: возможно, чужая работа
        if let Some(e) = self.foreign_author(ws, w, &metas) {
            sc.evidence.push(e);
        }
        // вариант, назначенный студенту в списке группы
        if let Some((student, rv)) = self.roster_variant(w).filter(|_| !w.free_check()) {
            let declared = sc.variant_in_name.clone().or(sc.variant_in_text.clone());
            match declared {
                None => {
                    if set
                        .map(|s| s.variants.contains_key(&rv) || s.variants.len() == 1)
                        .unwrap_or(true)
                    {
                        sc.variant_used = Some(rv.clone());
                        sc.variant_source = "roster".into();
                    }
                }
                Some(d) if d != rv => sc.variant_notes.push(format!(
                    "По списку группы у студента {} вариант {}, а в работе указан вариант {}",
                    student, rv, d
                )),
                _ => {}
            }
        }
        // какие файлы нужно было сдать и какие сданы
        let mut have: Vec<(String, String)> = std::iter::once(&w.path)
            .chain(w.sources.iter())
            .chain(w.pending_pdf.iter())
            .map(|p| (detect::file_kind(p).to_string(), file_name(p)))
            .collect();
        have.extend(w.extra_kinds.iter().cloned());
        // рисунок в документе (экспорт из draw.io, скриншот схемы) тоже считается схемой
        if w.images > 0 || w.pages.iter().any(|p| p.src == w.path) {
            have.push(("drawio".to_string(), "рисунок в документе".to_string()));
        }
        for u in w.all_urls() {
            let l = u.to_lowercase();
            let k = if l.contains("docs.google.com/spreadsheets") || l.contains("/spreadsheet") {
                "excel"
            } else if l.contains("docs.google.com/document") {
                "word"
            } else if l.contains("docs.google.com/presentation") {
                "powerpoint"
            } else if l.contains("diagrams.net") || l.contains("draw.io") {
                "drawio"
            } else {
                continue;
            };
            have.push((k.to_string(), "по ссылке".to_string()));
        }
        // в список файлов — только файлы и ссылки, без «фигур в документе» и т.п.
        sc.submitted_files = have
            .iter()
            .filter(|(_, n)| !n.ends_with("в документе") && n != "вставлен в документ")
            .map(|(k, n)| {
                format!(
                    "{} — {}",
                    n,
                    if k == "drawio" {
                        "схема"
                    } else {
                        detect::kind_label(k)
                    }
                )
            })
            .collect();
        // где формулы в Excel — и без загруженного задания
        if set.is_none() {
            self.excel_checks(w, "", &mut sc);
        }
        if let Some(set) = set {
            // текст условия варианта (или общий для всех вариантов)
            let task_text: String = match sc.variant_used.as_ref().and_then(|v| set.variant(v)) {
                Some(v) => v.task_visible.clone(),
                None => set
                    .variants
                    .values()
                    .next()
                    .map(|v| v.task_visible.clone())
                    .unwrap_or_default(),
            };
            self.excel_checks(w, &task_text, &mut sc);
            let groups = match sc.variant_used.as_ref().and_then(|v| set.variant(v)) {
                Some(v) => detect::required_files(&v.task_visible),
                None => {
                    // вариант не определён — только то, что требуют все варианты
                    let all: Vec<Vec<Vec<&'static str>>> = set
                        .variants
                        .values()
                        .map(|v| detect::required_files(&v.task_visible))
                        .collect();
                    match all.first() {
                        Some(first) => first
                            .iter()
                            .filter(|g| all.iter().all(|a| a.contains(g)))
                            .cloned()
                            .collect(),
                        None => Vec::new(),
                    }
                }
            };
            for g in groups {
                let label = g
                    .iter()
                    .map(|k| detect::kind_label(k))
                    .collect::<Vec<_>>()
                    .join(" или ");
                sc.required_files.push(label.clone());
                if !g.iter().any(|k| have.iter().any(|(h, _)| h == k)) {
                    sc.missing_files.push(label);
                }
            }
        }
        self.style_check(ws, w, &mut sc);
        sc
    }

    /// Проверка Excel без нейросети: формулы там, где условие требует расчётов,
    /// и диаграмма нужного вида.
    pub(super) fn excel_checks(&self, w: &Work, task: &str, sc: &mut Scan) {
        let has_xlsx = !w.xlsx.is_empty();
        // где у студента формулы — всегда, как факт: они могут стоять не в тех ячейках,
        // что в образце, и модель не должна делать вывод «формул нет»
        for (file, f) in &w.xlsx {
            let pre = if w.xlsx.len() > 1 {
                format!("{}: ", file)
            } else {
                String::new()
            };
            if f.formulas > 0 {
                sc.excel_ok.push(format!(
                    "{}формул в книге: {}; где: {}{}",
                    pre,
                    f.formulas,
                    f.places.join("; "),
                    if f.funcs.is_empty() {
                        String::new()
                    } else {
                        format!("; функции: {}", f.funcs.join(", "))
                    }
                ));
            } else if f.constants > 0 {
                sc.excel_ok.push(format!(
                    "{}в книге нет ни одной формулы — все значения вписаны вручную",
                    pre
                ));
            }
        }
        if detect::task_needs_formulas(task) && has_xlsx {
            for (file, f) in &w.xlsx {
                let pre = if w.xlsx.len() > 1 {
                    format!("{}: ", file)
                } else {
                    String::new()
                };
                if f.formulas == 0 && f.constants >= 4 {
                    sc.excel_findings.push(format!(
                        "{}в Excel нет ни одной формулы — все числа вбиты вручную",
                        pre
                    ));
                    continue;
                }
                for m in &f.mixed {
                    sc.excel_findings.push(format!(
                        "{}значения без формул в {} (соседние ячейки столбца считаются формулами)",
                        pre, m
                    ));
                }
                for t in &f.totals {
                    sc.excel_findings
                        .push(format!("{}итог без формулы: {}", pre, t));
                }
                if f.formulas > 0 && f.mixed.is_empty() && f.totals.is_empty() {
                    sc.excel_ok
                        .push(format!("{}расчёты сделаны формулами", pre));
                }
            }
        }
        if let Some(want) = detect::task_chart(task) {
            // диаграммы из Excel и вставленные в Word/PowerPoint
            let mut kinds: Vec<String> = w
                .xlsx
                .iter()
                .flat_map(|(_, f)| f.charts.iter().cloned())
                .collect();
            for line in w.visible.lines() {
                if let Some(rest) = line.trim_start_matches('[').strip_prefix("Диаграмма: ")
                {
                    kinds.extend(
                        rest.split([',', ';'])
                            .next()
                            .unwrap_or("")
                            .split(" + ")
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty() && x != "тип не определён"),
                    );
                }
            }
            // диаграмма, вставленная картинкой (описала модель с поддержкой изображений)
            let pic = w.transcript.to_lowercase().contains("диаграмм");
            kinds.sort();
            kinds.dedup();
            let has_any = !kinds.is_empty() || w.visible.contains("Диаграмма: ") || pic;
            if !has_any {
                if work_has_partial_visuals(w) {
                    sc.format_review.push("В этом формате диаграмма не распознана автоматически. Проверьте её в исходнике, отсутствие не доказано.".into());
                } else if has_xlsx || w.visible.trim().len() > 0 {
                    sc.excel_findings
                        .push("по условию нужна диаграмма, а в работе её нет".into());
                }
            } else if !want.is_empty() {
                let ok = want
                    .iter()
                    .any(|root| kinds.iter().any(|k| k.contains(root)));
                if !ok {
                    let names: Vec<&str> = want
                        .iter()
                        .map(|r| match *r {
                            "кругов" => "круговая",
                            "гистограмм" => "гистограмма",
                            "точечн" => "точечная",
                            "кольцев" => "кольцевая",
                            "лепестк" => "лепестковая",
                            "график" => "график",
                            x => x,
                        })
                        .collect();
                    if work_has_partial_visuals(w) {
                        sc.format_review.push(format!("Нужно сверить тип диаграммы «{}» в исходном файле; доступные данные могут быть неполными.", names.join(" / ")));
                    } else {
                        sc.excel_findings.push(format!(
                            "нужна диаграмма вида «{}», а построена: {}",
                            names.join(" / "),
                            if kinds.is_empty() {
                                "вид не определён".to_string()
                            } else {
                                kinds.join(", ")
                            }
                        ));
                    }
                } else {
                    sc.excel_ok.push(format!(
                        "диаграмма нужного вида есть ({})",
                        kinds.join(", ")
                    ));
                }
            } else {
                sc.excel_ok.push(format!(
                    "диаграмма есть ({})",
                    if kinds.is_empty() {
                        "вид не определён".to_string()
                    } else {
                        kinds.join(", ")
                    }
                ));
            }
        }
    }

    pub fn compute_plagiarism(&self) {
        self.compute_plagiarism_inner(true);
    }

    pub(super) fn compute_plagiarism_inner(&self, refinalize: bool) {
        let threshold = self
            .settings()
            .get("penalties")
            .get("plagiarism_threshold")
            .f64_or(0.6);
        let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        // описания картинок внутри документов не сравниваем: у всех студентов
        // одни и те же скриншоты, а модель описывает их похожими словами
        let hashes: Vec<HashSet<u64>> = ws
            .works
            .iter()
            .map(|w| w.comparison_material().hashes())
            .collect();
        // Похожие работы и тексты заданий группируем по семестрам. Сверка
        // с архивом прошлых лет настраивается отдельно.
        let mut batches = std::collections::BTreeMap::<String, Vec<usize>>::new();
        let scopes: Vec<_> = ws
            .works
            .iter()
            .map(|w| crate::engine::document_review::scope(self, &ws, w))
            .collect();
        for (i, scope) in scopes.iter().enumerate() {
            batches.entry(scope.clone()).or_default().push(i);
        }
        let mut pairs = Vec::new();
        let mut comparison_ignored = HashMap::new();
        for (scope, indices) in batches {
            let selected = self.set_for_work(&ws, &ws.works[indices[0]]);
            let tasks: Vec<String> = selected
                .into_iter()
                .flat_map(|s| {
                    s.variants
                        .values()
                        .flat_map(|v| [v.task_visible.clone(), v.key.clone()])
                        .chain([s.example.clone(), s.general_key.clone()])
                })
                .collect();
            let task_set: HashSet<_> = tasks.iter().flat_map(|t| detect::shingle_set(t)).collect();
            let subset = indices.iter().map(|&i| hashes[i].clone()).collect();
            let (detected, ignored) = detect::plagiarism(subset, task_set, threshold);
            comparison_ignored.insert(scope.clone(), Arc::new(ignored));
            for p in detected {
                pairs.push((
                    ws.works[indices[p.a]].id.clone(),
                    ws.works[indices[p.b]].id.clone(),
                    p.score,
                ));
            }
        }
        // Общее вложение может занимать почти весь извлечённый текст (например,
        // пустой отчёт Word и разные расчёты Excel). Не учитываем этот текст
        // повторно как самостоятельную улику. Полные копии показываем отдельно.
        let bundles: Vec<_> = ws.works.iter().map(Work::bundle).collect();
        let mut partial = HashSet::new();
        let mut shared = HashSet::new();
        let mut copies = Vec::new();
        for (i, a) in ws.works.iter().enumerate() {
            for (j, b) in ws.works.iter().enumerate().skip(i + 1) {
                if scopes[i] != scopes[j] {
                    continue;
                }
                let (Some(left), Some(right)) = (&bundles[i], &bundles[j]) else {
                    continue;
                };
                if left == right {
                    copies.push((a.id.clone(), b.id.clone(), 1.0));
                } else if left.iter().any(|file| right.binary_search(file).is_ok()) {
                    shared.extend([a.id.clone(), b.id.clone()]);
                    partial.insert((a.id.clone(), b.id.clone()));
                }
            }
        }
        let replaced: HashSet<_> = copies
            .iter()
            .map(|(a, b, _)| (a.clone(), b.clone()))
            .collect();
        pairs.retain(|(a, b, _)| {
            let pair = (a.clone(), b.clone());
            !partial.contains(&pair) && !replaced.contains(&pair)
        });
        pairs.extend(copies);
        ws.shared_files = shared;
        // одна и та же работа пары, сданная обоими напарниками, — не списывание
        let authors: HashMap<String, Vec<String>> = ws
            .works
            .iter()
            .map(|w| (w.id.clone(), self.authors(&ws, w).0))
            .collect();
        let mut team_dups: Vec<(String, String)> = Vec::new();
        pairs.retain(|(a, b, _)| {
            let (x, y) = (
                authors.get(a).cloned().unwrap_or_default(),
                authors.get(b).cloned().unwrap_or_default(),
            );
            let same_team = (x.len() > 1 || y.len() > 1) && x.iter().any(|n| y.contains(n));
            if same_team {
                team_dups.push((a.clone(), b.clone()));
            }
            !same_team
        });
        ws.plag = pairs;
        ws.comparison_ignored = comparison_ignored;
        ws.team_dups = team_dups;
        // Archive comparison is an explicit teacher action; old records may not
        // identify subjects/cohorts, so never mix them into this automatic pass.
        ws.archive_hits.clear();
        drop(ws);
        if refinalize {
            self.refinalize_plag();
        }
    }

    /// Пересчитывает итог проверенных работ, у которых есть совпадения или
    /// «2» за списывание: состав одинаковых и правило могли измениться.
    /// Пересчитать итог всех проверенных работ (после смены правил).
    pub fn refinalize_all(&self) {
        let ids: Vec<String> = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            ws.outcomes
                .iter()
                .filter(|(_, o)| o.status == "done" && !o.llm.is_null())
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in ids {
            let _ = self.refinalize(&id);
        }
    }

    pub fn refinalize_plag(&self) {
        let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let changes: Vec<_> = ws
            .outcomes
            .iter()
            .filter(|(_, o)| {
                o.status == "done"
                    && !o.llm.is_null()
                    && o.override_grade.is_none()
                    && o.override_violation.is_empty()
                    && o.ai_decision.is_empty()
                    && o.review_confirmation.is_empty()
            })
            .map(|(id, _)| (id.clone(), self.plag_for(&ws, id)))
            .collect();
        for (id, matches) in changes {
            let Some(o) = ws.outcomes.get_mut(&id) else {
                continue;
            };
            // Alter only the live comparison observation. A previous grade
            // (including any legacy penalty) is not silently recalculated.
            if o.plag == matches {
                continue;
            }
            o.plag = matches;
            o.review
                .retain(|r| !r.starts_with("Сверьте совпадение с другой работой:"));
            if !o.plag.is_empty() {
                let list = o
                    .plag
                    .iter()
                    .map(|(n, s)| format!("{} ({} %)", n, (s * 100.0).round()))
                    .collect::<Vec<_>>()
                    .join(", ");
                o.review.push(format!(
                    "Сверьте совпадение с другой работой: {list}. Автоматического штрафа нет."
                ));
            }
        }
    }

    /// Совпадения работы с другими и решение, наказывать ли за них:
    /// в настройках задано, сколько одинаковых работ можно зачесть.
    pub fn plag_info(&self, ws: &Workspace, id: &str) -> PlagInfo {
        PlagInfo {
            list: self.plag_for(ws, id),
        }
    }

    pub fn plag_for(&self, ws: &Workspace, id: &str) -> Vec<(String, f64)> {
        ws.plag
            .iter()
            .filter_map(|(a, b, s)| {
                let other = if a == id {
                    b
                } else if b == id {
                    a
                } else {
                    return None;
                };
                let w = ws.works.iter().find(|w| &w.id == other)?;
                Some((
                    format!(
                        "{}{}",
                        if w.group.is_empty() {
                            String::new()
                        } else {
                            format!("{}/", w.group)
                        },
                        w.name
                    ),
                    *s,
                ))
            })
            .collect()
    }

    // -------------------------------------------------------------- итоговая оценка

    /// Доводы модели об ИИ, которые действительно есть в тексте работы.
    /// Возвращает (подтверждённые [(довод, фрагмент)], неподтверждённые).
    pub fn verify_model_evidence(w: &Work, llm: &Json) -> (Vec<(String, String)>, Vec<String>) {
        let mut ok = Vec::new();
        let mut bad = Vec::new();
        for row in crate::engine::evidence::ai_details(&w.visible, llm) {
            let item = row.get("text").str_or("");
            // Для обвинения в ИИ одной цифры или короткого слова недостаточно.
            let quote = row
                .get("quotes")
                .as_arr()
                .iter()
                .filter_map(|q| q.get("text").as_str())
                .find(|q| q.chars().count() >= 6 && text::norm(q).split_whitespace().count() >= 2);
            if let Some(q) = quote.filter(|_| !crate::engine::evidence::rejected(&row)) {
                ok.push((
                    item,
                    text::snippet_around(&w.visible, q, 90).unwrap_or_default(),
                ));
            } else {
                bad.push(item);
            }
        }
        (ok, bad)
    }

    /// Применяет правила преподавателя к ответу модели.
    /// `decision` — решение преподавателя по подозрению на ИИ («», keep, two).
    pub fn finalize(
        &self,
        w: &Work,
        scan: &Scan,
        llm: &Json,
        pinfo: &PlagInfo,
        decision: &str,
    ) -> Verdict {
        let plag = &pinfo.list;
        let st = self.settings();
        let pen = st.get("penalties");
        let half = st.get("half_grades").bool_or(true);
        let mut grade = norm_grade(llm.get("grade").f64_or(2.0), half);
        let mut reasons: Vec<String> = Vec::new();
        let mut violation = String::new();
        let mut review: Vec<String> = scan.format_review.clone();
        if llm
            .get("grade_confidence")
            .as_f64()
            .is_some_and(|n| (0.0..0.6).contains(&n))
        {
            review.push("Низкая самооценка уверенности модели в балле — проверьте вручную.".into());
        }
        if llm.get("rubric").as_arr().iter().any(|r| {
            r.get("confidence")
                .as_f64()
                .is_some_and(|n| (0.0..0.6).contains(&n))
        }) {
            review.push(
                "Низкая самооценка уверенности по критерию рубрики — проверьте вручную.".into(),
            );
        }
        #[cfg(not(feature = "journal-only"))]
        if llm.get("_course_material_review").bool_or(false) {
            review.push(
                "Материалы курса: проверьте вывод и источники вручную; балл модели — черновой."
                    .into(),
            );
        }
        crate::engine::subject::apply(
            llm.get("subject_check"),
            &mut grade,
            half,
            &mut reasons,
            &mut review,
        );
        let (checked, bad) = crate::engine::evidence::counts(llm);
        if bad > 0 {
            review.push(format!(
                "Не подтверждено цитат: {} из {}. Спорные доводы исключены, проверьте оценку.",
                bad, checked
            ));
        }
        if llm.get("deductions_incomplete").bool_or(false) && llm.get("rubric_grade").is_null() {
            review.push("Модель не разделила снижения по ошибкам. Сохранены только известные обоснованные снижения.".into());
        }
        if llm.get("rubric_incomplete").bool_or(false) {
            review.push("Рубрика заполнена не полностью или неоднозначно. Проверьте критерии и оценку модели.".into());
        }
        let g = |x: f64| fmt_grade(x);

        // ограничения «максимум»
        let cap = |max: f64, why: String, grade: &mut f64, reasons: &mut Vec<String>| {
            if *grade > max {
                *grade = max;
            }
            if !reasons.contains(&why) {
                reasons.push(why);
            }
        };
        let lname = format!("{} {}", w.name, w.group)
            .to_lowercase()
            .replace('ё', "е");
        for c in st.get("caps").as_arr() {
            if !c.get("enabled").bool_or(true)
                || c.get("pattern").as_str()
                    == Some("позже срок|после срок|опоздан|просроч|не в срок")
            {
                continue;
            }
            let hit = c
                .get("pattern")
                .str_or("")
                .split('|')
                .map(|x| x.trim().to_lowercase().replace('ё', "е"))
                .filter(|x| !x.is_empty())
                .any(|x| lname.contains(&x));
            if hit {
                let label = c.get("label").str_or("Ограничение по правилу");
                if c.get("mode").str_or("max") == "minus" {
                    // «минус N баллов» (например, за опоздание), но не ниже 2
                    let n = c.get("max").f64_or(1.0).clamp(0.5, 3.0);
                    grade = (grade - n).max(2.0);
                    if !reasons.contains(&label) {
                        reasons.push(label);
                    }
                } else {
                    cap(c.get("max").f64_or(3.0), label, &mut grade, &mut reasons);
                }
            }
        }
        let rules = st.get("rules").clone();
        let mw = rules.get("min_words");
        if mw.get("enabled").bool_or(false)
            && scan.word_count < mw.get("words").i64_or(150).max(1) as usize
        {
            // A word count describes extracted text, not completed tasks.
            review.push(format!("Извлечено {} слов (порог {}). Сверьте фактический объём и изображения; автоматического штрафа нет.",scan.word_count,mw.get("words").i64_or(150)));
        }
        let ss = rules.get("screenshots");
        if ss.get("enabled").bool_or(false) && scan.task_needs_images && w.images == 0 {
            if work_has_partial_visuals(w) {
                review.push("Скриншоты в этом формате автоматически не распознаются. Проверьте исходник, отсутствие не доказано.".into());
            } else {
                let m = ss.get("max").f64_or(4.0);
                cap(m, format!("В условии нужны скриншоты, а в работе нет ни одного изображения — максимум «{}»", g(m)), &mut grade, &mut reasons);
            }
        }
        let xr = rules.get("excel_checks");
        let mut findings = scan.excel_findings.clone();
        let failures = llm
            .get("subject_check")
            .get("excel")
            .as_arr()
            .iter()
            .filter(|r| r.get("status").as_str() == Some("fail"))
            .count();
        if failures > 0 {
            findings.push(format!("не пройдено контрольных подстановок: {failures}"));
        }
        if !findings.is_empty() {
            let list = findings.join("; ");
            if xr.get("enabled").bool_or(true) {
                let m = xr.get("max").f64_or(4.0);
                cap(
                    m,
                    format!("Проверка Excel: {} — максимум «{}»", list, g(m)),
                    &mut grade,
                    &mut reasons,
                );
            } else {
                reasons.push(format!("Проверка Excel: {}", list));
            }
        }
        // Deadline calculations are suggestions in the local document review. A
        // teacher must verify the time and explicitly save a grade.
        let mf = rules.get("missing_files");
        if mf.get("enabled").bool_or(true) && !scan.missing_files.is_empty() {
            let m = mf.get("max").f64_or(3.0);
            cap(
                m,
                format!(
                    "Не сдан обязательный файл по условию: {} — максимум «{}»",
                    scan.missing_files.join(", "),
                    g(m)
                ),
                &mut grade,
                &mut reasons,
            );
        }
        let vcap = st.get("variant_missing_cap").f64_or(3.0);
        if !w.free_check()
            && vcap > 0.0
            && scan.variant_in_text.is_none()
            && scan.variant_in_name.is_none()
        {
            cap(vcap, format!("Номер варианта не указан ни в названии файла, ни в тексте работы — максимум «{}»", g(vcap)), &mut grade, &mut reasons);
        }
        for n in &scan.variant_notes {
            reasons.push(n.clone());
        }
        if scan.variant_source == "roster" {
            reasons.push(format!(
                "Номер варианта в работе не указан — проверено по варианту {} из списка группы",
                scan.variant_used.clone().unwrap_or_default()
            ));
        }
        if st.get("completeness_rules").bool_or(true)
            && !llm.get("unverified_completeness").bool_or(false)
        {
            let c = llm.get("completeness").i64_or(100);
            if c < 34 {
                cap(
                    2.0,
                    format!("Выполнено менее трети работы (~{} %)", c),
                    &mut grade,
                    &mut reasons,
                );
            } else if c < 60 {
                cap(
                    3.0,
                    format!("Выполнено около половины работы (~{} %) — максимум «3»", c),
                    &mut grade,
                    &mut reasons,
                );
            }
        }
        let mut wrong_variant: Option<String> = None;
        if let (Some(b), Some(d)) = (
            &scan.best_match_variant,
            scan.variant_in_name
                .as_ref()
                .or(scan.variant_in_text.as_ref()),
        ) {
            if b != d
                && scan.best_match_score - scan.declared_match_score > 0.25
                && scan.declared_match_score < 0.3
            {
                let wv = rules.get("wrong_variant");
                let why = format!(
                    "По содержанию работа похожа на вариант {}, а указан вариант {}",
                    b, d
                );
                wrong_variant = Some(why.clone());
                if wv.get("enabled").bool_or(false) {
                    let m = wv.get("max").f64_or(2.0);
                    cap(
                        m,
                        format!("{} — выполнен чужой вариант, максимум «{}»", why, g(m)),
                        &mut grade,
                        &mut reasons,
                    );
                } else {
                    reasons.push(why);
                }
            }
        }
        let _ = wrong_variant;
        let content_grade = grade;

        // ---- признаки ИИ ----------------------------------------------------
        let conf = {
            let c = llm.get("ai_confidence").f64_or(0.0);
            if c > 1.0 {
                c / 100.0
            } else {
                c
            }
        };
        let thr = pen.get("ai_confidence").f64_or(0.7);
        let (model_ok, model_bad) = Core::verify_model_evidence(w, llm);
        let scan_signs: Vec<&crate::engine::detect::Evidence> = scan
            .evidence
            .iter()
            .filter(|e| {
                (e.weight == "strong" || e.weight == "medium")
                    && matches!(e.kind.as_str(), "marker" | "leak")
            })
            .collect();
        for e in scan.evidence.iter().filter(|e| {
            matches!(
                e.kind.as_str(),
                "style"
                    | "style_jump"
                    | "placeholder"
                    | "meta"
                    | "prompt_leak"
                    | "hidden_copy"
                    | "injection"
            )
        }) {
            review.push(format!("Наблюдение для ручной сверки: {}", e.what));
        }
        for e in scan.evidence.iter().filter(|e| e.kind == "author") {
            review.push(e.what.clone());
        }
        // Наличие признака автопроверки не подтверждает чужую цитату модели.
        let model_says = llm.get("ai_detected").bool_or(false);
        let model_trusted = model_says && !model_ok.is_empty();
        if model_says && !model_trusted {
            review.push(format!(
                "Нейросеть предложила замечание о происхождении текста, но её доводы в тексте работы не найдены{} — вывод не учтён",
                if model_bad.is_empty() { String::new() } else { format!(": {}", model_bad.join("; ")) }
            ));
        }
        // все найденные признаки с местом в тексте — для окна решения
        let mut signs = Json::arr();
        for e in &scan_signs {
            signs.push(
                Json::obj()
                    .with("what", e.what.as_str())
                    .with("snippet", e.snippet.as_str())
                    .with("weight", e.weight.as_str())
                    .with("source", "автопроверка"),
            );
        }
        if model_trusted {
            for (what, snip) in &model_ok {
                signs.push(
                    Json::obj()
                        .with("what", what.as_str())
                        .with("snippet", snip.as_str())
                        .with("weight", "medium")
                        .with("source", "нейросеть"),
                );
            }
        }
        let inj: Vec<&crate::engine::detect::Evidence> = scan
            .evidence
            .iter()
            .filter(|e| e.kind == "injection" && e.weight == "strong")
            .collect();
        for e in &inj {
            signs.push(
                Json::obj()
                    .with("what", e.what.as_str())
                    .with("snippet", e.snippet.as_str())
                    .with("weight", "strong")
                    .with("source", "приписка для нейросети"),
            );
        }

        let mut ai_reasons: Vec<String> = Vec::new();
        if pen.get("enabled").bool_or(true) {
            let strong: Vec<String> = scan_signs
                .iter()
                .filter(|e| e.weight == "strong")
                .map(|e| e.what.clone())
                .collect();
            if pen.get("ai_markers").bool_or(true) && !strong.is_empty() {
                let only_traps = scan_signs
                    .iter()
                    .filter(|e| e.weight == "strong")
                    .all(|e| e.kind == "marker" || e.kind == "leak");
                ai_reasons.push(format!(
                    "{}: {}",
                    if only_traps {
                        "сработали ловушки"
                    } else {
                        "сильные признаки"
                    },
                    strong.join("; ")
                ));
            }
            if pen.get("ai_model").bool_or(true) && model_trusted && conf >= thr {
                let ev: Vec<String> = model_ok.iter().map(|(w, _)| w.clone()).collect();
                ai_reasons.push(format!("Модель отметила дословно найденный фрагмент для сверки: {}. Цитата не устанавливает происхождение текста.",ev.join("; ")));
            }
            if pen.get("ai_multi").bool_or(true) {
                // Один детектор может найти несколько фрагментов одной улики.
                // Модель видит эти же улики, поэтому её вывод оценивается своим правилом.
                let mut kinds = std::collections::HashSet::new();
                let reasons: Vec<&str> = scan_signs
                    .iter()
                    .filter(|e| {
                        kinds.insert(if matches!(e.kind.as_str(), "marker" | "leak") {
                            "trap"
                        } else {
                            e.kind.as_str()
                        })
                    })
                    .map(|e| e.what.as_str())
                    .collect();
                let need = pen.get("ai_multi_count").i64_or(2).max(2) as usize;
                if reasons.len() >= need && ai_reasons.is_empty() {
                    ai_reasons.push(format!(
                        "найдено разных типов признаков: {} (порог {}): {}",
                        reasons.len(),
                        need,
                        reasons.join("; ")
                    ));
                }
            }
            if pen.get("injection").bool_or(true) && !inj.is_empty() {
                review.push(format!("Текст похож на инструкции проверяющей модели: {}. Это не устанавливает происхождение работы.",inj.iter().map(|e| e.what.clone()).collect::<Vec<_>>().join("; ")));
            }
        } else if !scan_signs.is_empty() || model_trusted {
            reasons.push("Есть признаки ИИ (автоматическая «2» отключена в настройках)".into());
        }

        let mut suspect = Json::Null;
        if !ai_reasons.is_empty() {
            // Observed matching markers need teacher confirmation, even with an old auto setting.
            let why = format!(
                "Решение преподавателя по обнаруженным фрагментам — {}",
                ai_reasons.join("; ")
            );
            match decision {
                "keep" => {
                    reasons.push(format!(
                        "Преподаватель сверил наблюдения ({}) и решил оценить по содержанию",
                        ai_reasons.join("; ")
                    ));
                }
                "two" => {
                    grade = 2.0;
                    violation = "ai".into();
                    reasons.insert(0, why);
                }
                _ => {
                    // ждём решения преподавателя: оценка пока по содержанию
                    suspect = Json::obj()
                        .with("content_grade", content_grade)
                        .with("content_grade_text", fmt_grade(content_grade))
                        .with("reasons", ai_reasons.clone())
                        .with("signs", signs.clone())
                        .with("model_unverified", model_bad.clone());
                    review.insert(
                        0,
                        "Найден фрагмент для ручной сверки — происхождение текста не установлено"
                            .into(),
                    );
                }
            }
        }

        if !plag.is_empty() {
            let list = plag
                .iter()
                .map(|(n, s)| format!("{} ({} %)", n, (s * 100.0).round()))
                .collect::<Vec<_>>()
                .join(", ");
            review.push(format!(
                "Сверьте совпадение с другой работой: {list}. Автоматического штрафа нет."
            ));
        }
        Verdict {
            grade: norm_grade(grade, half),
            reasons,
            violation,
            suspect,
            review,
        }
    }

    /// Раздел запроса «как преподаватель исправлял оценки за это задание» (пусто — нет примеров
    /// или учёт выключен).
    pub fn teacher_examples(&self, id: &str) -> String {
        let st = self.settings();
        if !st.get("learn").get("enabled").bool_or(true) {
            return String::new();
        }
        let _ = st;
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        match ws.works.iter().find(|w| w.id == id) {
            Some(w) => self.teacher_examples_ws(&ws, w),
            None => String::new(),
        }
    }

    pub fn teacher_examples_ws(&self, ws: &Workspace, w: &Work) -> String {
        let st = self.settings();
        if !st.get("learn").get("enabled").bool_or(true) {
            return String::new();
        }
        let n = st.get("learn").get("examples").i64_or(3).clamp(0, 6) as usize;
        let Some(set) = self.set_for_work(ws, w) else {
            return String::new();
        };
        let sc = self.scan(ws, w);
        let variant = sc
            .variant_used
            .or(sc.variant_in_name)
            .or(sc.variant_in_text)
            .unwrap_or_default();
        let list = crate::engine::lessons::lessons_for(
            &self.data_dir,
            &set.topic(),
            &variant,
            &format!("{:x}", w.hash),
            &w.visible,
            n,
        );
        crate::engine::lessons::lessons_prompt(&list, fmt_grade)
    }

    /// Правка оценки преподавателем → урок для следующих проверок этого задания
    /// (оценка отличается от поставленной проверкой) и замечания из комментария — в банк.
    pub fn learn_from_override(&self, id: &str, before_comment: &str) {
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = ws.works.iter().find(|w| w.id == id) else {
            return;
        };
        let Some(o) = ws.outcomes.get(id) else { return };
        let key = format!("{:x}", w.hash);
        let code = self
            .set_for_work(&ws, w)
            .map(AssignmentSet::topic)
            .unwrap_or_default();
        let names = format!("{} {}", w.student, self.authors(&ws, w).0.join(" "));
        crate::engine::lessons::remarks_learn(
            &self.data_dir,
            &code,
            &o.override_comment,
            before_comment,
            &names,
        );
        let model = o.grade;
        match (o.override_grade, model) {
            (Some(t), Some(m)) if (t - m).abs() > 0.01 && !code.is_empty() && !o.llm.is_null() => {
                let sc = self.scan(&ws, w);
                let variant = sc
                    .variant_used
                    .or(sc.variant_in_name)
                    .or(sc.variant_in_text)
                    .unwrap_or_default();
                let mut said = o.llm.get("summary").str_or("");
                let errs: Vec<String> = o
                    .llm
                    .get("errors")
                    .as_arr()
                    .iter()
                    .take(3)
                    .map(|e| {
                        e.as_str()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| e.get("what").str_or(&e.get("text").str_or("")))
                    })
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                if !errs.is_empty() {
                    said.push_str(&format!(" Ошибки: {}", errs.join("; ")));
                }
                // ФИО студента в пример не попадает
                for part in names.split_whitespace().filter(|x| x.chars().count() >= 3) {
                    said = said.replace(part, "…");
                }
                let mut why = o.override_comment.clone();
                for part in names.split_whitespace().filter(|x| x.chars().count() >= 3) {
                    why = why.replace(part, "…");
                }
                crate::engine::lessons::lesson_put(
                    &self.data_dir,
                    crate::engine::lessons::Lesson {
                        key,
                        code,
                        variant,
                        model_grade: m,
                        teacher_grade: t,
                        why,
                        model_said: crate::engine::text::clip(said.trim(), 600),
                        sketch: crate::engine::lessons::sketch(&w.visible),
                        date: now_s(),
                    },
                );
            }
            _ => crate::engine::lessons::lesson_forget(&self.data_dir, &key),
        }
    }

    /// Отпечаток всего, от чего зависит ответ нейросети: файлы работы, условие и ключ
    /// варианта, критерии, режим, модели. Совпал — работу можно не проверять заново.
    pub fn fingerprint(&self, ws: &Workspace, w: &Work) -> String {
        // Всегда версия разобранного комплекта. Нельзя сохранить старый ответ
        // под ключом нового вложения, заменённого во время генерации.
        // Изменилось извлечение PPTX и сравнение: при повторной проверке
        // не используем старый ответ по тем же байтам. Историю и ручные решения не меняем.
        let mut parts: Vec<String> = vec![
            "cache-v6".into(),
            crate::engine::evidence::PROMPT_VERSION.into(),
            w.revision.clone(),
        ];
        // A recheck involving PDF never reuses a legacy PDF.js-era AI result.
        // Historical grades and unrelated cached results remain unchanged.
        if std::iter::once(&w.path)
            .chain(w.sources.iter())
            .any(|p| ext_of(p) == "pdf")
            || self.set_for_work(ws, w).is_some_and(|set| {
                ws.tasks
                    .iter()
                    .any(|t| t.set_id() == set.id && ext_of(&t.path) == "pdf")
            })
        {
            parts.push("pdf-extractor-native-pdfium8216-v1".into());
        }
        if !w.semester.is_empty() {
            parts.push(format!("semester:{}", w.semester));
        }
        if let Some(note) = &w.free_note {
            parts.push(format!("free-v1:{}", note));
            let template = self.free_rubric(w);
            if !template.is_null() {
                parts.push(template.to_string());
            }
        } else if let Some(set) = self.set_for_work(ws, w) {
            parts.push(set.id.clone());
            let sc = self.scan(ws, w);
            let vtext = |v: &crate::engine::assign::Variant| {
                format!(
                    "{}\n{}\n{}\n{}",
                    v.task_visible,
                    v.key,
                    v.hidden.join("|"),
                    v.ai_row
                )
            };
            match sc.variant_used.as_ref().and_then(|v| set.variant(v)) {
                Some(v) => parts.push(format!("{:x}", fnv(vtext(v).as_bytes()))),
                None => parts.push(format!(
                    "{:x}",
                    fnv(set
                        .variants
                        .values()
                        .map(vtext)
                        .collect::<Vec<_>>()
                        .join("\n")
                        .as_bytes())
                )),
            }
            parts.push(format!(
                "{:x}",
                fnv(format!("{}\n{}", set.general_key, set.example).as_bytes())
            ));
            // критерии рубрики (пороги оценок — нет: оценка по ним пересчитывается без новой проверки)
            let settings = self.settings();
            let instruction = settings
                .get("set_instructions")
                .get(&set.id)
                .as_str()
                .unwrap_or("")
                .trim();
            if !instruction.is_empty() {
                parts.push(format!("set-instruction-v1:{}", instruction));
            }
            let tests = settings.get("subject_checks").get(&set.id);
            if !tests.is_null() || crate::engine::subject_runtime::ready(self) {
                parts.push(format!(
                    "subject-v1:{}:{}",
                    crate::engine::subject_runtime::ready(self),
                    tests.to_string()
                ));
            }
            if tests.as_obj().iter().any(|(_, v)| !v.get("mcp").is_null()) {
                // Не включаем переменные окружения в отпечаток или экспорт.
                let path = self.data_dir.join("local-mcp.json");
                parts.push(format!(
                    "hub:{}",
                    std::fs::metadata(path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos())
                        .unwrap_or_default()
                ));
            }
            let links = crate::engine::curriculum::selected(&settings, &set.id);
            if !links.is_empty() {
                parts.push(Json::from(links).to_string())
            }
            let items = settings.get("rubrics").get(&set.id).clone();
            if !Rubric::from_json(&items).items.is_empty() {
                parts.push("rubric-v3".into());
                parts.push(items.to_string());
            }
        }
        let st = self.settings();
        #[cfg(not(feature = "journal-only"))]
        parts.push(crate::engine::course_assist::fingerprint(self, ws, w));
        parts.push(st.get("privacy").to_string());
        for field in ["compress", "max_work_chars", "media", "links"] {
            parts.push(st.get(field).to_string());
        }
        parts.push(st.get("criteria").to_string());
        parts.push(st.get("extra_instructions").to_string());
        parts.push(st.get("mode").str_or("direct"));
        parts.push(st.get("double_check").to_string());
        parts.push(st.get("links").get("enabled").to_string());
        if !w.pages.is_empty() {
            parts.push("ocr-latex-v3".into());
            parts.extend(w.pages.iter().map(|page| format!("{:016x}", page.hash)));
            parts.push(
                st.get("privacy")
                    .get("cloud_images")
                    .bool_or(false)
                    .to_string(),
            );
            parts.push(st.get("media").to_string());
        }

        // новые параметры — только если отличаются от прежнего поведения (старый кэш остаётся годным)
        let style = st.get("answer_style").str_or("full");
        if style != "full" {
            parts.push(format!("answer:{}", style));
        }
        let ex = self.teacher_examples_ws(ws, w);
        if !ex.is_empty() {
            parts.push(format!("examples:{:x}", fnv(ex.as_bytes())));
        }
        #[cfg(not(feature = "journal-only"))]
        if let Some(p) = crate::engine::grader::active_provider(self) {
            parts.push(crate::engine::course_assist::provider_key(&p));
            for (_, checker) in crate::engine::grader::checker_providers(self, &p) {
                parts.push(crate::engine::course_assist::provider_key(&checker));
            }
        }
        crate::engine::crypto::to_code(&crate::engine::crypto::sha256(
            Json::from(parts).to_string().as_bytes(),
        ))
    }

    pub(super) fn results_dir(&self) -> PathBuf {
        let d = self.data_dir.join("results");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    /// Запомнить результат проверки по отпечатку.
    pub fn cache_store(&self, wid: &str) {
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let Some(o) = ws.outcomes.get(wid) else {
            return;
        };
        if o.status != "done" || o.llm.is_null() || o.fingerprint.is_empty() {
            return;
        }
        // В кэш попадает только проверенный ответ. Нельзя переносить решения,
        // комментарии, защиту и отзывы преподавателя на другую сдачу.
        if !o.review_reasons().is_empty() {
            return;
        }
        let j = Json::obj()
            .with("version", 2)
            .with("llm", o.llm.clone())
            .with("model", &o.model)
            .with("checked_at", o.checked_at);
        let f = self.results_dir().join(format!("{}.json", o.fingerprint));
        drop(ws);
        let _ = crate::engine::vault::write(f, j.to_string());
    }

    /// Взять результат из кэша, если работа, задание и модель не менялись.
    /// Правила оценки применяются заново (они могли измениться).
    pub fn cache_restore(&self, wid: &str) -> bool {
        if !self.settings().get("cache_results").bool_or(true) {
            return false;
        }
        let fp = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            match ws.works.iter().find(|w| w.id == wid) {
                Some(w) => self.fingerprint(&ws, w),
                None => return false,
            }
        };
        let Some(saved) =
            crate::engine::vault::read_to_string(self.results_dir().join(format!("{}.json", fp)))
                .ok()
                .and_then(|t| json::parse(&t).ok())
        else {
            return false;
        };
        {
            let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            let prev = ws.outcomes.get(wid).cloned().unwrap_or_default();
            if saved.get("version").as_f64() != Some(2.) {
                return false;
            }
            let mut o = Outcome {
                llm: saved.get("llm").clone(),
                model: saved.get("model").str_or(""),
                checked_at: saved.get("checked_at").i64_or(0).max(0) as u64,
                ..Outcome::default()
            };
            if crate::engine::grading_gate::grade(&o.llm).is_none() || o.manual_review() {
                return false;
            }
            o.status = if ws.run_originals.contains_key(wid) {
                "running"
            } else {
                "done"
            }
            .into();
            o.fingerprint = fp;
            if o.from_cache == 0 {
                o.from_cache = o.checked_at.max(1);
            }
            // свои пометки преподавателя в текущей сессии важнее сохранённых
            if prev.override_grade.is_some()
                || !prev.override_violation.is_empty()
                || !prev.override_comment.is_empty()
            {
                o.override_grade = prev.override_grade;
                o.override_violation = prev.override_violation.clone();
                o.override_comment = prev.override_comment.clone();
            }
            if !prev.feedback.is_empty() {
                o.feedback = prev.feedback.clone();
            }
            if !prev.oral.is_null() {
                o.oral = prev.oral.clone();
            }
            o.tokens_in = 0;
            o.tokens_out = 0;
            ws.outcomes.insert(wid.to_string(), o);
        }
        self.refinalize(wid).is_ok()
    }

    /// Пересчитывает итог по уже сохранённому ответу модели (после решения преподавателя).
    pub fn refinalize(&self, wid: &str) -> Result<(), String> {
        let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let mut w = ws
            .works
            .iter()
            .find(|w| w.id == wid)
            .cloned()
            .ok_or("работа не найдена")?;
        w.deadline = self.deadline_of(&ws, &w);
        let scan = self.scan(&ws, &w);
        let pinfo = self.plag_info(&ws, wid);
        if ws
            .outcomes
            .get(wid)
            .map(|o| o.llm.is_null())
            .unwrap_or(true)
        {
            return Err("работа ещё не проверена".into());
        }
        // Настройки следующей свободной проверки не меняют оценки задним числом.
        let rub = if w.free_check() {
            ws.outcomes
                .get(wid)
                .map(|o| Rubric::from_json(o.llm.get("free_rubric")))
                .unwrap_or_default()
        } else {
            self.rubric_for(&ws, &w)
        };
        let o = ws.outcomes.get_mut(wid).ok_or("работа ещё не проверена")?;
        if crate::engine::grading_gate::grade(&o.llm).is_none() {
            // Старый ответ без числовой оценки не должен превращаться в «2».
            o.grade = None;
            return Ok(());
        }
        let settings = self.settings();
        let half = settings.get("half_grades").bool_or(true);
        let policy = settings.get("double_check").get("policy").str_or("primary");
        let merged_reason = crate::engine::grading_gate::rescore(o, &rub, half, &policy);
        let mut llm = o.llm.clone();
        if let Some(merged) = llm.get("merged_grade").as_f64() {
            llm.set("grade", merged);
        }
        let v = self.finalize(&w, &scan, &llm, &pinfo, &o.ai_decision);
        o.plag = pinfo.list;
        o.scan = scan.to_json();
        o.ai_evidence = scan
            .evidence
            .iter()
            .filter(|e| e.weight != "weak")
            .map(|e| e.what.clone())
            .collect();
        o.ai_evidence.extend(
            Self::verify_model_evidence(&w, &llm)
                .0
                .into_iter()
                .map(|(x, _)| x),
        );
        o.grade = Some(v.grade);
        o.reasons = v.reasons;
        o.reasons.extend(merged_reason);
        o.set_auto_violation(v.violation);
        o.ai_suspect = v.suspect;
        o.review.retain(|r| {
            !r.starts_with("Сверьте совпадение с другой работой:")
                && !r.starts_with("Есть признаки ИИ — нужно ваше решение")
                && !r.starts_with("Найден фрагмент для ручной сверки")
                && !r.starts_with("Наблюдение для ручной сверки:")
                && !r.starts_with("Извлечено ")
                && !r.starts_with("Рубрика заполнена")
                && !r.starts_with("Не подтверждено цитат")
                && !r.starts_with("Модель не разделила")
        });
        for r in v.review {
            if !o.review.contains(&r) {
                o.review.insert(0, r);
            }
        }
        Ok(())
    }
}
