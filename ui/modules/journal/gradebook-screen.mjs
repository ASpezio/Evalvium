// Главный экран журнала: сборка инструментов, чтение состояния и доступность выгрузки.
// Ядро, тема, окно и команды полной редакции передаются оболочкой явно.
/** @param {{
 * JText:(ru:string,en:string)=>string, ICON:Record<string,string>, full:()=>boolean, checking:()=>boolean,
 * renderHTML:(node:HTMLElement,html:()=>string)=>void, groupWorkflowActions:(node:HTMLElement,groups:Array<[()=>string,string]>)=>void,
 * actions:Record<string,()=>unknown>, addTools:(node:HTMLElement)=>void, addCanvas?:(node:HTMLElement)=>void,
 * read:()=>Promise<unknown>, draw:()=>void, exportJournal:(fmt:string)=>unknown, waitHtml:(label:string)=>string, esc:(s:string)=>string
 * }} ctx */
export function createGradebookScreen(ctx) {
  const {JText,ICON,renderHTML} = ctx;
  /** @param {HTMLElement} v */
  return async v => {
    const full = ctx.full(), checking = ctx.checking();
    renderHTML(v, () => `<div class="page-head"><div>
        <h1 class="page-title">${JText("Журнал группы", "Group gradebook")}</h1>
        <p class="page-lead">${JText("Оценки за семестр по работам и тестам, свои столбцы (пропуски, посещения), календарь заданий.", "Semester grades, custom columns and attendance")} ${full ? JText("Оценки проверки попадают сюда кнопкой «Записать текущую проверку».", "Use “Record grades” to add reviewed work to the gradebook.") : JText("Вносите оценки вручную или загружайте из Excel и Moodle.", "Enter grades manually or import them from Excel or Moodle.")}</p>
      </div><div class="head-actions">
        <!-- @edition full -->
        ${full ? `<button class="btn primary" id="jAdd">${JText("Записать текущую проверку", "Record current review")}</button>` : ""}
        <!-- @end -->
        <button class="btn" id="jAttestation">${JText("Аттестация", "Assessment")}</button>
        <button class="btn" id="jCal">${ICON.cal || ""}${JText("Календарь", "Calendar")}</button>
        <!-- @edition full -->
        <button class="btn" id="jMoodle" title="${JText("Загрузить оценки из Moodle в журнал или выгрузить журнал в Moodle", "Import grades from Moodle or export gradebook grades to Moodle.")}">${JText("Moodle ⇄ журнал", "Moodle ⇄ gradebook")}</button>
        <!-- @end -->
        <button class="btn" data-professional-only id="jSched" title="${JText("Даты выдачи и сроки сдачи — по графику занятий из Word, Excel", "Use a class schedule to set issue dates and deadlines")}${checking ? JText(" или с фото", " or from a photo") : ""}${JText("; создать график; выгрузить график групп", "; create a schedule or export group schedules")}">${JText("График занятий", "Class schedule")}</button>
        <!-- @edition full -->
        <button class="btn" data-professional-only id="jDates" title="${JText("Даты открытия и сроки сдачи заданий и тестов из Moodle — с сайта или из экспорта календаря (.ics)", "Opening dates and deadlines for Moodle assignments and tests")}">${JText("Сроки из Moodle", "Moodle deadlines")}</button>
        <!-- @end -->
        <button class="btn" id="jTeacherExports">${JText("Экспорт и анализ","Exports and analysis")}</button>
        <button class="btn" id="jTeacherOverview">${JText("Обзор преподавателя", "Teacher overview")}</button>
        <button class="btn" id="jAn" title="${JText("Средние, успеваемость, качество, СОУ, графики по темам и студентам, группа риска — с выгрузкой в Word, Excel и HTML", "Averages, pass rates, proficiency, charts and breakdowns")}">${JText("Статистика", "Statistics")}</button>
        <button class="btn" id="jGroups">${JText("Группы и направления", "Groups and programmes")}</button>
        <button class="btn" id="jImp" title="${JText("Готовый журнал из Excel — оценки и посещаемость сразу в журнал группы", "Import grades and attendance from an Excel gradebook.")}">${ICON.plus}${JText("Из Excel…", "Import from Excel…")}</button>
        <button class="btn" data-jexp="preview">${ICON.eye}${JText("Предпросмотр выгрузки", "Preview export")}</button>
        <button class="btn" data-jexp="xlsx">${ICON.down}Excel</button>
        <button class="btn" data-jexp="docx">${ICON.down}Word</button>
      </div></div>
      <div id="jBody" aria-busy="true"><div class="thinking" role="status"><div class="spinner" aria-hidden="true"></div>${JText("Загружаю журнал…", "Loading gradebook…")}</div></div>`);
    for (const [id, action] of Object.entries(ctx.actions)) {
      v.querySelector("#" + id)?.addEventListener("click", () => action());
    }
    const group = v.querySelector("#jGroups");
    if (group instanceof HTMLElement) ctx.addTools(group);
    ctx.groupWorkflowActions(v, [
      [() => JText("Ведение журнала", "Manage gradebook"), "#jAdd, #jGroups, #jwTools, #jAttestation, #jImp, #jMoodle"],
      [() => JText("Занятия и сроки", "Schedule and deadlines"), "#jCal, #jSched, #jDates"],
      [() => JText("Анализ группы", "Group analysis"), "#jTeacherOverview, #jAn"],
      [() => JText("Экспорт", "Export"), "#jTeacherExports, [data-jexp]"],
    ]);
    /* @edition full */
    const moodle = v.querySelector("#jMoodle");
    if (moodle instanceof HTMLElement) ctx.addCanvas?.(moodle);
    /* @end */
    const buttons = Array.from(v.querySelectorAll("button[data-jexp]")).filter(x => x instanceof HTMLButtonElement);
    buttons.forEach(b => b.addEventListener("click", () => ctx.exportJournal(b.dataset.jexp || "")));
    const body = v.querySelector("#jBody");
    if (!(body instanceof HTMLElement)) throw Error("Нет области журнала");
    const read = async () => {
      // Кнопки есть до ответа. Не подменять период выгрузки данными предыдущего экрана.
      buttons.forEach(b => { b.disabled = true; });
      body.setAttribute("aria-busy","true");
      body.innerHTML = ctx.waitHtml(JText("Загружаю журнал…", "Loading gradebook…"));
      try {
        await ctx.read();
        if (!body.isConnected || v.querySelector("#jBody") !== body) return;
        body.removeAttribute("aria-busy");
        ctx.draw();
        buttons.forEach(b => { b.disabled = false; });
      } catch (e) {
        if (!body.isConnected || v.querySelector("#jBody") !== body) return;
        body.removeAttribute("aria-busy");
        body.innerHTML = `<p class="bad-t">${ctx.esc(String(e))}</p><button class="btn" id="jReadRetry">${JText("Повторить загрузку", "Retry")}</button>`;
        body.querySelector("#jReadRetry")?.addEventListener("click", read);
      }
    };
    await read();
  };
}
