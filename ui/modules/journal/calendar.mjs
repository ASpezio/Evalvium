// Календарь журнала. Ключи предмета и семестра передаются без преобразований.
/** @typedef {{group:string,code:string,kind:string,title?:string,subject?:string,semester?:string,kind_set?:string,unit?:string,note?:string,issued?:string,deadline?:string,auto?:boolean}} CalendarItem */
/** @typedef {{kind:string,title?:string,subject?:string,semester:string,unit:string,issued?:string,deadline?:string,note?:string}} Values */
/** @param {string} selector @param {HTMLElement} scope */
function $(selector,scope) {
  const node=scope.querySelector(selector);
  if (!(node instanceof HTMLElement)) throw Error("Нет элемента календаря: "+selector);
  return node;
}
/** @param {string} selector @param {HTMLElement} scope */
function $field(selector,scope) {
  const node=$(selector,scope);
  if (!(node instanceof HTMLInputElement || node instanceof HTMLSelectElement)) throw Error("Нет поля календаря: "+selector);
  return node;
}
/** @param {{
 * loadItems:()=>Promise<CalendarItem[]>, saveTopic:(data:{group?:string,groups?:string[],code:string,action:"set",by_scope?:boolean,topic:Values})=>Promise<unknown>,
 * groupNames:()=>string[], group:()=>string, filter:()=>{subject?:string,semester?:string}, subjects:()=>string[], codes:()=>string[],
 * oldTopic:(group:string,code:string)=>{kind_set?:string,semester_set?:string,unit?:string}, refresh:()=>Promise<void>, onClose:()=>Promise<void>,
 * JText:(ru:string,en:string)=>string, esc:(value:string)=>string, journalCode:(item:CalendarItem|null)=>string,
 * kindName:(kind:string)=>string, fmtDay:(s:string)=>string, plus:string, toast:(s:string,kind?:string)=>void
 * }} ctx */
export function createCalendar({loadItems,saveTopic,groupNames,group,filter,subjects,codes,oldTopic,refresh,onClose,JText,esc,journalCode,kindName,fmtDay,plus,toast}) {
  /** @param {Date} [start] */
  async function loadCalendar(start) {
    /** @type {CalendarItem[]} */
    let items = [];
    const load = async () => { items = await loadItems(); };
    await load();
    const groups = groupNames();
    const today = new Date();
    let cur = start || new Date(today.getFullYear(), today.getMonth(), 1);
    const m = document.createElement("div");
    m.className = "modal-veil";
    m.innerHTML = `<div class="modal cal-modal" role="dialog" aria-modal="true"><div class="modal-head"><h2>${JText("Календарь заданий", "Assignment calendar")}</h2>
        <div class="cal-nav"><button class="icon-btn" id="calPrev" title="${JText("Предыдущий месяц", "Previous month")}">‹</button><b id="calMonth"></b><button class="icon-btn" id="calNext" title="${JText("Следующий месяц", "Next month")}">›</button><button class="btn sm ghost" id="calToday">${JText("Сегодня", "Today")}</button></div></div>
      <div class="modal-body"><div class="cal-filter"><select class="select input sm" id="calGroup"><option value="">${JText("все группы", "all groups")}</option>${groups.map((x) => `<option ${x === group() ? "" : ""}>${esc(x)}</option>`).join("")}</select>
        <span class="small muted">${JText("Щёлкните по дню, чтобы выдать задание. Срок сдачи необязателен; если он есть, работы, сданные позже, получат ограничение по правилу «Сдано позже срока».", "Click a day to issue an assignment. The deadline is set separately.")}</span></div>
        <div class="cal-grid" id="calGrid"></div><div id="calList"></div></div>
      <div class="modal-foot"><button class="btn" id="calAdd">${plus}${JText("Выдать задание", "Issue assignment")}</button><span style="flex:1"></span><button class="btn ghost" id="calClose">${JText("Закрыть", "Close")}</button></div></div>`;
    document.body.appendChild(m);
    requestAnimationFrame(() => m.classList.add("on"));
    const close = async () => { m.classList.remove("on"); setTimeout(() => m.remove(), 250); await onClose(); };
    $("#calClose", m).onclick = close;
    /** @param {Date} d */
    const ymd = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const draw = () => {
      const gsel = $field("#calGroup", m).value;
      const its = items.filter((x) => !gsel || x.group === gsel);
      $("#calMonth", m).textContent = cur.toLocaleDateString(JText("ru-RU", "en-GB"), { month: "long", year: "numeric" });
      const first = new Date(cur.getFullYear(), cur.getMonth(), 1);
      const shift = (first.getDay() + 6) % 7;
      const days = new Date(cur.getFullYear(), cur.getMonth() + 1, 0).getDate();
      const cells = [];
      for (let i = 0; i < shift; i++) cells.push(`<div class="cal-d empty"></div>`);
      for (let d = 1; d <= days; d++) {
        const key = ymd(new Date(cur.getFullYear(), cur.getMonth(), d));
        const iss = its.filter((x) => x.issued === key), due = its.filter((x) => (x.deadline || "").slice(0, 10) === key);
        cells.push(`<button class="cal-d ${key === ymd(today) ? "today" : ""}" data-day="${key}"><span class="cal-n">${d}</span>
          ${iss.map((x) => `<span class="cal-it k-${esc(x.kind)}" data-ci="${items.indexOf(x)}" title="${esc(`${x.group}: ${journalCode(x)}${x.title ? " — " + x.title : ""} ${JText("(выдано)", "(issued)")}`)}">${esc(journalCode(x))}<i>${esc(x.group)}</i></span>`).join("")}
          ${due.map((x) => `<span class="cal-it due" data-ci="${items.indexOf(x)}" title="${esc(`${x.group}: ${journalCode(x)} ${JText("— срок сдачи", "— deadline")} ${(x.deadline || "").slice(11, 16)}`)}">⏰ ${esc(journalCode(x))}<i>${esc(x.group)}</i></span>`).join("")}</button>`);
      }
      $("#calGrid", m).innerHTML = [JText("пн", "Mon"), JText("вт", "Tue"), JText("ср", "Wed"), JText("чт", "Thu"), JText("пт", "Fri"), JText("сб", "Sat"), JText("вс", "Sun")].map((d) => `<div class="cal-h">${d}</div>`).join("") + cells.join("");
      const mon = ymd(first).slice(0, 7);
      const list = its.filter((x) => (x.issued || "").startsWith(mon) || (x.deadline || "").startsWith(mon)).sort((a, b) => (a.issued || a.deadline || "").localeCompare(b.issued || b.deadline || ""));
      $("#calList", m).innerHTML = list.length ? `<h3 class="sec">${JText("В этом месяце", "This month")} <span class="count">${list.length}</span></h3><div class="cal-rows">${list.map((x) => `<button class="cal-row" data-ci="${items.indexOf(x)}"><b>${esc(journalCode(x))}</b><span>${esc(x.group)}</span><span class="small muted">${esc(x.title || kindName(x.kind) || "")}${x.subject ? ` • ${esc(x.subject)}` : ""}</span><span class="small">${x.issued ? `${JText("выдано", "issued")} ${esc(fmtDay(x.issued))}` : ""}${x.deadline ? ` ${JText("• до", "· due")} ${esc(fmtDay(x.deadline))} ${esc((x.deadline || "").slice(11, 16))}` : ""}${x.auto ? JText(" • по первой оценке", " · from first grade") : ""}</span></button>`).join("")}</div>` : `<p class="small muted" style="margin-top:12px">${JText("В этом месяце заданий нет.", "No assignments this month.")}</p>`;
      m.querySelectorAll("[data-day]").forEach(b => b.addEventListener("click", e => {
        const item = e.target instanceof Element && e.target.closest("[data-ci]");
        if (item) edit(items[Number(item.getAttribute("data-ci"))]); else edit(null, b.getAttribute("data-day") || "");
      }));
      m.querySelectorAll(".cal-row").forEach(b => b.addEventListener("click", () => edit(items[Number(b.getAttribute("data-ci"))])));
    };
    /** @param {CalendarItem|null} it @param {string} [day] */
    const edit = (it, day = "") => {
      const labels = codes();
      const f = document.createElement("div");
      f.className = "modal-veil";
      f.innerHTML = `<div class="modal" role="dialog" aria-modal="true" style="width:min(560px,100%)"><div class="modal-head"><h2>${it ? `${esc(journalCode(it))} — ${esc(it.group)}` : JText("Выдать задание", "Issue assignment")}</h2></div>
        <div class="modal-body"><div class="grid2">
          ${it ? "" : `<div class="field" style="grid-column:1/-1"><span>${JText("Группы", "Groups")}</span><div class="cal-gs">${groups.map((x) => `<label class="idea"><input type="checkbox" class="cbx" value="${esc(x)}" ${x === ($field("#calGroup", m).value || group()) ? "checked" : ""}><span>${esc(x)}</span></label>`).join("") || `<span class="small muted">${JText("Групп пока нет — добавьте их в журнале.", "No groups yet. Add them in the gradebook.")}</span>`}</div></div>`}
          <label class="field"><span>${JText("Задание (шифр)", "Assignment code")}</span><input class="input" id="ceCode" list="ceCodes" value="${esc(journalCode(it))}" ${it ? "readonly" : ""} placeholder="ПР3"><datalist id="ceCodes">${labels.map((c) => `<option value="${esc(c)}">`).join("")}</datalist></label>
          <label class="field"><span>${JText("Вид", "Type")}</span><select class="select input" id="ceKind"><option value="">${JText("по названию", "from title")}</option><option value="work" ${it?.kind === "work" && !it.auto ? "selected" : ""}>${JText("работа", "assignment")}</option><option value="test" ${it?.kind === "test" ? "selected" : ""}>${JText("тест", "test")}</option><option value="exam" ${it?.kind === "exam" ? "selected" : ""}>${JText("итоговая (зачёт, экзамен)", "final assessment (pass/fail or exam)")}</option></select></label>
          <label class="field" style="grid-column:1/-1"><span>${JText("Название", "Name")}</span><input class="input" id="ceTitle" value="${esc(it?.title || "")}" placeholder="${JText("Практическая работа 3. Сетевые протоколы", "Practical assignment 3. Network protocols")}"></label>
          <label class="field"><span>${JText("Предмет", "Subject")}</span><input class="input" id="ceSubj" list="ceSubjs" value="${esc(it?.subject || filter().subject || "")}"><datalist id="ceSubjs">${subjects().map((x) => `<option value="${esc(x)}">`).join("")}</datalist></label>
          <label class="field"><span>${JText("Выдано", "Issued")}</span><input class="input" type="date" id="ceIssued" value="${esc(it?.issued || day)}"></label>
          <label class="field"><span>${JText("Срок сдачи (необязательно)", "Due date (optional)")}</span><input class="input" type="datetime-local" id="ceDeadline" value="${esc(it?.deadline || "")}"></label>
          <label class="field"><span>${JText("Заметка", "Note")}</span><input class="input" id="ceNote" value="${esc(it?.note || "")}"></label>
        </div></div>
        <div class="modal-foot">${it && !it.auto ? `<button class="btn ghost danger" id="ceDel">${JText("Убрать из календаря", "Remove from calendar")}</button>` : ""}<span style="flex:1"></span><button class="btn ghost" id="ceNo">${JText("Отмена", "Cancel")}</button><button class="btn primary" id="ceOk">${JText("Сохранить", "Save")}</button></div></div>`;
      document.body.appendChild(f);
      requestAnimationFrame(() => f.classList.add("on"));
      const done = () => { f.classList.remove("on"); setTimeout(() => f.remove(), 250); };
      $("#ceNo", f).onclick = done;
      $("#ceOk", f).onclick = async () => {
        const code = it?.code || $field("#ceCode", f).value.trim();
        const gs = it ? [it.group] : Array.from(f.querySelectorAll("input.cbx:checked")).filter(x => x instanceof HTMLInputElement).map(x => x.value);
        if (!code || !gs.length) { toast(code ? JText("Отметьте группу", "Select a group") : JText("Укажите задание", "Enter an assignment"), "err"); return; }
        const old = oldTopic(gs[0], code);
        try {
          await saveTopic({ groups: gs, code, action: "set", by_scope: !it, topic: { kind: $field("#ceKind", f).value || old.kind_set || "", title: $field("#ceTitle", f).value.trim(), subject: $field("#ceSubj", f).value.trim(), semester: it ? (it.semester || old.semester_set || "") : (filter().semester || ""), issued: $field("#ceIssued", f).value, deadline: $field("#ceDeadline", f).value, note: $field("#ceNote", f).value.trim(), unit: old.unit || "" } });
          await refresh(); await load(); done(); draw(); toast(JText("Сохранено", "Saved"));
        } catch (e) { toast(String(e), "err"); }
      };
      if (it && !it.auto) $("#ceDel", f).addEventListener("click", async () => {
        await saveTopic({ group: it.group, code: it.code, action: "set", topic: { kind: it.kind_set || "", title: it.title, subject: it.subject, semester: it.semester || "", unit: it.unit || "" } });
        await refresh(); await load(); done(); draw(); toast(JText("Даты убраны — оценки остались", "Dates removed; grades kept."));
      });
    };
    $("#calPrev", m).onclick = () => { cur = new Date(cur.getFullYear(), cur.getMonth() - 1, 1); draw(); };
    $("#calNext", m).onclick = () => { cur = new Date(cur.getFullYear(), cur.getMonth() + 1, 1); draw(); };
    $("#calToday", m).onclick = () => { cur = new Date(today.getFullYear(), today.getMonth(), 1); draw(); };
    $("#calGroup", m).onchange = draw;
    $("#calAdd", m).onclick = () => edit(null, ymd(today));
    draw();
  }
  return loadCalendar;
}
