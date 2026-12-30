// «Задания»: фильтрация по области и семестру, список документов и наборов.
// Возвращаем именно показанные ключи: обработчики оболочки не вычисляют фильтр второй раз.
/** @typedef {{scope?:string,semester?:string}} ScopeRow */
/** @typedef {ScopeRow & {id:string,name:string,path:string,kind:string,code:string,hidden_count?:number,needs_pdf?:boolean}} Task */
/** @typedef {ScopeRow & {id:string}} SetRow */
/** @param {{
 * checkingText:(ru:string,en:string)=>string, ICON:Record<string,string>, renderHTML:(view:HTMLElement,html:()=>string)=>void,
 * dropzone:(kind:string,title:string,hint:string)=>string, esc:(s:string)=>string, checkingTermLabel:(s:string)=>string,
 * setCard:(set:SetRow)=>string, fileIco:(name:string)=>string, scopeOptions:(scope?:string)=>string, emptyArt:(title:string,hint:string)=>string
 * }} ctx */
export function createAssignmentScreen({checkingText,ICON,renderHTML,dropzone,esc,checkingTermLabel,setCard,fileIco,scopeOptions,emptyArt}) {
  /** @param {HTMLElement} v @param {{tasks:Task[],sets:SetRow[]}} st @param {{tasks:string,taskTerm?:string|null}} filters @param {number} fresh */
  return (v,st,filters,fresh) => {
    const kinds = () => ({ task: checkingText("Задание", "Assignment"), key: checkingText("Ответы (эталон)", "Answer key"), example: checkingText("Образец выполнения", "Worked example") });
    const scopes = [...new Set([...st.tasks.map((t) => t.scope || ""), ...st.sets.map((s) => s.scope || "")])];
    const f = filters.tasks;
    /** @param {string|undefined} scope */
    const fit = (scope) => f === "all" || (scope || "") === f;
    const terms = [...new Set(st.tasks.map(t => t.semester || ""))];
    if (filters.taskTerm == null || !terms.includes(filters.taskTerm)) filters.taskTerm = null;
    /** @param {ScopeRow} x */
    const visible = x => fit(x.scope) && (filters.taskTerm == null || filters.taskTerm === (x.semester || ""));
    const shownSets = st.sets.filter(visible);
    const shownTasks = st.tasks.filter(visible);
    renderHTML(v, () => `
      <div class="page-head"><div>
        <h1 class="page-title">${checkingText("Задания и ответы", "Assignments and answer keys")}</h1>
        <p class="page-lead">${checkingText("Загрузите задания всех вариантов и файл ответов и укажите, для кого они: для направления (СПО-9, СПО-11, Специалитет, Бакалавриат…) или для конкретной группы. Скрытые приписки против нейросетей приложение найдёт само.", "Upload the assignment variants and answer key, then choose who they’re for: one group or an entire program. The app detects hidden AI traps automatically.")}</p>
      </div><div class="head-actions"><button class="btn" id="photoTaskBtn" title="${checkingText("Нейросеть перепишет задание с фото или скана — любой предмет", "Use the model to transcribe an assignment from a photo or scan, for any subject")}">${ICON.plus}${checkingText("Задание с фото…", "Assignment from photo…")}</button><button class="btn" data-professional-only id="genAllBtn" ${st.sets.length ? "" : "disabled"} title="${checkingText("Новые варианты для одного или всех заданий", "Create new variants of one or more assignments")}">${checkingText("Генератор вариантов…", "Variant generator…")}</button><button class="btn" id="grpBtn">${checkingText("Группы и направления", "Groups and programs")}</button>${st.tasks.length ? `<button class="btn ghost danger" data-professional-only id="clearTasks">${ICON.trash}${checkingText("Очистить", "Clear")}</button>` : ""}</div></div>
      ${dropzone("tasks", checkingText("Перетащите сюда задания или папку практической работы", "Drop assignment files or a practical assignment folder here"), checkingText("Word (.doc, .docx), Excel (.xls, .xlsx), PowerPoint (.ppt, .pptx), PDF, ODT/ODS/ODP, RTF, CSV/TSV, TXT и Draw.io. Файлы с «Ответы» в названии станут эталоном, с «Пример» — образцом. Перед загрузкой выберите семестр и для кого задания. Одинаковые номера ПР в разных семестрах не объединяются.", "Word (.doc, .docx), Excel (.xls, .xlsx), PowerPoint (.ppt, .pptx), PDF, ODT/ODS/ODP, RTF, CSV/TSV, TXT and Draw.io. Files with “Ответы” in their names are treated as answer keys; “Пример” marks worked examples. Choose a semester and audience before uploading. The same assignment code in different semesters stays separate."))}
      ${terms.length > 1 ? `<div class="toolbar" style="margin-top:14px"><span class="small muted">${checkingText("Семестр:", "Semester:")}</span><div class="fchips">
        <button class="chip ${filters.taskTerm == null ? "on" : ""}" data-term-filter aria-pressed="${filters.taskTerm == null}">${checkingText("Все", "All")}</button>
        ${terms.map((n,i) => `<button class="chip ${filters.taskTerm === n ? "on" : ""}" data-term-filter="${i}" aria-pressed="${filters.taskTerm === n}">${esc(checkingTermLabel(n) || checkingText("Без семестра", "No semester"))}</button>`).join("")}</div></div>` : ""}
      ${scopes.length > 1 || (scopes.length === 1 && scopes[0]) ? `<div class="toolbar" style="margin-top:18px"><span class="small muted">${checkingText("Показать:", "Show:")}</span><div class="fchips">
        <button type="button" class="chip ${f === "all" ? "on" : ""}" data-tf="all" aria-pressed="${f === "all"}">${checkingText("Все", "All")}</button>
        ${scopes.map((sc) => `<button type="button" class="chip ${f === sc ? "on" : ""}" data-tf="${esc(sc)}" aria-pressed="${f === sc}">${sc ? esc(sc) : checkingText("Для всех групп", "All groups")}</button>`).join("")}</div></div>` : ""}
      ${shownSets.length ? `<h3 class="sec">${checkingText("Наборы заданий", "Assignment sets")} <span class="count">${shownSets.length}</span></h3><div class="sets">${shownSets.map(setCard).join("")}</div>` : ""}
      ${st.tasks.length ? `<h3 class="sec">${checkingText("Файлы", "Files")} <span class="count">${shownTasks.length}${shownTasks.length !== st.tasks.length ? ` ${checkingText("из", "of")} ${st.tasks.length}` : ""}</span></h3>
        <div class="list">${shownTasks.map((t, i) => `
          <div class="item task-file ${fresh && i >= shownTasks.length - fresh ? "in" : ""}" style="animation-delay:${i * 30}ms">
            ${fileIco(t.name)}
            <div style="min-width:0"><div class="item-title set-line" title="${esc(t.name)}">${esc(t.name)}${t.semester ? ` · ${esc(t.semester)}` : ""}</div><div class="item-sub set-line" title="${esc(t.path)}">${esc(t.path)}</div></div>
            <select class="select input" data-kind-of="${esc(t.id)}" title="${checkingText("Что это за файл", "File type")}">${Object.entries(kinds()).map(([k, l]) => `<option value="${k}" ${t.kind === k ? "selected" : ""}>${l}</option>`).join("")}</select>
            <select class="select input" data-scope-of="${esc(t.id)}" title="${checkingText("Для кого", "Assigned to")}">${scopeOptions(t.scope)}</select>
            <input class="input" data-code-of="${esc(t.id)}" value="${esc(t.code)}" title="${checkingText("Код набора: объединяются только файлы с одинаковым кодом, семестром и «для кого»", "Set code. Only files with the same code, semester and audience are grouped.")}">
            <div style="display:flex;gap:6px;align-items:center;justify-content:flex-end">${t.hidden_count ? `<span class="chip uv">${t.hidden_count} ${checkingText("скрыт.", "hidden")}</span>` : ""}${t.needs_pdf ? `<span class="chip warn">PDF…</span>` : ""}
            <button class="btn ghost sm lock-ok" data-view-doc="${esc(t.path)}" title="${checkingText("Открыть файл внутри приложения", "Open file in the app")}">${ICON.eye}</button><button class="btn ghost sm" data-del-task="${esc(t.id)}" title="${checkingText("Убрать", "Remove")}">${ICON.x}</button></div>
          </div>`).join("")}</div>` : `<div style="margin-top:30px">${emptyArt(checkingText("Пока пусто", "Nothing here yet"), checkingText("Начните с файла заданий или папки практической работы: задания всех вариантов и файл ответов", "Start with an assignment file or a folder containing all variants and the answer key."))}</div>`}
    `);
    return {terms,shownSets};
  };
}
