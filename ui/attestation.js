// Семестровая аттестация: UI редактирует правила, считает только ядро журнала.
"use strict";
const Attestation = (() => {
  const kinds = () => ({credit:JText("Зачёт", "Pass/fail assessment"), graded_credit:JText("Зачёт с оценкой", "Graded pass/fail assessment"), exam:JText("Экзамен", "Exam")});
  // These are result.reason, auto_reason and auto_source_error from the assessment engine,
  // not free-text teacher feedback. Column names captured from a reason remain unchanged.
  const reasonLabels = new Map([
    ["отключён на этот семестр", "disabled for this semester"],
    ["подтверждено списывание на итоговом тесте", "copying was confirmed on the final test"],
    ["есть оценка, которую нужно перепроверить", "a grade needs to be reviewed again"],
    ["нет оценок за этот семестр", "there are no grades for this semester"],
    ["нужно закрыть все обязательные работы", "all required assignments must be completed"],
    ["Итоговая оценка за семестр выставлена преподавателем. Исходные оценки не изменены.", "The teacher set the final semester grade. Original grades were not changed."],
    ["Незачёт за этот семестр зафиксирован вручную. Снимите отметку, чтобы вернуться к расчёту по правилам.", "This semester was manually marked as not passed. Clear the override to apply the rules again."],
    ["Зачёт поставлен преподавателем. Итоговый тест за этот семестр не требуется.", "The teacher awarded a pass. No final test is required for this semester."],
    ["Списывание подтверждено. Тест не засчитан, пересдача не предусмотрена. Семестр не зачтён.", "Copying confirmed. The test and semester were not passed. No retake is available."],
    ["Оценка устарела, проверьте новую попытку", "Outdated grade: review the new attempt."],
    ["Списывание подтверждено. Нужна пересдача итогового теста", "Copying confirmed. The final test must be retaken."],
    ["Укажите итоговый тест этого семестра в правилах предмета", "Select the final test for this semester in the subject rules."],
    ["Нет результатов за этот семестр", "No results for this semester."],
    ["Условия автомата выполнены", "Automatic pass criteria met."],
    ["Условия семестра выполнены", "Semester requirements met."]
  ]);
  const reasonPatterns = [
    [/^долгов (\d+), порог должника (\d+)$/u, "outstanding items: $1; threshold: $2"],
    [/^долгов (\d+), допускается (\d+)$/u, "outstanding items: $1; maximum allowed: $2"],
    [/^нужен средний балл от ([\d.,]+)$/u, "minimum average grade: $1"],
    [/^по столбцу «(.+)» нужно не меньше ([\d.,]+)$/u, "column “$1” must be at least $2"],
    [/^есть неотмеченные занятия: (\d+)$/u, "classes without attendance marks: $1"],
    [/^нужна посещаемость от ([\d.,]+) %$/u, "minimum attendance: $1%"],
    [/^Нужно закрыть все обязательные работы: осталось (\d+)$/u, "Complete all required assignments: $1 left."],
    [/^Долгов (\d+), порог (\d+)$/u, "Outstanding items: $1; threshold: $2."],
    [/^Долг за итоговый тест\. Нужен исходный балл от ([\d.,]+)$/u, "Outstanding final test. Minimum original score: $1."],
    [/^Нужен исходный балл за итоговый тест от ([\d.,]+)$/u, "Minimum original final test score: $1."],
    [/^Нужна оценка за итоговый тест от ([\d.,]+)$/u, "Minimum final test grade: $1."],
    [/^в столбце «(.+)» нет оценки за выбранный период$/u, "column “$1” has no grade in this period"],
    [/^оценка в столбце «(.+)» устарела и требует проверки$/u, "the grade in column “$1” is outdated and must be reviewed"],
    [/^в группе несколько столбцов «(.+)»; дайте им разные названия$/u, "several columns in this group are named “$1”; give them different names"],
    [/^столбец «(.+)» не найден для этой группы, предмета и периода; выберите другой источник$/u, "column “$1” is not available for this group, subject and period; select another source"],
    [/^столбец «(.+)» нельзя использовать для автомата: ([\s\S]+)$/u, "column “$1” cannot be used for an automatic pass: $2"]
  ];
  function reasonText(value) {
    if (!value || JText("ru","en") !== "en") return value;
    if (reasonLabels.has(value)) return reasonLabels.get(value);
    for (const [pattern,translation] of reasonPatterns) if (pattern.test(value)) return value.replace(pattern, translation);
    return journalMessage(value);
  }
  const scopeName = subject => subject || JText("Без предмета", "No subject");
  const mark = value => value === "+" || value === "-" ? value : fmtNum(value);
  function periodLabel(name, hideYear) {
    const m = name.trim().match(/^([12](?:-й)? семестр)\s+(\d{4})\/(\d{2}|\d{4})$/iu);
    if (!m) return /^[12](?:-й)? семестр$/iu.test(name) ? JText(name, "Semester " + name[0]) : name;
    const end = Number(m[2]) + 1;
    if (Number(m[3]) !== end && Number(m[3]) !== end % 100) return name;
    const label = JText(m[1], "Semester " + m[1][0]);
    return hideYear ? label : label + " " + m[2] + "/" + end;
  }

  // Группируем только соседние столбцы с одним и тем же исходным семестром.
  // Вариант, группа встроенных итогов и скрытые столбцы влияют на ширину строки.
  function periodHeaders(thead, cols, hideYear) {
    if (!thead || !cols.some(c => c.period)) return;
    const lead = thead.querySelector(".jvar") ? 3 : 2;
    const tail = thead.rows[0].cells.length - lead - cols.length;
    const groups = [];
    for (const {period = ""} of cols) {
      const prev = groups[groups.length - 1];
      if (prev?.period === period) prev.span++;
      else groups.push({period, span:1});
    }
    const pad = span => span > 0 ? `<th aria-hidden="true" colspan="${span}"></th>` : "";
    const bands = groups.map(({period, span}) => period
      ? `<th scope="colgroup" data-period="${esc(period)}" colspan="${span}" title="${esc(periodLabel(period, false))}"><span>${esc(periodLabel(period, hideYear))}</span></th>`
      : pad(span)).join("");
    thead.classList.add("with-semesters");
    thead.insertAdjacentHTML("afterbegin", `<tr class="jt-semesters">${pad(2)}${pad(lead - 2)}${bands}${pad(tail)}</tr>`);
    // Фамилии бывают длиннее минимальной ширины закреплённых столбцов.
    thead.style.setProperty("--jt-pin", thead.rows[0].cells[0].offsetWidth + 10 + "px");
  }

  // Границы берём из тех же периодов, что и при расчёте. Даты и названия
  // вроде «Осень» не обязаны сортироваться в порядке прохождения предмета.
  function columns(group, filter, topics, periods = []) {
    const order = new Map(), cols = topics.map(topic => ({topic, period:topic.semester}));
    (group.students[0]?.attestations || []).forEach((course, index) => {
      const terms = course.semesters.filter(t => !filter.semester || t.semester === filter.semester);
      for (const term of terms) {
        const period = term.semester, rank = course.academic_year + ":" + term.number;
        if (!order.has(period) || order.get(period) < rank) order.set(period, rank);
        if (term.show_column !== false) cols.push({course, index, period, title:term.number + JText(" сем.", " sem.")});
      }
      if (terms.length && course.semesters.length > 1) cols.push({course, index, title:JText("Предмет", "Subject")});
    });
    if (!order.size) periods.forEach((s,i) => order.set(s, String(i).padStart(6,"0")));
    if (order.size > 1) cols.sort((a,b) => {
      const left = order.get(a.period) || "~", right = order.get(b.period) || "~";
      return left < right ? -1 : left > right ? 1 : 0;
    });
    return {
      periods: (thead,hideYear) => periodHeaders(thead, cols, hideYear),
      head: render => cols.map(({topic,course,title}) => topic ? render(topic) :
        `<th class="sum at-head" title="${esc(scopeName(course.subject))} · ${kinds()[course.kind]} · ${esc(course.academic_year)}"><small>${esc(scopeName(course.subject))}</small>${title}</th>`).join(""),
      cells: (student, render) => cols.map(({topic,index,period}) => {
        if (topic) return render(student, topic);
        const course = student.attestations[index];
        const item = period ? course.semesters.find(t => t.semester === period) : course;
        return `<td class="avg"><button type="button" class="ji-detail at-mark" data-at-sub="${esc(course.subject)}" data-at-name="${esc(student.name)}" data-at-semester="${esc(period || "")}"
          title="${esc(reasonText(item.reason) || (course.passed ? JText("Аттестация пройдена", "Assessment passed") : JText("Нужны результаты всех семестров", "Results from all semesters required")))}">${item.status==="test_rejected" ? JText("Не зачтён", "Not passed") : item.test_debt && item.status==="test" ? JText("Долг за тест", "Outstanding test") : mark(item.result)}${item.manual_credit || item.manual_minus || item.manual_grade!=null ? ("<small>" + JText("вручную", "manual") + "</small>") : item.automatic ? ("<small>" + JText("автомат", "automatic pass") + "</small>") : ""}</button></td>`;
      }).join("")
    };
  }
  const opts = (entries,value) => entries.map(([id,text]) =>
    `<option value="${esc(String(id))}" ${String(id)===String(value)?"selected":""}>${esc(String(text))}</option>`).join("");
  const select = (id,title,choices,value) =>
    `<label class="field"><span>${title}</span><select class="select input" id="${id}">${opts(Object.entries(choices),value)}</select></label>`;
  const number = (id,title,value,max=5,step="0.01") =>
    `<label class="field"><span>${title}</span><input id="${id}" class="input" type="number" required min="0" max="${max}" step="${step}" value="${esc(String(value))}"></label>`;
  const check = (id,title,value) =>
    `<label class="idea"><input class="cbx" id="${id}" type="checkbox" ${value?"checked":""}><span>${title}</span></label>`;
  const unique = values => [...new Set(values.filter(Boolean))];
  const builtInSources = () => [
    ["avg", JText("Средний", "Average")], ["works", JText("Средний по работам", "Assignment average")], ["tests", JText("Средний по тестам", "Test average")],
    ["balanced", JText("Средний по работам и тестам", "Assignment and test average")]
  ];
  const scoreNumber = value => value == null ? JText("нет значения", "no value") :
    Number(value).toLocaleString(JText("ru-RU","en-GB"), {minimumFractionDigits:2, maximumFractionDigits:20, useGrouping:false});
  function sourceField(group, subject, terms, i, cumulative) {
    const term = terms[i], included = cumulative ? terms.slice(0,i+1) : [term];
    const current = term.auto_source || "avg";
    const groups = [
      [JText("Стандартные показатели", "Standard measures"), builtInSources()],
      [JText("Работы, тесты и свои числовые столбцы", "Assignments, tests and custom numeric columns"), (group?.topics || []).filter(t => t.subject === subject &&
        ["work","test","custom"].includes(t.kind) && !t.attestation_final &&
        included.some(p => p.semester === t.semester && p.test_code !== t.code))
        .map(t => ["topic:" + t.code, [t.code_label || t.code, t.title, included.length > 1 ? t.semester : ""].filter(Boolean).join(" · ")])],
      [JText("Свои средние группы", "Group custom averages"), (group?.averages || []).map(c => ["own:" + c.name, c.name])],
      [JText("Расчётные столбцы группы", "Group calculated columns"), (group?.calcs || []).map(c => ["calc:" + c.name, c.name])]
    ];
    // Правила предмета общие. Открытие в другой группе или удаление столбца
    // не должно незаметно заменить сохранённый источник первым пунктом списка.
    if (!groups.some(([,choices]) => choices.some(([key]) => key === current))) {
      groups.push([JText("Сохранённый источник", "Saved source"), [[current, current.replace(/^(calc|own|topic):/, "") + JText(" (недоступен для этого периода или группы)", " (unavailable for this period or group)")]]]);
    }
    return `<label class="field"><span>${JText("Столбец для автомата ·", "Automatic pass source ·")} ${esc(term.semester)}</span>
      <select class="select input" id="atSource${i}" ${term.auto === false ? "disabled" : ""}>${groups.filter(([,choices])=>choices.length)
        .map(([label,choices])=>`<optgroup label="${esc(label)}">${opts(choices,current)}</optgroup>`).join("")}</select></label>`;
  }

  function yearOf(semester) {
    const now = new Date();
    const yyyy = Number(semester?.match(/(\d{4})\//)?.[1]) || (now.getFullYear() - (now.getMonth() < 8 ? 1 : 0));
    return `${yyyy}/${yyyy+1}`;
  }
  function defaultRule(subject, group, journal) {
    const found = unique((group?.topics || []).filter(t => t.subject === subject).map(t => t.semester));
    const existing = (journal.semesters || []).filter(s => found.includes(s));
    const initial = existing.includes(S.jFilter.subject && S.jFilter.subject!==subject ? "" : S.jFilter.semester)
      ? S.jFilter.semester : existing[0];
    const year = yearOf(initial);
    const name = initial || `1 семестр ${year.slice(0,5)}${year.slice(-2)}`;
    return {kind:"credit", attendance_mode:"subject", academic_year:year, semesters:[{semester:name,test_code:"",auto:true}]};
  }
  function form(r) {
    return `<form id="atForm" class="at-form">
      <div class="at-grid">
        ${select("atKind",JText("Вид аттестации", "Assessment type"),kinds(),r.kind)}
        <label class="field"><span>${JText("Учебный год", "Academic year")}</span><input id="atYear" class="input" required maxlength="9" value="${esc(r.academic_year)}" placeholder="2026/2027"></label>
        ${select("atCount",JText("Длительность", "Duration"),{1:JText("Один семестр", "One semester"),2:JText("Два семестра", "Two semesters")},r.semesters.length)}
        ${select("atMode",JText("Средний, посещаемость и долги", "Average, attendance and outstanding work"),{separate:JText("По семестрам", "Per semester"),cumulative:JText("Накопительно", "Cumulative")},r.cumulative?"cumulative":"separate")}
      </div>
      <section><h3>${JText("Семестры и итоговые тесты", "Semesters and final tests")}</h3>
        <p class="small muted">${JText("Выберите точные названия семестров из журнала. По умолчанию берётся единственный столбец «Итоговая аттестация» в этой группе и семестре. Можно указать обычный тест вместо него.", "Choose the exact semester names used in the gradebook.")}</p>
        <div id="atTerms"></div>
        <p class="small muted">${JText("Столбец итога в журнале и выгрузке можно скрыть без изменения расчёта. В режиме «Авто» первый виден всегда, второй появляется с началом семестра по календарю или с первыми данными.", "The result column can be hidden for an individual semester without changing its calculation.")}</p>
        <div class="at-grid at-tests">
          ${select("atRequirement",JText("Итоговый тест", "Final test"),{always:JText("Обязателен для всех", "Required for everyone"),except_auto:JText("Кроме получивших автомат", "Required unless automatically passed"),optional:JText("Необязателен", "Optional")},r.test_requirement || "always")}
          ${check("atAutoFive",JText("Показывать жёлтую «5» за итоговый тест при автомате, если оценки ещё нет", "Show a yellow 5 for the final test when awarded an automatic pass"),r.auto_final_five)}
          ${number("atTestMin",JText("Минимум за тест", "Minimum test score"),r.test_min ?? 2.5)}
          ${select("atCheating",JText("Списывание на тесте", "Copying on the test"),{all:JText("Пересдать и закрыть все долги", "Retake test and complete all outstanding work"),retake:JText("Только пересдать", "Retake test only"),no_retake:JText("Не засчитывать тест, без пересдачи", "Reject test with no retake"),ignore:JText("Не применять отдельное правило", "No separate rule")},r.cheating || "all")}
        </div>
        <p class="small muted" id="atCheatingHelp"></p>
      </section>
      <section><h3>${JText("Автомат", "Automatic pass")}</h3>
        <div class="at-grid" id="atSources"></div>
        <p class="small muted">${JText("По умолчанию выбран прежний «Средний»: каждая оценка имеет одинаковый вес. Расчёт ведётся для выбранного предмета и семестра, а в режиме «Накопительно» включает и предыдущий семестр. В «Среднем по работам и тестам» работы и тесты имеют одинаковый вес. Свои средние и расчётные столбцы берутся из текущей группы по названию. Если выбранного столбца или оценки нет, автомат по другому показателю не выставляется.", "The default Average uses each eligible grade. You can select a different source for each semester.")}</p>
        <div class="at-grid">
          ${number("atAvg",JText("Порог автомата, от", "Minimum for automatic pass"),r.auto_average ?? 4.3)}
          ${number("atPct",JText("Посещаемость от, %", "Minimum attendance, %"),r.auto_attendance ?? 100,100)}
          ${number("atAllowed",JText("Долгов не больше", "Maximum outstanding items"),r.auto_debts ?? 0,10000,1)}
          ${select("atAttendance",JText("Занятия", "Classes"),{subject:JText("Только по предмету", "This subject only"),group:JText("Все занятия группы", "All group classes")},r.attendance_mode || "subject")}
        </div>
        <p class="small muted">${JText("Средний не включает итоговый тест. Укажите предмет в карточке занятия или привяжите его через выдачу тем. Если у группы один предмет, он определяется автоматически. При пороге выше нуля заполните все проведённые занятия. Пустая отметка снижает процент и не даёт получить автомат, даже если занятие не отмечено у всей группы.", "The average excludes the final test. Set the thresholds for an automatic pass.")}</p>
      </section>
      <section><h3>${JText("Задолженность", "Outstanding work")}</h3>
        <div class="at-grid">
          ${number("atLimit",JText("Должник от, шт. (0: без порога)", "Outstanding item threshold (0: no threshold)"),r.debt_limit ?? 5,10000,1)}
          ${number("atAccepted",JText("Работа принята от", "Minimum passing assignment grade"),r.accepted_min ?? 2.5)}
          ${check("atAll",JText("После достижения порога сдать все обязательные работы", "Require all mandatory work to be completed after the threshold is reached"),r.require_all!==false)}
          ${select("atViolationDebt",JText("Нарушения по обычным работам и тестам", "Violations on regular assignments and tests"),{journal:JText("Как в настройках журнала", "Use gradebook settings"),count:JText("Считать долгом", "Count as outstanding"),ignore:JText("Не считать долгом", "Do not count as outstanding")},r.ordinary_violation_debt || "journal")}
        </div>
        <p class="small muted">${JText("Сами пометки о нарушениях остаются. Долги за возвраты, несдачу, низкий балл и отдельные правила по комментариям сохраняются. Условия итогового теста и учёт оценок в среднем не меняются.", "Violation flags remain visible. Missing issued work is handled separately.")}</p>
        <p class="small muted">${JText("Должник фиксируется при попытке сдачи итогового теста, если достигнут порог. При включённом требовании сдать все работы преподаватель может зафиксировать одного студента на вкладке «Результаты», даже если сейчас долгов меньше порога. Долг только за итоговый тест не учитывается.", "Outstanding status is recorded when the student attempts the final test or the teacher records it manually.")}</p>
      </section>
      <section id="atScoring"><h3>${JText("Как выставлять оценку", "Grading method")}</h3>
        <div class="at-grid">
          ${select("atScore",JText("За семестр", "For each semester"),{parts:JText("Среднее по категориям", "Average of category averages"),all:JText("Среднее всех оценок", "Average of all grades"),final:JText("Итоговый тест", "Final test")},r.score_mode || "parts")}
          ${select("atCourse",JText("За предмет", "For the subject"),{average:JText("Среднее семестров", "Average across semesters"),last:JText("Последний семестр", "Last semester")},r.course_mode || "average")}
          ${check("atRound",JText("Округлять до оценки 2–5", "Round to a grade from 2 to 5"),r.round_grade)}
        </div>
        <p class="small muted">${JText("Категории: среднее за работы, среднее за обычные тесты и балл итогового теста. Учитываются только заполненные категории. При освобождении от итогового теста вместо его балла используется средний, если выбрана оценка только по тесту.", "Categories include assignments, regular tests and the final test. If the student is exempt and only the test grade is used, the average is used instead.")}</p>
      </section>
      <div id="atError" class="at-error" role="alert"></div>
    </form>`;
  }
  function results(group,subject,name,rule) {
    if (!rule) return ("<p>" + JText("Сначала сохраните правила аттестации.", "Save the assessment rules first.") + "</p>");
    const columns = rule.semesters.map(t => `<th>${esc(t.semester)}</th>`).join("");
    if (!group) return ("<p>" + JText("Выберите группу в журнале.", "Select a group in the gradebook.") + "</p>");
    // Список группы не зависит от того, успели ли поставить первую оценку.
    const students = new Map((group.students || []).map(s=>[s.name,s]));
    const names = unique([...(group.roster || []), ...students.keys()]);
    const hasTopics = group.topics?.some(t=>t.subject===subject);
    const rows = names.filter(n=>!name || n===name).map(n=>{
      const s = students.get(n);
      const a = s?.attestations?.find(c=>c.subject===subject);
      if (!a || (subject && !hasTopics && !group.assigned_subjects?.includes(subject))) {
        return `<tr><th scope="row">${esc(n)}</th><td colspan="${rule.semesters.length+1}">${JText("Нет результатов по предмету", "No results for this subject")}</td></tr>`;
      }
      return `<tr><th scope="row">${esc(s.name)}</th>${a.semesters.map(t=>{
        const canFix = rule.require_all!==false && t.debts>0 && !t.locked;
        const canReset = (t.locked || t.cheated) && !t.confirmed && !t.at_limit;
        const values = [ `${JText("посещаемость", "attendance")} ${t.attendance==null?"—":fmtNum(t.attendance)+" %"} (${t.visited}/${t.held})`, `${JText("долгов по работам:", "outstanding assignments:")} ${t.debts}`];
        const testScore = t.auto_test_grade === 5 ? ('<span class="at-test-five">' + JText("5 · автомат", "5 · automatic pass") + '</span>') : t.test_raw != null && t.test_raw !== t.test_grade
          ? `${JText("исходный балл", "original score")} ${fmtNum(t.test_raw)}${JText(", оценка", ", grade")} ${fmtNum(t.test_grade)}` : fmtNum(t.test_grade);
        if (t.auto_source !== "avg") values.unshift(`${JText("средний", "average")} ${fmtNum(t.average)}`);
        if (t.attendance_unknown) values.push(`${JText("не отмечено:", "unmarked:")} ${t.attendance_unknown}`);
        const sourceLabel = builtInSources().find(([id]) => id === t.auto_source)?.[1] || t.auto_source_label || JText("Средний", "Average");
        const autoDetail = t.manual_credit ? "" : t.auto_reason ? `${JText("Нет автомата:", "No automatic pass:")} ${reasonText(t.auto_reason)}.`
          : t.eligible && !t.automatic && !t.test_exempt ? JText("Условия автомата выполнены, но итоговый тест обязателен.", "Automatic pass criteria met, but the final test is mandatory.") : "";
        return `<td><b>${mark(t.result)}${t.automatic?JText(" · автомат", " · automatic pass"):""}</b> ${esc(reasonText(t.reason))}
          <div class="small at-source-result">${JText("Для автомата:", "Automatic pass:")} ${esc(sourceLabel)} · <b>${scoreNumber(t.auto_source_value)}</b> ${JText("(порог", "(threshold")} ${scoreNumber(rule.auto_average ?? 4.3)})</div>
          ${t.auto_source_error && !String(autoDetail).includes(reasonText(t.auto_source_error)) ? `<div class="small">${esc(reasonText(t.auto_source_error))}</div>` : ""}
          <div class="small muted">${values.join(" · ")}</div>
          ${autoDetail ? `<div class="small">${esc(autoDetail)}</div>` : ""}
          <div class="small">${JText("Тест:", "Test:")} ${esc(t.test_code || JText("не выбран", "not selected"))} · ${testScore}${t.test_exempt?JText(" (необязателен)", " (optional)"):""}</div>
          ${t.test_debt && t.status !== "test" ? `<div class="small">${JText("Долг за итоговый тест. Нужен исходный балл от", "Outstanding final test. Required original score: at least")} ${fmtNum(rule.test_min ?? 2.5)}</div>` : ""}
          ${t.debts ? `<div class="small">${JText("Долги:", "Outstanding work:")} ${esc(t.debt_codes.join(", "))}</div>` : ""}
          ${t.strict && t.pending_codes.length ? `<div class="small">${JText("Осталось принять:", "Still to complete:")} ${esc(t.pending_codes.join(", "))}</div>` : ""}
          ${t.cheated && !t.manual_credit && !t.confirmed && !t.retake ? ('<div class="small">' + JText("Пересдача принята", "Retake accepted") + '</div>') : ""}
          ${t.locked && (t.debts || t.pending_codes.length) ? ('<div class="small">' + JText("Должник зафиксирован", "Outstanding status recorded") + '</div>') : ""}
          ${rule.kind === "credit" ? `<button type="button" class="btn sm" data-at-credit="${esc(s.name)}" data-term="${esc(t.semester)}" data-enable="${!t.manual_credit}">${t.manual_credit ? JText("Снять ручной зачёт", "Clear manual pass") : JText("Поставить + за семестр", "Record semester pass (+)")}</button> <button type="button" class="btn sm ghost" data-at-minus="${esc(s.name)}" data-term="${esc(t.semester)}" data-mark="${t.manual_minus?"":"-"}">${t.manual_minus?JText("Снять ручной незачёт", "Clear manual fail"):JText("Поставить − за семестр", "Record semester fail (−)")}</button>` : ""}
          ${!subject && rule.kind!=="credit" ? `<label class="field"><span>${JText("Итоговая оценка за семестр", "Final semester grade")}</span><select class="select input" data-at-grade="${esc(s.name)}" data-term="${esc(t.semester)}">${opts([["",JText("По правилам", "Use rules")],...[2,3,4,5].map(n=>[n,String(n)])], t.manual_grade ?? "")}</select></label>` : ""}
          ${canFix ? `<button type="button" class="btn sm ghost" data-at-fix="${esc(s.name)}" data-term="${esc(t.semester)}" data-reset="false">${JText("Зафиксировать должника", "Record outstanding status")}</button>` : ""}
          ${canReset ? `<button type="button" class="btn sm ghost" data-at-fix="${esc(s.name)}" data-term="${esc(t.semester)}" data-reset="true">${JText("Снять фиксацию", "Clear recorded status")}</button>` : ""}
        </td>`;
      }).join("")}<td><b>${mark(a.result)}</b></td></tr>`;
    }).join("");
    return `<p>${esc(group?.name || JText("Группа не выбрана", "No group selected"))} · ${kinds()[rule.kind]} · ${esc(rule.academic_year)} · ${rule.cumulative?JText("Накопительно", "Cumulative"):JText("По семестрам", "Per semester")}</p>
      ${name?('<button type="button" class="btn sm ghost" id="atShowAll">' + JText("Показать всю группу", "Show entire group") + '</button>'):""}
      ${rows?`<div class="at-scroll"><table><thead><tr><th>${JText("Студент", "Student")}</th>${columns}<th>${JText("За предмет", "For the subject")}</th></tr></thead><tbody>${rows}</tbody></table></div>`:names.length?("<p>" + JText("Студент не найден в выбранной группе.", "Student not found in the selected group.") + "</p>"):("<p>" + JText("В группе пока нет студентов.", "No students in this group yet.") + "</p>")}`;
  }

  async function open(preferred = null, name = "", focusSemester = "") {
    const requestedGroup = S.jGroup, host = $("#jBody");
    let journal;
    try { journal = await withPendingAction("journal-attestation", JText("Загружаю аттестацию…", "Loading assessment…"), () => api("journal")); }
    catch (e) { toast(String(e),"err"); return; }
    if (!journal || S.view !== "journal" || S.jGroup !== requestedGroup || $("#jBody") !== host) return;
    const activeGroup = () => journal.groups.find(g=>g.name===S.jGroup);
    const group = activeGroup();
    const all = unique([...(group?.assigned_subjects || []), ...(group?.topics || []).map(t=>t.subject),
      ...journal.subjects, ...Object.keys(journal.attestation_rules || {})]);
    if (!group && !all.length) {
      toast(JText("Сначала укажите предмет в карточке темы или добавьте его в настройках.", "Set a subject on the topic or add one in Settings first."),"err");
      return;
    }
    const present = unique([...(group?.assigned_subjects || []), ...(group?.topics || []).map(t=>t.subject)]);
    const localFirst = group && (group.unassigned_rule || group.topics?.some(t=>!t.subject) || !present.length);
    const selected = preferred==="" && group ? "" : [preferred,S.jFilter.subject].find(s=>all.includes(s)) ?? (localFirst ? "" : (present[0] || all[0] || ""));
    const choices = [...(group?[["",`${JText("Без предмета ·", "No subject ·")} ${group.name}`]]:[]),...all.map(s=>[s,s])];
    const md = simpleModal(JText("Аттестация по предмету", "Subject assessment"),`
      <div class="at-top"><label class="field"><span>${JText("Предмет или оценки группы без предмета", "Subject or group grades without a subject")}</span>
      <select id="atSubject" class="input select">${opts(choices,selected)}</select></label>
      <div class="seg"><button id="atRules">${JText("Правила", "Rules")}</button><button id="atResults">${JText("Результаты", "Results")}</button></div></div>
      <p class="small muted" id="atScope"></p><div id="atPane"></div>`, {width:1020,foot:`
      <button class="btn ghost danger" id="atDisable">${JText("Отключить для предмета", "Disable for subject")}</button><span style="flex:1"></span>
      <button class="btn ghost" id="atClose">${JText("Закрыть", "Close")}</button><button class="btn primary" id="atSave">${JText("Сохранить", "Save")}</button>`});
    md.el.classList.add("at-modal");
    const q = selector => $(selector,md.el);
    const value = id => q("#"+id).value;
    const yes = id => q("#"+id).checked;
    const num = id => Number(value(id));
    const subject = () => value("atSubject");
    const saved = () => !subject() ? activeGroup()?.unassigned_rule ?? null : Object.hasOwn(journal.attestation_rules || {},subject()) ? journal.attestation_rules[subject()] : null;
    const refresh = async () => withPendingAction(Symbol("journal-attestation-refresh"), JText("Пересчитываю аттестацию…", "Recalculating assessment…"), async () => {
      journal=await api("journal");
      await loadJournal();
      if (S.view==="journal") renderJournal();
    });
    q("#atClose").onclick=md.close;
    const message = error => {
      const field = q("#atError");
      if (field) {field.textContent=String(error);field.scrollIntoView({block:"nearest"});}
      else toast(String(error),"err");
    };

    let draft, dirty=false;
    const readTerms = () => Array.from(q("#atTerms").children, (_,i) =>
      ({semester:value("atSem"+i),test_code:value("atTest"+i),auto:yes("atAuto"+i),auto_source:value("atSource"+i),result_column:value("atColumn"+i)}));
    function paintTerms() {
      const count=num("atCount");
      const year=value("atYear");
      const defaults=[1,2].map(n=>`${n} семестр ${year.slice(0,5)}${year.slice(-2)}`);
      const semesters=unique([...journal.semesters,...defaults,...draft.map(t=>t.semester)]);
      const group=activeGroup();
      while(draft.length<count){
        const next=unique([...(group?.topics || []).filter(t=>t.subject===subject()).map(t=>t.semester),...defaults])
          .find(s=>!draft.some(t=>t.semester===s));
        draft.push({semester:next || defaults[1],test_code:"",auto:true});
      }
      q("#atMode").disabled=count===1;
      q("#atCourse").disabled=count===1;
      q("#atTerms").innerHTML=draft.slice(0,count).map((t,i)=>{
        const tests=(group?.topics || []).filter(x=>x.subject===subject() && x.semester===t.semester && ["test","exam"].includes(x.kind));
        const values=[["",JText("Единственная итоговая аттестация", "Only final assessment")],...tests.map(x=>[x.code,[x.code_label||x.code,x.title].filter(Boolean).join(" · ")])];
        if (t.test_code && !tests.some(x=>x.code===t.test_code)) values.push([t.test_code,t.test_code+JText(" (нет в группе)", " (not in this group)")]);
        return `<div class="at-period">
          <label class="field"><span>${JText("Период", "Period")} ${i+1}</span><select id="atSem${i}" class="input select">${opts(semesters.map(s=>[s,semesterChoiceLabel(s,semesters,JText)]),t.semester)}</select></label>
          <label class="field"><span>${JText("Итоговый тест", "Final test")}</span><select id="atTest${i}" class="input select">${opts(values,t.test_code)}</select></label>
          ${select("atColumn"+i,JText("Столбец итога", "Result column"),{auto:JText("Авто", "Auto"),show:JText("Показывать", "Show"),hide:JText("Скрыть", "Hide")},t.result_column || "auto")}
          ${check("atAuto"+i,JText("Автомат", "Automatic pass"),t.auto!==false)}
          ${group?`<button type="button" class="btn sm" id="atMake${i}">${JText("+ Столбец теста", "+ Test column")}</button>`:""}</div>`;
      }).join("");
      const paintSources=()=>{q("#atSources").innerHTML=draft.slice(0,count)
        .map((_,i)=>sourceField(group,subject(),draft,i,count===2 && value("atMode")==="cumulative")).join("");};
      paintSources();
      const capture=()=>readTerms().forEach((t,i)=>draft[i]=t);
      q("#atSources").onchange=capture;
      q("#atMode").onchange=()=>{capture();paintSources();};
      draft.slice(0,count).forEach((_,i)=>{
        q("#atSem"+i).onchange=()=>{capture();draft[i].test_code="";paintTerms();};
        q("#atTest"+i).onchange=()=>{capture();paintSources();};
        q("#atColumn"+i).onchange=capture;
        q("#atAuto"+i).onchange=()=>{capture();q("#atSource"+i).disabled=!draft[i].auto;};
        if(group)q("#atMake"+i).onclick=async()=>{
          capture();
          const semester=draft[i].semester;
          const base=JText("Итог · ", "Result · ")+scopeName(subject())+" · "+semester;
          let code=base,n=1;
          while(group.codes_all.includes(code))code=base+" · "+(++n);
          if(!await askConfirm(`${JText("Добавить пустой столбец «", "Add empty column “")}${code}${JText("» в группу «", "” to group “")}${group.name}${JText("»? Он останется в журнале, даже если не сохранять правила.", "”? It will remain in the gradebook even if you do not save these rules.")}`, {title:JText("Итоговый тест", "Final test"),ok:JText("Добавить", "Add")}))return;
          try {
            await api("journal_topic",{group:group.name,code,create_only:true,action:"set",topic:{kind:"exam",subject:subject(),semester,title:JText("Итоговый тест", "Final test")}});
            await refresh();
            draft[i].test_code=code;dirty=true;paintTerms();
          } catch(e){message(e);}
        };
      });
    }
    const discard=async()=>!dirty || await askConfirm(JText("Изменения правил не сохранены. Продолжить без сохранения?", "Changes to the rules have not been saved. Continue without saving?"),{title:JText("Правила аттестации", "Assessment rules"),ok:JText("Продолжить", "Continue")});
    let current=selected, revision=0;
    async function paint(showResults) {
      const request=++revision;
      dirty=false;current=subject();
      const pane=q("#atPane");
      q("#atScope").textContent=subject() ? JText("Правила этого предмета действуют во всех группах.", "Rules for this subject apply to all groups.") :
        `${JText("Только для группы «", "Only for group “")}${activeGroup()?.name}${JText("»: учитываются оценки из столбцов, которым не назначен предмет. Оценки по названным предметам сюда не входят.", "”: only grades in columns without an assigned subject are included.")}`;
      q("#atDisable").textContent=subject()?JText("Отключить для предмета", "Disable for subject"):JText("Отключить для этой группы", "Disable for this group");
      q("#atResults").classList.toggle("on",showResults);
      q("#atRules").classList.toggle("on",!showResults);
      q("#atSave").hidden=showResults;
      q("#atDisable").hidden=showResults || !saved();
      if(showResults) {
        // Без фильтра ядро не считает предметы, по которым у группы ещё нет тем.
        // Не подменяем общий снимок редактора выборкой одного предмета.
        const chosen=subject(), groupName=S.jGroup, rule=saved();
        let group=activeGroup();
        if(rule) {
          pane.innerHTML=('<div class="thinking" role="status"><div class="spinner" aria-hidden="true"></div>' + JText("Загружаю результаты…", "Loading results…") + '</div>');
          try {
            const scoped=await api("journal",{f_subject:chosen});
            if(request!==revision || !md.el.isConnected || chosen!==subject() || groupName!==S.jGroup)return;
            group=scoped.groups.find(g=>g.name===groupName);
          } catch(e) {
            if(request===revision && md.el.isConnected) pane.textContent=String(e);
            return;
          }
        }
        pane.innerHTML=results(group,chosen,name,rule);
        if(q("#atShowAll"))q("#atShowAll").onclick=()=>{name="";paint(true);};
        const creditButtons=$$("[data-at-credit]",pane);
        if(focusSemester) {
          creditButtons.find(b=>b.dataset.atCredit===name && b.dataset.term===focusSemester)?.focus();
          focusSemester="";
        }
        [...creditButtons,...$$("[data-at-minus]",pane)].forEach(b=>b.onclick=async()=>{
          if(request!==revision || !md.el.isConnected || chosen!==subject() || groupName!==S.jGroup)return;
          b.disabled=true;
          try {
            await api("journal_semester_credit",{group:groupName,student:b.dataset.atCredit??b.dataset.atMinus,subject:chosen,
              semester:b.dataset.term,academic_year:rule.academic_year,mark:b.dataset.mark??(b.dataset.enable==="true"?"+":"")});
            await refresh();
            if(md.el.isConnected && request===revision)await paint(true);
          }catch(e){b.disabled=false;message(e);}
        });
        $$("[data-at-grade]",pane).forEach(b=>b.onchange=async()=>{
          if(request!==revision || !md.el.isConnected || chosen!==subject() || groupName!==S.jGroup)return;
          b.disabled=true;
          try {
            await api("journal_group_grade",{group:groupName,student:b.dataset.atGrade,semester:b.dataset.term,academic_year:rule.academic_year,kind:rule.kind,grade:b.value===""?null:Number(b.value)});
            await refresh();
            if(md.el.isConnected && request===revision)await paint(true);
          }catch(e){if(md.el.isConnected && request===revision)await paint(true);message(e);}
        });
        $$("[data-at-fix]",pane).forEach(b=>b.onclick=async()=>{
          const reset=b.dataset.reset==="true";
          const student=b.dataset.atFix, semester=b.dataset.term;
          const resetText = saved()?.cheating === "no_retake"
            ? JText("Снять фиксацию по долгам? Текущие оценки и нарушения останутся.", "Clear the recorded outstanding status? Current grades and violations will remain.")
            : JText("Убрать сохранённое обязательство по долгам и пересдаче? Текущие оценки и нарушения останутся.", "Clear the recorded obligation to complete outstanding work and retake the test? Current grades and violations will remain.");
          if (!await askConfirm(`${student}, ${chosen}, ${semester}. ${reset?resetText:JText("До сдачи всех обязательных работ семестр не будет зачтён. Оценки и ранее выгруженные файлы не изменятся. Зафиксировать?", "The semester will not be passed until all mandatory assignments are completed. Grades and previously exported files will not change. Record this decision?")}`,
            {title:JText("Решение преподавателя", "Teacher’s decision"),ok:reset?JText("Снять", "Clear"):JText("Зафиксировать", "Record")}))return;
          if(request!==revision || !md.el.isConnected || chosen!==subject() || groupName!==S.jGroup)return;
          try{
            await api("journal_attestation_fix",{group:groupName,student,semester,subject:chosen,academic_year:rule.academic_year,reset});
            await refresh();paint(true);
          }catch(e){message(e);}
        });
        return;
      }
      const r=saved() || defaultRule(subject(),activeGroup(),journal);
      pane.innerHTML=form(r);
      draft=r.semesters.map(t=>({...t}));
      paintTerms();
      const updateKind=()=>q("#atScoring").hidden=value("atKind")==="credit";
      updateKind();
      q("#atKind").onchange=updateKind;
      const updateCheating = () => {
        const mode = value("atCheating");
        q("#atCheatingHelp").textContent = mode === "no_retake"
          ? JText("Если вы вручную отметили списывание в ячейке итогового теста, семестр не засчитывается даже при проходном балле или автомате. Пересдача не назначается. Если пометка ошибочна, снимите её в ячейке.", "If copying is manually confirmed in the final test cell, the semester is not passed, regardless of score or automatic pass. No retake is assigned. Remove the flag in the cell if it was set by mistake.")
          : mode === "ignore" ? JText("Применяются обычные условия предмета без отдельного правила за списывание.", "Apply ordinary subject rules without a separate copying rule.")
          : JText("Списывание подтверждается вручную в ячейке теста. Для пересдачи введите новый балл и снимите пометку о нарушении. Текст отзыва сам по себе не считается подтверждением.", "Confirm copying manually in the test cell. To record a retake, enter the new score and remove the violation flag. Feedback alone is not confirmation.");
      };
      q("#atCheating").onchange=updateCheating;
      updateCheating();
      q("#atCount").onchange=paintTerms;
      q("#atYear").onchange=()=>{if(/^\d{4}\/\d{4}$/.test(value("atYear")))paintTerms();};
      q("#atForm").oninput=()=>{dirty=true;};
      q("#atForm").onsubmit=e=>{e.preventDefault();q("#atSave").click();};
    }
    q("#atSubject").onchange=async()=>{
      if(!await discard()){q("#atSubject").value=current;return;}
      name="";paint(q("#atResults").classList.contains("on") && !!saved());
    };
    q("#atRules").onclick=()=>{if(!q("#atForm"))paint(false);};
    q("#atResults").onclick=async()=>{if(await discard())paint(true);};
    async function commit(remove){
      const rules={...journal.attestation_rules};
      const button=remove?q("#atDisable"):q("#atSave");
      if(remove) {
        if(!await askConfirm(subject()?JText("Отключить расчёт по этому предмету во всех группах? Оценки и отметки останутся в журнале.", "Disable calculation for this subject in all groups? Grades and marks will remain in the gradebook."):JText("Отключить аттестацию без предмета только для этой группы? Оценки и ручные решения останутся в журнале.", "Disable assessment without a subject for this group only? Grades and manual decisions will remain in the gradebook."),{title:JText("Аттестация", "Assessment"),ok:JText("Отключить", "Disable")}))return;
        delete rules[subject()];
      }else{
        if(!q("#atForm").reportValidity())return;
        const semesters=readTerms();
        if(new Set(semesters.map(t=>t.semester)).size !== semesters.length){message(JText("Выберите два разных семестра.", "Select two different semesters."));return;}
        Object.defineProperty(rules,subject(),{enumerable:true,configurable:true,value:{
          kind:value("atKind"), academic_year:value("atYear").trim(), semesters,
          cumulative:semesters.length===2 && value("atMode")==="cumulative",
          auto_average:num("atAvg"), auto_attendance:num("atPct"), auto_debts:num("atAllowed"), attendance_mode:value("atAttendance"),
          auto_final_five:yes("atAutoFive"), test_requirement:value("atRequirement"), test_min:num("atTestMin"), cheating:value("atCheating"),
          accepted_min:num("atAccepted"), debt_limit:num("atLimit"), require_all:yes("atAll"),
          ordinary_violation_debt:value("atViolationDebt"),
          score_mode:value("atScore"), round_grade:yes("atRound"), course_mode:value("atCourse")
        }});
      }
      button.disabled=true;
      try{
        if (!subject()) {
          if (!remove && !await askConfirm(`${JText("Сохранить правила для оценок без предмета только в группе «", "Save rules for grades without a subject only in group “")}${activeGroup().name}»?`,{title:JText("Правила группы", "Group rules"),ok:JText("Сохранить", "Save")}))return;
          await api("journal_group_rule",{group:activeGroup().name,previous:saved(),rule:remove ? null : rules[""]});
        } else if(!await saveSettings({attestation_rules:rules}))return;
        await refresh();paint(!remove);
      }catch(e){message(e);}
      finally{button.disabled=false;}
    }
    q("#atSave").onclick=()=>commit(false);
    q("#atDisable").onclick=()=>commit(true);
    paint(!!name);
  }
  return {columns,open,displayPeriod: value => JText(value, periodLabel(value, false))};
})();
