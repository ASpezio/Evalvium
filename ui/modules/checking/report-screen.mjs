// График, фильтры и строки ведомости. Маскирование имён и права на действия
// определяются в оболочке до передачи строк в представление.
/** @typedef {{id:string,n:number,group:string,variant:string|number|null,comment:string,grade:number|null,hallucinations?:number}} ReportRow */
/** @typedef {{id:string,outcome:{review?:string[],manual_review?:boolean}}} ReportWork */
/** @param {{
 * checkingText:(ru:string,en:string)=>string, ICON:{down:string}, esc:(s:string|number|null)=>string,
 * s:Record<string,number>,max:number,integrityCounts:Record<string,number>,f:string,rows:ReportRow[],multipleGroups:boolean,
 * isSelected:(id:string)=>boolean,byId:(id:string)=>ReportWork|undefined, reportName:(r:ReportRow,w?:ReportWork)=>string,
 * reviewBadges:(w?:ReportWork)=>string,integrityBadges:(id:string,hasWork:boolean)=>string,integrityToolbar:string,
 * gradeSvg:(grade:number|null,id:string|null,size:string)=>string,quoteBadge:()=>string
 * }} props */
export function report({checkingText, ICON, esc, s, max, integrityCounts, f, rows, multipleGroups, isSelected, byId, reportName, reviewBadges, integrityBadges, integrityToolbar, gradeSvg, quoteBadge}) {
  return `
    <div class="stats">
      <div class="card stat"><div class="dist">${[5, 4, 3, 2].map((g) => `<div class="bar"><i data-h="${(s["g" + g] / max) * 100}" style="background:var(--g${g})"></i><span style="color:var(--g${g})">${g}</span></div>`).join("")}</div><div class="k">${checkingText("Распределение оценок", "Grade distribution")}</div></div>
      <div class="card stat"><div class="v" data-count="${s.avg}" data-dec="2">0</div><div class="k">${checkingText("средний балл", "average grade")}</div></div>
      <div class="card stat"><div class="v" data-count="${s.checked}">0</div><div class="k">${checkingText("проверено из", "graded of")} ${s.total}</div></div>
      <div class="card stat"><div class="v" data-count="${integrityCounts['integrity-ai']}">0</div><div class="k">${checkingText("ИИ: признаки или отметки", "AI: indicators or flags")}</div></div>
      <div class="card stat"><div class="v" data-count="${integrityCounts['integrity-copy']}">0</div><div class="k">${checkingText("Списывание: сходство или отметки", "Copying: similarity or flags")}</div></div>
    </div>
    <div class="filters" style="margin-bottom:6px">
      ${[["all", checkingText("Все", "All")], ["5", "«5»"], ["4", "«4»"], ["3", "«3»"], ["2", "«2»"], ["viol", checkingText("Отметки проверки", "Recorded flags")], ["look", checkingText("На ручную проверку", "Needs manual review")], ["quotes", `${checkingText("Галлюцинации ·", "Unsupported claims ·")} ${s.hallucinations} ${checkingText("из", "of")} ${s.quotes_checked} ${checkingText("цитат", "quotes")}`], ["none", checkingText("Не проверены", "Not graded")]].map(([k, l]) => `<button type="button" class="chip lock-ok ${f === k ? "on" : ""}" data-f="${k}" aria-pressed="${f===k}">${l}</button>`).join("")}
      <span class="small muted" style="margin-left:auto">${rows.length} ${checkingText("строк", "rows")}</span>
    </div>
    ${integrityToolbar}
    <div data-rv-filters></div>
    <div class="section-actions"><button class="btn sm" data-professional-only id="filterReport">${checkingText("Удалить работы по фильтру…", "Delete filtered submissions…")}</button><button class="btn sm" id="repTeacherExports" ${rows.length ? "" : "disabled"}>${checkingText("Экспорт и анализ","Exports and analysis")}</button><button class="btn sm" data-professional-only id="repFgos" ${rows.length ? "" : "disabled"}>${checkingText("Матрица компетенций ФГОС", "Competency matrix (FGOS)")}</button></div>
    <div class="section-actions research-actions" data-professional-only>
      <b class="small">${checkingText("Обезличенные данные", "Anonymized data")}</b>
      ${["json", "csv"].map((fmt) => `<button class="btn sm" data-research="${fmt}" ${rows.length ? "" : "disabled"}>${ICON.down}${fmt.toUpperCase()}</button>`).join("")}
      <span class="muted small">${checkingText("Только завершённые проверки из видимых строк. Без ФИО, имён файлов и текста работ.", "Only completed reviews from visible rows. Excludes names and submissions themselves.")}</span>
    </div>
    <div class="table-scroll" role="region" aria-label="${checkingText("Итоговая ведомость", "Final grade report")}" tabindex="0"><table class="table report-table">
      <thead><tr><th><input type="checkbox" class="cbx" id="repAll" aria-label="${checkingText("Выделить видимые работы", "Select visible submissions")}"></th><th style="width:36px">№</th><th>${checkingText("Работа", "Submission")}</th>${multipleGroups ? checkingText("<th>Группа</th>", "<th>Group</th>") : ""}<th>${checkingText("Вар.", "Var.")}</th><th>${checkingText("ИИ / списывание", "AI / copying")}</th><th style="width:60px">${checkingText("Оценка", "Grade")}</th><th>${checkingText("Обоснование и замечания", "Explanation and comments")}</th></tr></thead>
      <tbody>${rows.map((r, i) => {
        const w = byId(r.id);
        return `<tr class="row in" data-id="${esc(w?.id ?? "")}" style="animation-delay:${Math.min(i, 25) * 22}ms">
          <td><input type="checkbox" class="cbx" data-rep-check="${esc(r.id)}" aria-label="${checkingText("Выбрать работу", "Select submission")}" ${isSelected(r.id)?"checked":""}></td>
          <td class="num muted">${r.n}</td>
          <td style="max-width:220px"><button type="button" class="item-title review-open lock-ok">${esc(reportName(r,w))}</button>${reviewBadges(w)}</td>
          ${multipleGroups ? `<td>${esc(r.group)}</td>` : ""}
          <td>${esc(r.variant)}</td>
          <td class="integrity-report-cell">${integrityBadges(r.id,!!w) || `<span class="muted small">${checkingText("Нет отметок", "No flags")}</span>`}${w?.outcome.review?.length ? `<div><span class="chip look" title="${esc(w.outcome.review.join("\n"))}">${w.outcome.manual_review ? checkingText("На ручную проверку", "Needs manual review") : checkingText("Проверено вручную", "Reviewed manually")}</span></div>` : ""}</td>
          <td>${gradeSvg(r.grade, w ? "r" + w.id : null, "sm")}</td>
          <td class="comment">${r.hallucinations ? `<div>${quoteBadge()}</div>` : ""}${esc(r.comment)}</td></tr>`;
      }).join("")}</tbody></table></div>`;
}
