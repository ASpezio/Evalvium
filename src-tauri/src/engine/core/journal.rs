//! Привязка студентов, сроков и результатов к журналу.
use super::*;

// Exact gradebook column per submitted assignment. Rebuilt once per workspace
// snapshot; nothing is persisted or renamed when a profile is opened.
pub(super) type PostedColumns = HashMap<(String, String, String, String), String>;
/// Группа, шифр, исторический семестр, предмет и срок.
pub(super) type JournalDeadline = (String, String, String, String, String);

impl Core {
    /// Вариант, назначенный студенту в списке группы: (ФИО, вариант).
    pub fn roster_variant(&self, w: &Work) -> Option<(String, String)> {
        let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        let map = j.assigned.get(&w.group).filter(|m| !m.is_empty())?;
        let student = if let Some(author) = w.approved_authors.first() {
            j.author_name(&w.group, author)
        } else if !w.student.is_empty() {
            j.find_student(&w.group, &w.student)
                .unwrap_or_else(|| w.student.clone())
        } else {
            match j.student_for(&w.group, &w.name, None) {
                (s, true) => s,
                _ => return None,
            }
        };
        map.get(&student)
            .filter(|v| !v.is_empty())
            .map(|v| (student.clone(), v.clone()))
    }

    /// ФИО для показа: при работе в паре — оба студента («Лесовиков Иван и Громобоева Анна»).
    pub fn student_of(&self, ws: &Workspace, w: &Work) -> (String, bool) {
        let (list, ok) = self.authors(ws, w);
        (list.join(" и "), ok)
    }

    /// Слова на титульном листе и в названии не добавляют получателей оценок.
    /// При объединении двух карточек возвращаем актуальное ФИО ровно один раз.
    pub fn authors(&self, ws: &Workspace, w: &Work) -> (Vec<String>, bool) {
        if w.approved_authors.is_empty() {
            let (main, known) = self.main_student(ws, w);
            return (vec![main], known);
        }
        let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        let mut names = Vec::new();
        for author in &w.approved_authors {
            let name = j.author_name(&w.group, author);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        (names, true)
    }

    /// Кто сдал работу (один студент).
    pub fn main_student(&self, ws: &Workspace, w: &Work) -> (String, bool) {
        if let Some(primary) = w.approved_authors.first() {
            let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
            return (j.author_name(&w.group, primary), true);
        }
        if !w.student.is_empty() {
            // ФИО известно (Moodle): если студент есть в списке группы — берём запись из списка
            let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(n) = j.find_student(&w.group, &w.student).as_ref() {
                return (n.clone(), true);
            }
            return (w.student.clone(), true);
        }
        let scan = self.scan(ws, w);
        let v = scan
            .variant_in_name
            .clone()
            .or(scan.variant_in_text.clone());
        self.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .student_for(&w.group, &w.name, v.as_deref())
    }

    /// Записывает в журнал оценки только части работ: `group` — группа или направление
    /// («» — все), `set` — задание (id набора, «__none» — без задания, «» — любое).
    #[cfg(test)]
    pub fn journal_add_scoped(&self, group: &str, set: &str) -> Result<usize, String> {
        self.journal_add_selected(group, set, None)
    }

    pub(in crate::engine) fn journal_auto_allowed(&self) -> bool {
        if !crate::engine::edition::FULL {
            return false;
        }
        let st = self.settings();
        self.app_mode() == crate::engine::app_mode::Mode::Full
            && st.get("journal_auto").bool_or(false)
            && !st.get("blind_review").bool_or(false)
    }

    pub(in crate::engine) fn journal_add_selected(
        &self,
        group: &str,
        set: &str,
        ids: Option<&HashSet<String>>,
    ) -> Result<usize, String> {
        self.journal_add_resolved(group, set, ids, None)
            .map(|(n, _, _, _)| n)
    }

    pub(in crate::engine) fn journal_add_resolved(
        &self,
        group: &str,
        set: &str,
        ids: Option<&HashSet<String>>,
        choices: Option<&Json>,
    ) -> Result<(usize, usize, Option<Json>, Vec<String>), String> {
        use crate::engine::submission::{Origin, Placement};
        if !crate::engine::edition::FULL {
            return Err(crate::engine::edition::NEED_FULL.into());
        }
        self.app_mode().check("journal_add", &Json::Null)?;
        if self.settings().get("blind_review").bool_or(false) {
            return Err(
                "Сначала верните ФИО в ведомости и сверьте студентов перед записью в журнал."
                    .into(),
            );
        }
        self.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ensure_readable()?;
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = Vec::new();
        let mut skipped = 0usize;
        let mut picked = Vec::new();
        let mut cal: Vec<crate::engine::history::CalRec> = Vec::new();
        let mut arc: Vec<crate::engine::history::ArcEntry> = Vec::new();
        let arch_on = self.settings().get("archive").get("enabled").bool_or(true);
        let mut task_sh: HashMap<&str, HashSet<u64>> = HashMap::new();
        if arch_on {
            for s in &ws.sets {
                task_sh
                    .entry(&s.semester)
                    .or_default()
                    .extend(s.variants.values().flat_map(|v| {
                        detect::archive_shingles(&format!("{}\n{}", v.task_visible, v.key))
                    }));
            }
        }
        for w in &ws.works {
            if ids.is_some_and(|ids| !ids.contains(&w.id)) {
                continue;
            }
            let no_group = group == "Без группы" && w.group.trim().is_empty();
            if !group.is_empty()
                && !no_group
                && w.group != group
                && self.program_of(&w.group) != group
            {
                continue;
            }
            if !crate::engine::report::set_matches(self, &ws, w, set) {
                continue;
            }
            let Some(o) = ws.outcomes.get(&w.id) else {
                continue;
            };
            if !w.unavailable.is_empty() {
                skipped += 1;
                continue;
            }
            let Some(g) = o.journal_grade() else {
                if o.manual_review() {
                    skipped += 1;
                }
                continue;
            };
            // Автозапись и завершение после сбоя не проходят через journal_add.
            w.require_current()?;
            picked.push(w.id.clone());
            let set = self.set_for_work(&ws, w);
            if set.is_none() && !w.free_check() && !w.semester.is_empty() {
                return Err(format!(
                    "Для «{}» нет задания в выбранном семестре. Уточните выбор на шаге 2.",
                    w.name
                ));
            }
            let base = set.map(|s| s.code.as_str()).unwrap_or(if w.free_check() {
                FREE_LABEL
            } else {
                "Работа"
            });
            let code = assign::semester_code(base, &w.semester);
            // работа без группы — в группу «Без группы», а не в безымянную вкладку журнала
            let wgroup = if w.group.trim().is_empty() {
                "Без группы".to_string()
            } else {
                w.group.clone()
            };
            let title = set.map(|s| s.title.clone()).unwrap_or_default();
            // сверка: оценка приложения против итоговой (только работы, проверенные нейросетью)
            if let Some(auto) = o.grade {
                if !o.llm.is_null() {
                    cal.push(crate::engine::history::CalRec {
                        key: w.bundle_key(),
                        code: code.clone(),
                        group: wgroup.clone(),
                        model: o.model.clone(),
                        auto,
                        final_: g,
                        date: if o.checked_at > 0 {
                            o.checked_at
                        } else {
                            now_s()
                        },
                    });
                }
            }
            // архив: отпечатки текста для сравнения с работами следующих лет
            if arch_on && w.visible.split_whitespace().count() > 40 {
                let (who, _) = self.authors(&ws, w);
                arc.push(crate::engine::history::ArcEntry {
                    assignment_id: set.map(|s| s.id.clone()).unwrap_or_default(),
                    semester: w.semester.clone(),
                    raw_code: set.map(|s| s.code.clone()).unwrap_or_default(),
                    code: code.clone(),
                    title: title.clone(),
                    group: wgroup.clone(),
                    student: who.join(", "),
                    date: if o.checked_at > 0 {
                        o.checked_at
                    } else {
                        now_s()
                    },
                    hash: w.bundle_key(),
                    shingles: detect::archive_shingles(&w.visible)
                        .difference(task_sh.entry(&w.semester).or_default())
                        .copied()
                        .collect(),
                    ..Default::default()
                });
            }
            let subject = set
                .map(|s| self.settings().get("set_subjects").get(&s.id).str_or(""))
                .unwrap_or_default();
            let learning = crate::engine::curriculum::learning(self, set, o, &title, &code);
            let assignment_id = set.map(|s| s.id.clone()).unwrap_or_else(|| {
                if w.free_check() {
                    "__free".into()
                } else {
                    "__none".into()
                }
            });
            let (students, _) = self.authors(&ws, w);
            let scan = self.scan(&ws, w);
            // работа в паре — оценка каждому из напарников
            for student in students {
                entries.push((
                    Entry {
                        group: wgroup.clone(),
                        student,
                        origin: Some(Origin {
                            revision: w.revision.clone(),
                            submission_id: w.submission_id.clone(),
                            student_id: String::new(),
                            assignment_id: assignment_id.clone(),
                            semester: w.semester.clone(),
                            attempt: 1,
                            history: Vec::new(),
                        }),
                        code: code.clone(),
                        grade: Some(g),
                        violation: o.violation.clone(),
                        date: if o.checked_at > 0 {
                            o.checked_at
                        } else {
                            now_s()
                        },
                        file: w.name.clone(),
                        variant: scan.variant_shown().unwrap_or_default(),
                        comment: o.override_comment.clone(),
                        style: detect::style_features(&w.visible),
                        learning: learning.clone(),
                        flag: String::new(),
                    },
                    title.clone(),
                    subject.clone(),
                    Self::work_academic_date(w),
                ));
            }
        }
        if entries.is_empty() {
            return Ok((0, skipped, None, Vec::new()));
        }
        // сроки сдачи (Moodle, «Срок сдачи…») — в календарь журнала, если там ещё пусто
        let deadlines = if picked.is_empty() {
            Vec::new()
        } else {
            self.journal_deadlines(&ws, &picked)?
        };
        drop(ws);
        let mut journal = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        journal.ensure_readable()?;
        let mut j = journal.clone();
        let mut cells = HashSet::new();
        let mut recorded = std::collections::BTreeSet::new();
        for (mut entry, title, subject, source_date) in entries {
            let group = entry.group.clone();
            let origin = entry
                .origin
                .as_ref()
                .ok_or("Нет привязки оценки к работе.")?;
            let semester = Self::posting_term(
                &j,
                &group,
                &origin.semester,
                &source_date,
                &origin.submission_id,
                &origin.assignment_id,
            )?;
            let base = Self::work_topic_label(&entry.code, &origin.semester);
            entry.code = if matches!(origin.assignment_id.as_str(), "__free" | "__none") {
                assign::semester_code(base, &semester)
            } else {
                Self::work_topic_key(&j, &group, base, &subject, &semester)
            };
            let student = entry.student.clone();
            let code = match j.place_submission(entry, choices)? {
                Placement::Conflict(info) => return Ok((0, skipped, Some(info), Vec::new())),
                Placement::Retired => continue,
                Placement::Current(code) => code,
            };
            let prev = j.topic(&group, &code);
            if !semester.is_empty() && !prev.semester.is_empty() && prev.semester != semester {
                return Err(format!("Тема «{code}» группы «{group}» уже относится к другому семестру. Проверьте столбцы журнала."));
            }
            j.ensure_group(&group);
            j.touch_topic(&group, &code, "", &title, &subject);
            recorded.insert(semester.clone());
            if !semester.is_empty() {
                let mut topic = j.topic(&group, &code);
                topic.semester = semester;
                j.set_topic(&group, &code, topic);
            }
            cells.insert((group, student, code));
        }
        Self::apply_deadlines(&mut j, deadlines, false);
        *journal = j;
        journal.save()?;
        drop(journal);
        crate::engine::history::cal_add(&self.data_dir, cal);
        let added = crate::engine::history::arc_add(&self.data_dir, arc);
        if added > 0 {
            self.log(&format!("Архив прошлых лет: добавлено работ {}", added));
        }
        Ok((cells.len(), skipped, None, recorded.into_iter().collect()))
    }

    /// Сроки из Moodle или введённые вручную обновляются сразу. При переносе
    /// ведомости записываем их вместе с оценками одной атомарной операцией.
    pub fn deadlines_to_journal(&self, ws: &Workspace, ids: &[String]) -> Result<(), String> {
        if !crate::engine::edition::FULL || self.app_mode() != crate::engine::app_mode::Mode::Full {
            return Ok(());
        }
        let deadlines = self.journal_deadlines(ws, ids)?;
        let mut j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        j.ensure_readable()?;
        if Self::apply_deadlines(&mut j, deadlines, true) {
            j.save()?;
        }
        Ok(())
    }

    /// Номер набора постоянный. Для журнала нужен учебный период конкретной
    /// сдачи, а не дата сегодняшнего переоткрытия карточки преподавателем.
    fn work_academic_date(w: &Work) -> String {
        // Явный срок относится к выдаче задания, в том числе при сдаче
        // после начала нового учебного года. Иначе используем сохранённую дату сдачи.
        let stamp = if w.deadline != 0 {
            w.deadline
        } else {
            w.submitted
        };
        if stamp == 0 {
            return String::new();
        }
        let tz = crate::engine::report::TZ_MIN.load(Ordering::Relaxed) * 60;
        ymd((stamp.min(i64::MAX as u64) as i64).saturating_add(tz))
    }

    pub(super) fn posted_columns(j: &Journal) -> PostedColumns {
        let mut columns = HashMap::new();
        for e in &j.entries {
            if let Some(o) = e
                .origin
                .as_ref()
                .filter(|o| matches!(o.semester.as_str(), "1 семестр" | "2 семестр"))
            {
                columns
                    .entry((
                        e.group.clone(),
                        o.semester.clone(),
                        o.submission_id.clone(),
                        o.assignment_id.clone(),
                    ))
                    .or_insert_with(|| e.code.clone());
            }
        }
        columns
    }

    fn posting_term(
        j: &Journal,
        group: &str,
        choice: &str,
        day: &str,
        submission: &str,
        assignment: &str,
    ) -> Result<String, String> {
        if !matches!(choice, "1 семестр" | "2 семестр") {
            return Ok(choice.into());
        }
        let prior = j.entries.iter().find(|e| {
            e.group == group
                && e.origin.as_ref().is_some_and(|o| {
                    o.submission_id == submission
                        && o.assignment_id == assignment
                        && o.semester == choice
                })
        });
        Self::numbered_term(j, group, choice, day, prior.map(|e| e.code.as_str()))
    }

    fn numbered_term(
        j: &Journal,
        group: &str,
        choice: &str,
        day: &str,
        prior: Option<&str>,
    ) -> Result<String, String> {
        // Тот же источник уже записан (в т.ч. до появления номерных семестров):
        // не переносим существующую колонку даже при изменении календаря группы.
        if let Some(code) = prior {
            let topic = j.topic(group, code);
            if !topic.semester.is_empty() {
                return Ok(topic.semester);
            }
            let tz = crate::engine::report::TZ_MIN.load(Ordering::Relaxed) * 60;
            let stored = j.topic_dates(group, code, &topic, tz).1;
            if !stored.is_empty() {
                return Ok(stored);
            }
        }
        let dated = j.dated_numbered_term(group, choice, day);
        if dated == choice {
            return Err("Не удалось определить учебный год сдачи. Укажите срок сдачи или выберите точный период.".into());
        }
        Ok(dated)
    }

    pub(super) fn work_topic_label<'a>(legacy: &'a str, semester: &str) -> &'a str {
        legacy
            .strip_suffix(&format!(" · {semester}"))
            .unwrap_or(legacy)
    }

    pub(super) fn work_topic_key(
        j: &Journal,
        group: &str,
        label: &str,
        subject: &str,
        semester: &str,
    ) -> String {
        if let Some(key) = j.topic_key_in(group, label, subject, semester, "") {
            return key;
        }
        let legacy = assign::semester_code(label, semester);
        // Старые автозаписи уже могли содержать семестр прямо в шифре. Не
        // создаём новую колонку вместо старой, пока их предмет совпадает.
        if let Some(key) = j.topic_key_in(group, &legacy, subject, semester, "") {
            return key;
        }
        if j.codes_of(group).contains(&legacy) {
            let t = j.topic(group, &legacy);
            if t.subject == subject
                && (semester.is_empty() || t.semester.is_empty() || t.semester == semester)
            {
                return legacy;
            }
        }
        // Сохраняем ключи старого формата для новых автостолбцов первой темы;
        // одинаковые ручные шифры при этом могут принимать соответствующие оценки.
        j.fresh_topic_key(group, &legacy, subject, semester)
    }

    pub(super) fn journal_deadlines(
        &self,
        ws: &Workspace,
        ids: &[String],
    ) -> Result<Vec<JournalDeadline>, String> {
        let tz = crate::engine::report::TZ_MIN.load(Ordering::Relaxed) * 60;
        // группа + задание → самый частый срок у её работ
        let mut by: BTreeMap<(String, String, String, String), BTreeMap<u64, usize>> =
            BTreeMap::new();
        let settings = self.settings();
        for w in ws
            .works
            .iter()
            .filter(|w| w.deadline > 0 && (ids.is_empty() || ids.contains(&w.id)))
        {
            let Some(set) = self.set_for_work(ws, w) else {
                continue;
            };
            let g = if w.group.trim().is_empty() {
                "Без группы".to_string()
            } else {
                w.group.clone()
            };
            let subject = settings.get("set_subjects").get(&set.id).str_or("");
            let semester = {
                let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
                Self::posting_term(
                    &j,
                    &g,
                    &w.semester,
                    &Self::work_academic_date(w),
                    &w.submission_id,
                    &set.id,
                )?
            };
            *by.entry((g, set.code.clone(), semester, subject))
                .or_default()
                .entry(w.deadline)
                .or_default() += 1;
        }
        Ok(by
            .into_iter()
            .filter_map(|((g, code, semester, subject), m)| {
                let (&dl, _) = m.iter().max_by_key(|(_, c)| **c)?;
                let loc = dl as i64 + tz;
                let s = format!(
                    "{}T{:02}:{:02}",
                    ymd(loc),
                    loc.rem_euclid(86400) / 3600,
                    loc.rem_euclid(3600) / 60
                );
                Some((g, code, semester, subject, s))
            })
            .collect())
    }

    pub(super) fn apply_deadlines(
        j: &mut Journal,
        deadlines: Vec<JournalDeadline>,
        overwrite: bool,
    ) -> bool {
        let mut changed = false;
        for (g, label, semester, subject, s) in deadlines {
            let code = Self::work_topic_key(j, &g, &label, &subject, &semester);
            let mut t = j.topic(&g, &code);
            if t.subject.is_empty() {
                t.subject = subject;
            }
            if !semester.is_empty() && !t.semester.is_empty() && t.semester != semester {
                continue;
            }
            if t.deadline == s || (!t.deadline.is_empty() && !overwrite) {
                continue;
            }
            t.deadline = s;
            if !semester.is_empty() {
                t.semester = semester;
            }
            j.ensure_group(&g);
            j.set_topic(&g, &code, t);
            changed = true;
        }
        changed
    }

    /// Срок сдачи работы: свой (из Moodle или «Срок сдачи…») или из календаря журнала группы.
    pub fn deadline_of(&self, ws: &Workspace, w: &Work) -> u64 {
        if w.deadline > 0 {
            return w.deadline;
        }
        self.work_period_and_deadline(w, self.set_for_work(ws, w), false, None)
            .1
    }

    pub(super) fn work_period_and_deadline(
        &self,
        w: &Work,
        set: Option<&AssignmentSet>,
        want_period: bool,
        posted: Option<&PostedColumns>,
    ) -> (Option<String>, u64) {
        if !want_period && (w.deadline > 0 || set.is_none()) {
            return (None, w.deadline);
        }
        let group = if w.group.trim().is_empty() {
            "Без группы"
        } else {
            &w.group
        };
        let assignment =
            set.map(|s| s.id.as_str())
                .unwrap_or(if w.free_check() { "__free" } else { "__none" });
        let subject = if w.deadline == 0 && set.is_some() {
            self.settings()
                .get("set_subjects")
                .get(assignment)
                .str_or("")
        } else {
            String::new()
        };
        let j = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        let term = if !matches!(w.semester.as_str(), "1 семестр" | "2 семестр") {
            Ok(w.semester.clone())
        } else if let Some(index) = posted {
            let key = (
                group.to_owned(),
                w.semester.clone(),
                w.submission_id.clone(),
                assignment.to_owned(),
            );
            Self::numbered_term(
                &j,
                group,
                &w.semester,
                &Self::work_academic_date(w),
                index.get(&key).map(String::as_str),
            )
        } else {
            Self::posting_term(
                &j,
                group,
                &w.semester,
                &Self::work_academic_date(w),
                &w.submission_id,
                assignment,
            )
        };
        let Ok(term) = term else {
            return (None, w.deadline);
        };
        let due = if let Some(set) = set.filter(|_| w.deadline == 0) {
            let key = Self::work_topic_key(&j, group, &set.code, &subject, &term);
            crate::engine::journal::parse_local(&j.topic(group, &key).deadline)
                .map(|x| {
                    (x - crate::engine::report::TZ_MIN.load(Ordering::Relaxed) * 60).max(0) as u64
                })
                .unwrap_or(0)
        } else {
            w.deadline
        };
        (want_period.then_some(term), due)
    }
}
