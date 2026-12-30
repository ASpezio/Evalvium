// Таблица работ и фильтры. Действия над файлами остаются в контроллере.
 /** @param {{
  * checkingText:(ru:string,en:string)=>string, ICON:{down:string,trash:string}, canRoster:boolean, blindControls:string,
  * works:ReadonlyArray<{program?:string}>, groups:ReadonlyArray<{name:string,program?:string,works:number}>, progs:string[],
  * F:{wGroup:string,wQuery:string,wStatus:string}, esc:(s:string)=>string, dropzone:(kind:string,title:string,hint:string)=>string,
  * emptyArt:(title:string,hint:string)=>string, integrityToolbar:string, shownCount:number, tableRows:string
  * }} props */
export function submissions({checkingText, ICON, canRoster, blindControls, works, groups, progs, F, esc, dropzone, emptyArt, integrityToolbar, shownCount, tableRows}) {
  return `
    <div class="page-head"><div>
      <h1 class="page-title">${checkingText("Работы студентов", "Student submissions")}</h1>
      <p class="page-lead">${checkingText("Выберите семестр для всей партии. «1 семестр» и «2 семестр» подходят для любого учебного года. Выберите тот же семестр, что и у набора заданий, либо проверьте работу без задания.", "Choose a semester for the whole batch. Semester 1 and Semester 2 can be reused every academic year. Choose the assignment set’s semester, or grade without an assignment.")}</p>
    </div><div class="head-actions"><button class="btn" id="photoBtn" title="${checkingText("Фото страниц тетради одного студента — одна работа", "Group one student’s photographed pages into one submission")}">${checkingText("Работа по фото…", "Submission from photos…")}</button><button class="btn" id="moodleBtn">${ICON.down}${checkingText("Импорт из Moodle", "Import from Moodle")}</button><button class="btn" id="grpBtn">${checkingText("Группы и направления", "Groups and programs")}</button>${canRoster ? `<button class="btn" id="wRoster">${checkingText("Список студентов и варианты", "Roster and variants")}</button>` : ""}<button class="btn" id="arcBtn" title="${checkingText("Локальные отпечатки работ прошлых лет", "Local fingerprints of previous years’ submissions")}">${checkingText("Архив прошлых лет", "Previous years’ archive")}</button>${works.length ? `<button class="btn ghost danger" data-professional-only id="filterWorks">${checkingText("Удалить работы по фильтру…", "Delete filtered submissions…")}</button><button class="btn ghost danger" data-professional-only id="clearWorks">${ICON.trash}${checkingText("Очистить", "Clear")}</button>` : ""}</div></div>
    ${blindControls}
    ${dropzone("works", checkingText("Перетащите сюда работы, папку или архив Moodle", "Drop submissions, a folder or a Moodle archive here"), checkingText("Перетащите один ZIP из Moodle, чтобы открыть окно импорта. Для папки или нескольких файлов откроется разбор: можно исправить ФИО и задание, связать документы Word, таблицы Excel, презентации PowerPoint (включая .doc, .xls и .ppt), базы Access и схемы Draw.io в одну работу. Фото страниц одного студента («Лесовиков_1.jpg», «Лесовиков_2.jpg» или его папка) станут одной работой. Слева от кнопок выберите группу (или «Группа = папка»: «…\\Работы\\ИС-21\\Лесовиков.docx» → группа «ИС-21»).", "Drop one Moodle ZIP to import it. For folders or multiple files, review names and assignments and group related files before adding them."))}
    ${!works.length ? `<div style="margin-top:30px">${emptyArt(checkingText("Работ пока нет", "No submissions yet"), checkingText("Добавьте файл или папку с работами студентов", "Add a file or a folder of student submissions"))}</div>` : `
    <div class="toolbar" style="margin-top:18px">
      <input class="input search lock-ok" id="wq" aria-label="${checkingText("Поиск: фамилия, файл, группа", "Search by name, file or group")}" placeholder="${checkingText("Поиск: фамилия, файл, группа", "Search by name, file or group")}" value="${esc(F.wQuery)}">
      <select class="select input lock-ok" id="wg" aria-label="${checkingText("Фильтр по группе", "Filter by group")}">
        <option value="all">${checkingText("Все группы (", "All groups (")}${works.length})</option>
        ${progs.length ? `<optgroup label="${checkingText("Направления", "Programs")}">${progs.map((p) => `<option value="prog:${esc(p)}" ${F.wGroup === "prog:" + p ? "selected" : ""}>${esc(p)} (${works.filter((w) => w.program === p).length})</option>`).join("")}</optgroup>` : ""}
        <optgroup label="${checkingText("Группы", "Groups")}">${groups.filter((g) => g.works).map((g) => `<option value="${esc(g.name)}" ${F.wGroup === g.name ? "selected" : ""}>${esc(g.name)}${g.program ? ` • ${esc(g.program)}` : ""} (${g.works})</option>`).join("")}</optgroup>
      </select>
      <div class="fchips">${[["all", checkingText("Все", "All")], ["new", checkingText("Не проверены", "Not graded")], ["done", checkingText("Проверены", "Graded")], ["signs", checkingText("Наблюдения", "Observations")], ["viol", checkingText("Отметки проверки", "Recorded flags")], ["look", checkingText("На ручную проверку", "Needs manual review")]].map(([k, l]) => `<button type="button" class="chip ${F.wStatus === k ? "on" : ""}" data-ws="${k}" aria-pressed="${F.wStatus === k}">${l}</button>`).join("")}</div>
    </div>
    ${integrityToolbar}
    <div data-rv-filters></div>
    <div id="bulkBox"></div>
    <h3 class="sec">${checkingText("Показано", "Shown")} <span class="count">${shownCount} ${checkingText("из", "of")} ${works.length}</span></h3>
    <div class="table-scroll" role="region" aria-label="${checkingText("Работы студентов", "Student submissions")}" tabindex="0"><table class="table">
      <thead><tr><th class="check"><input type="checkbox" class="cbx lock-ok" id="selAll" title="${checkingText("Выбрать все показанные", "Select all visible")}"></th><th style="width:34px"></th><th>${checkingText("Студент / файл", "Student / file")}</th><th>${checkingText("Группа", "Group")}</th><th>${checkingText("Вариант", "Variant")}</th><th>${checkingText("Задание", "Assignment")}</th><th class="num">${checkingText("Слов", "Words")}</th><th>${checkingText("Признаки", "Indicators")}</th><th style="width:60px">${checkingText("Оценка", "Grade")}</th><th></th></tr></thead>
      <tbody>${tableRows}</tbody>
    </table></div>`}`;
}
