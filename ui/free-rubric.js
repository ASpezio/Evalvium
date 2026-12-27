/* Справочник и проверка допустимых настроек живут в ядре. Здесь меняются
 * только веса и пороги следующей проверки, а не уже сохранённые результаты. */
"use strict";

window.FreeRubric = (() => {
  // Only for the built-in catalog returned by free_templates. Never apply this map to
  // a saved submission, instructor-authored criterion, imported text or model output.
  const builtinLabels = new Map([
    ["Содержание","Content"],
    ["Понятна цель; факты верны; термины употреблены точно; нет противоречий.","The goal is clear; facts are correct; terms are precise; there are no contradictions."],
    ["Обоснование","Reasoning"],
    ["Метод подходит; ход решения прослеживается; рассуждения или расчёты верны; вывод следует из результатов.","The method is appropriate; the solution is traceable; reasoning or calculations are correct; the conclusion follows from the results."],
    ["Полнота","Completeness"],
    ["Есть исходные данные; раскрыты существенные этапы; приведён результат; дан ответ на поставленный вопрос.","Inputs are given; key steps are explained; a result is shown; the question is answered."],
    ["Оформление","Presentation"],
    ["Структура понятна; текст читаем; иллюстрации и таблицы понятны; обозначения единообразны.","The structure is clear; text is legible; illustrations and tables are understandable; notation is consistent."],
    ["Формулы","Formulas"],
    ["Вычисления не подменены числами; функции выбраны верно; ссылки и диапазоны корректны; при копировании формулы сохраняют смысл.","Calculations have not been replaced by numbers; functions are appropriate; references and ranges are valid; copied formulas retain their meaning."],
    ["Результаты","Results"],
    ["Расчёты верны; итоги согласуются с исходными данными; отсутствуют ошибки вычислений; округление уместно.","Calculations are correct; totals agree with the inputs; there are no calculation errors; rounding is appropriate."],
    ["Данные","Data"],
    ["Исходные значения полны; типы данных подходят; таблица имеет ясную структуру; нет случайных дублей.","Source values are complete; types are appropriate; the table has a clear structure; there are no accidental duplicates."],
    ["Читаемость","Readability"],
    ["Есть заголовки; понятны единицы; форматы значений уместны; итог отличим от исходных данных.","Headings are present; units are clear; value formats are appropriate; results are distinguishable from inputs."],
    ["Структура базы","Database structure"],
    ["Сущности выделены верно; поля относятся к сущности; типы полей подходят; нет лишнего дублирования данных.","Entities are correctly identified; fields belong to the relevant entity; field types are appropriate; data is not needlessly duplicated."],
    ["Связи и ключи","Relationships and keys"],
    ["Записи идентифицируемы; внешние ключи согласованы; кратность связей обоснована; целостность данных соблюдена.","Records can be identified; foreign keys are consistent; relationship cardinality is justified; data integrity is maintained."],
    ["Работа с данными","Working with data"],
    ["Данные достаточны; выборки по смыслу верны; результаты согласованы; назначение имеющихся объектов понятно.","Data is sufficient; queries select the intended records; results are consistent; the purpose of existing objects is clear."],
    ["Оформление базы","Database presentation"],
    ["Названия объектов понятны; поля подписаны; обозначения единообразны; результаты читаемы.","Object names are clear; fields are labeled; notation is consistent; results are legible."],
    ["Отчёт","Report"],
  ]);
  const builtin = text => typeof text === "string" && builtinLabels.has(text)
    ? uiTextFreeRubric(text,builtinLabels.get(text)) : text;
  const displayCatalog = rows => (rows||[]).map(t=>({...t,title:builtin(t.title),
    items:(t.items||[]).map(c=>({...c,name:builtin(c.name),desc:builtin(c.desc)}))}));
  const title = () => {
    const mode = settings().free_rubric?.mode;
    return mode === "auto" ? uiTextFreeRubric("по файлу", "by file") : builtin(S.state?.free_templates?.find(t => t.kind === mode)?.title) || uiTextFreeRubric("без весов", "unweighted");
  };
  const n = (value, label, attrs) => `<input type="number" min="1" max="100" step="1" class="input sm" required
    aria-label="${esc(label)}" ${attrs} value="${esc(value)}">`;

  function open() {
    const templates = displayCatalog(S.state.free_templates);
    if (!templates.length) return toast(uiTextFreeRubric("Шаблоны недоступны. Обновите приложение.", "Templates are unavailable. Update the app."), "err");
    const cfg = JSON.parse(JSON.stringify(settings().free_rubric));
    const md = simpleModal(uiTextFreeRubric("Критерии «Без задания»", "No-assignment rubric"), `
      <label class="field"><span>${uiTextFreeRubric("Для следующих свободных проверок", "For future free grading")}</span>
      <select class="select input" id="frMode">
        <option value="off">${uiTextFreeRubric("Без весов · общая оценка", "Unweighted · overall grade")}</option>
        <option value="auto">${uiTextFreeRubric("По типу файла", "By file type")}</option>
        ${templates.map(t=>`<option value="${esc(t.kind)}">${uiTextFreeRubric("Всегда:", "Always:")} ${esc(t.title)}</option>`).join("")}
      </select></label>
      <p class="small muted" id="frInfo"></p>
      <div id="frEditors"></div>
      <p class="small" role="status" id="frValidation"></p>
      <p class="small muted">${uiTextFreeRubric("В каждом критерии 4 признака. За один недостаток снимается ¼ веса, повтор не штрафуется дважды. При неполном ответе рубрика не определяет оценку: проверьте предложение модели. Оценки прошлых проверок не пересчитываются.", "Each criterion has four indicators. One issue deducts ¼ of its weight; repeats are not penalized twice. An incomplete response cannot determine the grade: check the model’s suggestion. Previous grades are not recalculated.")}</p>`,
      {width:750,foot:`<button class="btn ghost" id="frReset">${uiTextFreeRubric("Вернуть стандартные веса и пороги", "Restore default weights and thresholds")}</button><button class="btn primary" id="frSave">${uiTextFreeRubric("Сохранить", "Save")}</button>`});
    const $m = s => $(s,md.el), mode = $m("#frMode"), save = $m("#frSave"), editors = $m("#frEditors");
    mode.value = cfg.mode;
    const visible = () => templates.filter(t=>mode.value === "auto" || mode.value === t.kind);
    const validate = () => {
      const issues = [];
      for (const t of visible()) {
        const panel = $(`[data-fr-panel="${t.kind}"]`,editors);
        const weights = $$("[data-fr-weight]",panel).map(el=>el.valueAsNumber);
        const total = weights.reduce((sum,w)=>sum+w,0);
        $("[data-fr-total]",panel).textContent = Number.isFinite(total) ? total + " / 100 %" : "— / 100 %";
        $$("[data-fr-cost]",panel).forEach((el,i)=>el.textContent = Number.isFinite(weights[i]) ? "−" + fmtG(weights[i]/4) : "—");
        const scale = Object.fromEntries($$("[data-fr-scale]",panel).map(el=>[el.dataset.frScale, el.valueAsNumber]));
        const valid = value => Number.isInteger(value) && value>=1 && value<=100;
        if (!weights.every(valid) || total !== 100) issues.push(t.title+uiTextFreeRubric(": задайте положительные целые веса с суммой 100 %.", ": enter positive integer weights totaling 100%."));
        else if (!Object.values(scale).every(valid) || scale[3]>=scale[4] || scale[4]>=scale[5]) issues.push(t.title+uiTextFreeRubric(": пороги для «3», «4» и «5» должны возрастать от 1 до 100 %.", ": thresholds for grades 3, 4 and 5 must increase from 1 to 100%."));
        else cfg[t.kind] = {weights, scale};
      }
      $m("#frValidation").textContent = issues.join(" ");
      save.disabled = !!issues.length;
      return !issues.length;
    };
    const draw = () => {
      $m("#frInfo").textContent = mode.value === "auto"
        ? uiTextFreeRubric("Для Excel и баз Access подбирается свой шаблон. В комплекте используется первый файл Excel или Access, начиная с основного. Для остальных работ применяется «Отчёт».", "Excel and Access files use their own templates. In a set, the first Excel or Access file is used, starting with the main file. Other submissions use Report.")
        : mode.value === "off" ? uiTextFreeRubric("Выберите шаблон или автоматический подбор, чтобы оценивать по баллам.", "Choose a template or automatic selection to grade by points.") : uiTextFreeRubric("Один шаблон для любых файлов без привязки к заданию.", "Use one template for all files without an assignment.");
      editors.innerHTML = visible().map(t => {
        const spec = cfg[t.kind];
        return `<section data-fr-panel="${t.kind}" class="fr-panel">
          <h3 class="sec">${esc(t.title)} <span class="count" data-fr-total></span></h3>
          <div class="fr-row small muted"><span>${uiTextFreeRubric("Критерий", "Criterion")}</span><span>${uiTextFreeRubric("Вес, %", "Weight, %")}</span><span>${uiTextFreeRubric("За ошибку", "Per issue")}</span></div>
          ${t.items.map((row,i)=>`<div class="fr-row">
            <div><strong>${esc(row.name)}</strong><small class="muted">${esc(row.desc)}</small></div>
            ${n(spec.weights[i],t.title+" · "+row.name+uiTextFreeRubric(" · вес", " · weight"),'data-fr-weight="'+i+'"')}<span data-fr-cost></span>
          </div>`).join("")}
          <div class="fr-scale"><b>${uiTextFreeRubric("Пороги, %", "Thresholds, %")}</b>${[3,4,5].map(g=>`<label>«${g}${uiTextFreeRubric("» от", "” from")} ${n(spec.scale[g],t.title+uiTextFreeRubric(" · порог ", " · threshold ")+g,'data-fr-scale="'+g+'"')}</label>`).join("")}</div>
          <small class="muted">${uiTextFreeRubric("Ниже порога «3» ставится «2».", "Below the threshold for 3, the grade is 2.")}${settings().half_grades!==false ? uiTextFreeRubric(" С середины интервалов между порогами добавляется полбалла.", " Half a point is added at the midpoint between thresholds.") : ""}</small>
        </section>`;
      }).join("");
      $m("#frReset").disabled = mode.value === "off";
      validate();
    };
    mode.onchange = draw;
    editors.oninput = validate;
    $m("#frReset").onclick = () => {
      for (const t of visible()) cfg[t.kind] = {weights:t.items.map(c=>c.max), scale:{...t.scale}};
      draw();
    };
    save.onclick = async () => {
      if (!validate()) return;
      save.disabled = true;
      cfg.mode = mode.value;
      if (!await saveSettings({free_rubric:cfg})) { save.disabled = false; return; }
      md.close();
      try { await refresh(); go(S.view); toast(uiTextFreeRubric("Критерии сохранены для следующих проверок", "Criteria saved for future grading")); }
      catch (err) { toast(String(err),"err"); }
    };
    draw();
  }

  function result(llm, w) {
    const t = llm.free_rubric;
    if (!t?.scale || !Array.isArray(t.items)) return "";
    const scale = [3,4,5].map(g=>"«"+g+uiTextFreeRubric("» от ", "” from ")+t.scale[g]+" %").join(", ");
    const changed = w.free_rubric?.version !== t.version;
    return `<div class="small muted">${uiTextFreeRubric("Шаблон «", "Template “")}${esc(t.title)}${uiTextFreeRubric("» · версия", "” · version")} ${esc(t.version)} · ${esc(scale)}.
      ${changed?uiTextFreeRubric("Сейчас выбран другой шаблон или изменены веса. Показаны правила на момент проверки.", "The current template or weights differ. Showing the rules used when this submission was graded."):""}
      <details class="fr-rules"><summary>${uiTextFreeRubric("За что снимаются баллы", "Reasons for deductions")}</summary>${t.items.map(c=>`<p><b>${esc(c.name)} · −${fmtG(c.max/4)}</b> ${uiTextFreeRubric("за один недостаток.", "per issue.")} ${esc(c.desc)}</p>`).join("")}</details></div>`;
  }
  return {open, title, result};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextFreeRubric(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
