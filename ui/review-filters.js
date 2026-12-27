"use strict";

// Выбор меток — только фильтр списка. Он не меняет задания, порядок очереди,
// оценки и состав выгрузки. Именованные наборы сохраняет ядро в сессии.
const ReviewFilters = (() => {
  const labels = () => ({ retake: uiTextReviewFilters("Пересдача", "Resubmission"), clarify: uiTextReviewFilters("Уточнить на паре", "Discuss in class"), manual: uiTextReviewFilters("На ручную проверку", "Manual review") });
  const keys = Object.keys(labels());
  const active = { works: [], check: [], report: [] };
  const blind = () => !!settings().blind_review || !!window.BlindReview?.active();
  const saved = view => blind() ? [] : (S.state.review_presets || []).filter(p => p.view === view);
  const matches = (view, w) => active[view].every(k => w?.review_tags?.includes(k) || (k === "manual" && w?.outcome?.manual_review));
  function badges(w) {
    const tags = keys.filter(k => w?.review_tags?.includes(k));
    return tags.length ? `<div class="rv-badges">${tags.map(k =>
      `<span class="chip rv-${k}">${labels()[k]}</span>`).join("")}</div>` : "";
  }

  const pills = (selection, action) => keys.map(k =>
    `<button type="button" class="rv-tag rv-${k} lock-ok" data-${action}="${k}" aria-pressed="${selection.includes(k)}">${labels()[k]}</button>`
  ).join("");
  function editor(w) {
    return `<div class="rv-editor" role="group" aria-label="${uiTextReviewFilters("Метки работы", "Submission tags")}">
      <b class="small">${uiTextReviewFilters("Метки", "Tags")}</b>${pills(w.review_tags || [], "mark-work")}
      <span class="small muted" role="status">${uiTextReviewFilters("Для себя. На оценку не влияют.", "For your own use. Tags do not affect the grade.")}</span></div>`;
  }
  function bindEditor(w) {
    const box = $("#drawerBody .rv-editor");
    $$("[data-mark-work]", box).forEach(button => button.onclick = async () => {
      if (box.hasAttribute("aria-busy")) return;
      const tag = button.dataset.markWork;
      box.setAttribute("aria-busy", "true");
      try {
        const {review_tags} = await api("set_work_tag", {id: w.id, tag, on: !w.review_tags?.includes(tag)});
        // Не запрашиваем всю сессию заново: запуск мог успеть продвинуться,
        // а в открытой карточке мог остаться несохранённый комментарий.
        for (const item of [w, works().find(x => x.id === w.id), S.state.works.find(x => x.id === w.id)]) {
          if (item) item.review_tags = review_tags;
        }
        $$("[data-mark-work]", box).forEach(b => b.setAttribute("aria-pressed", review_tags.includes(b.dataset.markWork)));
        $('[role="status"]', box).textContent = uiTextReviewFilters("Сохранено", "Saved");
        if (S.view === "check") renderQueue();
        else if (S.view === "works" || S.view === "report") rerender();
      } catch (e) { toast(String(e), "err"); }
      finally { box.removeAttribute("aria-busy"); }
    });
  }

  // Queue filters are a read-only projection of the current list. Use the
  // persisted outcome timestamp, never a submission/file modification time.
  const queueDefaults = {date:"all",from:"",to:"",search:"all",grade:"all",sort:"default"};
  const queueState = () => ({...queueDefaults,...S.qf?.advanced});
  const queueCount = (a=queueState()) => Number(a.date!=="all")+Number(a.search!=="all")+Number(a.grade!=="all")+Number(a.sort!=="default");
  const normalize = value => String(value??"").normalize("NFKC").toLowerCase().replace(/ё/g,"е").replace(/[\p{P}\p{Z}\s]+/gu," ").trim();
  const studentNames = w => (w.student_in_roster||blind()) ? (w.authors?.length?w.authors:[w.student]).filter(Boolean) : [];
  const fileNames = w => [w.name,...(w.sources||[])].map(v=>String(v??"").split(/[\\/]/).pop());
  const gradeValue = w => typeof w.outcome?.final_grade==="number"&&Number.isFinite(w.outcome.final_grade)?w.outcome.final_grade:null;
  const stamp = w => {
    const n=w.outcome?.checked_at;
    return Number.isSafeInteger(n)&&n>0&&Number.isFinite(new Date(n*1000).getTime())?n:null;
  };
  const pad = x => String(x).padStart(2,"0");
  const localDay = d => String(d.getFullYear()).padStart(4,"0")+"-"+pad(d.getMonth()+1)+"-"+pad(d.getDate());
  const localMinute = d => localDay(d)+"T"+pad(d.getHours())+":"+pad(d.getMinutes());
  const validMinute = s => !s||(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/u.test(s)&&Number.isFinite(Date.parse(s)));
  const queueInvalid = (a=queueState()) => a.date==="range"&&(!validMinute(a.from)||!validMinute(a.to)||!!(a.from&&a.to&&a.from>a.to));
  function queueMatches(w,query) {
    const a=queueState();
    if(queueInvalid(a))return false;
    const tokens=normalize(query).split(" ").filter(Boolean);
    if(tokens.length){
      const names=studentNames(w),files=fileNames(w);
      // A file name is not a student's identity. The dedicated name search
      // uses only actual mapped authors (or displayed anonymous aliases).
      const targets=a.search==="student"?names:a.search==="file"?files:[...names,...files,w.group];
      const fields=a.search==="all"?[normalize(targets.join(" "))]:targets.map(normalize);
      if(!fields.some(value=>tokens.every(token=>value.includes(token))))return false;
    }
    const grade=gradeValue(w);
    if(a.grade==="none"&&grade!==null||a.grade!=="all"&&a.grade!=="none"&&grade!==Number(a.grade))return false;
    const time=stamp(w);
    if(a.date==="none")return time===null;
    if(a.date==="all")return true;
    if(time===null)return false;
    const d=new Date(time*1000);
    if(a.date==="range"){
      // Compare local wall-clock minutes inclusively; both repeated minutes
      // across a DST transition match the same displayed local value.
      const value=localMinute(d);
      return (!a.from||value>=a.from)&&(!a.to||value<=a.to);
    }
    const day=localDay(d),now=new Date(),today=localDay(now);
    if(a.date==="today")return day===today;
    if(a.date==="last7"){now.setDate(now.getDate()-6);return day>=localDay(now)&&day<=today;}
    return false;
  }
  function queueSort(rows) {
    const sort=queueState().sort;
    if(sort==="default")return rows;
    const collator=new Intl.Collator(typeof PVI18n==="undefined"?"ru":PVI18n.locale(),{numeric:true,sensitivity:"base"});
    const student=w=>{const n=normalize(studentNames(w)[0]);return n||null;};
    const value=sort==="newest"||sort==="oldest"?stamp:sort.startsWith("grade-")?gradeValue:student;
    const descending=["newest","student-desc","grade-desc"].includes(sort);
    return rows.map((w,index)=>({w,index,key:value(w)})).sort((a,b)=>{
      // Unknown names/dates/grades always last, and ties keep queue order.
      if(a.key===null||b.key===null)return a.key===b.key?a.index-b.index:a.key===null?1:-1;
      const diff=typeof a.key==="number"?a.key-b.key:collator.compare(a.key,b.key);
      return (descending?-diff:diff)||a.index-b.index;
    }).map(x=>x.w);
  }
  function queueGrades(a=queueState()) {
    const t=uiTextReviewFilters;
    const values=["2","2.5","3","3.5","4","4.5","5",...works().map(gradeValue).filter(g=>g!==null).map(String)];
    if(a.grade!=="all"&&a.grade!=="none")values.push(a.grade);
    return [["all",t("Любая","Any")],["none",t("Без оценки","No grade")],...[...new Set(values)].sort((x,y)=>Number(x)-Number(y)).map(v=>[v,fmtG(Number(v))])];
  }
  function queueControls() {
    const a=queueState(),t=uiTextReviewFilters;
    const select=(name,label,options)=>`<label class="q-advanced-field"><span>${label}</span><select class="select input" data-q-advanced="${name}">${options.map(([v,l])=>`<option value="${v}" ${a[name]===v?"selected":""}>${l}</option>`).join("")}</select></label>`;
    return `<details class="q-advanced" id="qAdvanced" ${(S.qAdvancedOpen??queueCount(a)>0)?"open":""}>
      <summary><span>${t("Расширенные фильтры","Advanced filters")}</span><span class="chip" id="qAdvancedCount" ${queueCount(a)?"":"hidden"}>${queueCount(a)}</span></summary>
      <div class="q-advanced-grid">
        ${select("search",t("Искать по","Search in"),[["all",t("Всё (ФИО, файл, группа)","All (name, file, group)")],["student",t("Только ФИО","Student name only")],["file",t("Только имя файла","Filename only")]])}
        ${select("grade",t("Оценка","Grade"),queueGrades(a))}
        ${select("date",t("Дата проверки","Grading date"),[["all",t("Любая дата","Any date")],["today",t("Сегодня","Today")],["last7",t("Последние 7 дней","Last 7 days")],["none",t("Без даты проверки","No grading date")],["range",t("Период (от / до)","Date range (from / to)")]])}
        ${select("sort",t("Порядок","Sort by"),[["default",t("Обычный (по заданиям)","Default (by assignment)")],["newest",t("Дата: сначала новые","Date: newest first")],["oldest",t("Дата: сначала старые","Date: oldest first")],["student-asc",t("ФИО: А → Я","Name: A → Z")],["student-desc",t("ФИО: Я → А","Name: Z → A")],["grade-asc",t("Оценка: от низкой","Grade: low to high")],["grade-desc",t("Оценка: от высокой","Grade: high to low")]])}
        <div class="q-advanced-bounds" id="qAdvancedBounds" ${a.date==="range"?"":"hidden"}>
          <label class="q-advanced-field"><span>${t("Проверено от (включительно)","Graded from (inclusive)")}</span><input class="input" type="datetime-local" step="60" data-q-advanced="from" value="${esc(a.from)}"></label>
          <label class="q-advanced-field"><span>${t("Проверено до (включительно)","Graded until (inclusive)")}</span><input class="input" type="datetime-local" step="60" data-q-advanced="to" value="${esc(a.to)}"></label>
        </div>
      </div>
      <p class="small muted q-advanced-note" id="qAdvancedNote"></p>
      <p class="small q-advanced-error" role="status" id="qAdvancedError" hidden></p>
    </details><p class="small muted q-scope-note" id="qfScopeNote" role="status" aria-live="polite"></p>`;
  }
  function refreshQueueGrades() {
    const el=$('#qAdvanced [data-q-advanced="grade"]');
    if(!el)return;
    const a=queueState(),options=queueGrades(a);
    if(options.length===el.options.length&&options.every(([v],i)=>el.options[i].value===v))return;
    el.replaceChildren(...options.map(([v,label])=>new Option(label,v,v===a.grade,v===a.grade)));
  }
  function bindQueue() {
    const box=$("#qAdvanced");if(!box)return;
    const t=uiTextReviewFilters;
    const sync=()=>{
      const a=queueState(),n=queueCount(a),error=queueInvalid(a);
      const count=$("#qAdvancedCount",box);count.textContent=String(n);count.hidden=!n;
      $("#qAdvancedBounds",box).hidden=a.date!=="range";
      const message=$("#qAdvancedError",box);message.hidden=!error;message.textContent=error?t("Проверьте границы периода: начало не может быть позже конца.","Check the date range: the start cannot be after the end."):"";
      $$('[data-q-advanced="from"],[data-q-advanced="to"]',box).forEach(el=>el.setAttribute("aria-invalid",String(error)));
      const query=$("#qfQ");
      if(query){const label=a.search==="student"?t("Поиск только по ФИО","Search student names only"):a.search==="file"?t("Поиск только по имени файла","Search filenames only"):t("Поиск: фамилия или файл","Search by name or filename");query.placeholder=label;query.setAttribute("aria-label",label);}
      $("#qAdvancedNote",box).textContent=t("Дата берётся из результата проверки; время местное. У работ без даты и оценки они не подставляются из файла.","Date comes from the saved grading result, in local time. File timestamps never stand in for missing grading dates or grades.")+(a.sort==="default"?"":t(" Выбран общий порядок без разделения по заданиям."," Selected sort uses one list across assignments."));
    };
    box.ontoggle=()=>{if(box.isConnected)S.qAdvancedOpen=box.open;};
    $$("[data-q-advanced]",box).forEach(el=>el.onchange=()=>{
      S.qf.advanced={...queueState(),[el.dataset.qAdvanced]:el.value};
      sync();renderQueue();
    });
    sync();
  }

  function current(view) {
    const {wGroup, wStatus, wQuery, rGroup, rSet} = S.filters;
    const p = {view, group: "", set: "", q: "", status: "all", issue: "", tags: active[view].slice()};
    if (view === "works") return {...p, group: wGroup === "all" ? "" : wGroup, q: wQuery, status: wStatus};
    if (view === "report") return {...p, group: rGroup === "all" ? "" : rGroup, set: rSet || "", status: S.reportFilter};
    const advanced=queueState();
    return {...p, group: S.checkGroup || "", set: S.checkSet || "", status: S.qf?.st || "all",
      q: S.qf?.q || "", issue: S.qf?.issue || "", ...(queueCount(advanced)?{advanced}:{})};
  }

  async function apply(view, preset) {
    if (S.view !== view || (preset && blind())) return;
    const {group = "", set = "", q = "", issue = "", status = "all", tags = []} = preset || {};
    const members = works().filter(w => !group || w.group === group ||
      (view === "works" && group === "prog:" + w.program) || (view === "report" && w.program === group));
    if ((group && !members.length) || (set && !members.some(w => scopeMatches(w, set)))) {
      return toast(uiTextReviewFilters("Группы или задания из фильтра сейчас нет. Выбор оставлен без изменений.", "A group or assignment in this filter is unavailable. The selection was kept unchanged."), "err");
    }
    if (view === "works") {
      clearTimeout(S.wqT);
      Object.assign(S.filters, {wGroup: group || "all", wStatus: status, wQuery: q});
    } else if (view === "report") {
      if (group && groupsInWorks().includes(group) && group !== settings().group_name) {
        if (!await saveSettings({group_name: group}) || S.view !== view) return;
      }
      Object.assign(S.filters, {rGroup: group || "all", rSet: set});
      S.reportFilter = status;
    } else {
      S.checkGroup = group;
      S.checkSet = S.filters.rSet = set;
      S.qf = {st: status, q, ...(preset?.advanced?{advanced:{...preset.advanced}}:{})};
      S.qAdvancedOpen=queueCount()>0;
      S.qOpen = {};
      if (issue) {
        // Идентификаторы сессии меняются после перезапуска. Повторяем
        // проверку готовности по текущим работам, не загружаем прежние id.
        const scope = members.filter(w => scopeMatches(w, set));
        const pending = scope.filter(w => w.outcome.status !== "done");
        S.qf.issue = issue;
        S.qf.issueIds = new Set((pending.length ? pending : scope).filter(w => readinessIssues(w).includes(issue)).map(w => w.id));
      }
      renderRunBtn();
    }
    active[view] = tags.slice();
    paint(view);
  }

  function paint(view) {
    if (S.view !== view) return;
    if (view === "check") { renderQueueFilters(); renderQueue(); }
    else rerender();
  }
  async function edit(view, remove) {
    if (blind()) return;
    let action = "delete", preset = remove;
    if (remove) {
      if (!await askConfirm(`${uiTextReviewFilters("Удалить фильтр «", "Delete filter “")}${remove.name}${uiTextReviewFilters("»? Метки работ сохранятся.", "”? Submission tags will be kept.")}`, {ok: uiTextReviewFilters("Удалить", "Delete")})) return;
    } else {
      if(view==="check"&&queueInvalid())return toast(uiTextReviewFilters("Исправьте период перед сохранением фильтра.","Correct the date range before saving the filter."),"err");
      const draft = current(view);
      if (draft.set.startsWith("__batch:")) return toast(uiTextReviewFilters("Для сохранения фильтра выберите задание или семестр вместо временной партии.", "To save a filter, select an assignment or semester instead of a temporary batch."), "err");
      const name = (await askText(uiTextReviewFilters("Сохранить фильтр", "Save filter"), "", uiTextReviewFilters("Название, не более 64 символов", "Name, up to 64 characters")))?.trim();
      if (!name) return;
      action = saved(view).some(x => x.name === name) ? "replace" : "add";
      if (action === "replace" && !await askConfirm(`${uiTextReviewFilters("Обновить фильтр «", "Update filter “")}${name}»?`, {ok: uiTextReviewFilters("Обновить", "Update")})) return;
      preset = {...draft, name};
    }
    if (blind() || S.view !== view) return;
    try {
      const result = await api("review_preset", {action, preset});
      if (blind()) return;
      S.state.review_presets = result.review_presets;
      if (S.view === view) bind(view);
      toast(remove ? uiTextReviewFilters("Фильтр удалён", "Filter deleted") : uiTextReviewFilters("Фильтр сохранён", "Filter saved"));
    } catch (e) { toast(String(e), "err"); }
  }
  function bind(view) {
    const box = $("#view [data-rv-filters]");
    if (!box || S.view !== view) return;
    const presets = saved(view);
    box.innerHTML = `<div class="rv-row" role="group" aria-label="${uiTextReviewFilters("Отбор по всем выбранным меткам", "Match all selected tags")}">
      <span class="small muted">${uiTextReviewFilters("Метки", "Tags")}</span>${pills(active[view], "filter-tag")}
      ${blind() ? "" : `<button class="btn sm lock-ok" data-rv-save>${uiTextReviewFilters("Сохранить фильтр…", "Save filter…")}</button>`}
      <button class="btn sm ghost lock-ok" data-rv-reset>${uiTextReviewFilters("Сбросить фильтры", "Reset filters")}</button></div>
      ${presets.length ? `<div class="rv-row"><span class="small muted">${uiTextReviewFilters("Сохранённые", "Saved filters")}</span>${presets.map((p, i) =>
        `<span class="rv-preset"><button data-rv-apply="${i}" title="${esc(p.name)}">${esc(p.name)}</button><button data-rv-del="${i}" aria-label="${uiTextReviewFilters("Удалить фильтр «", "Delete filter “")}${esc(p.name)}»">×</button></span>`).join("")}</div>` : ""}
      ${active[view].length ? `<div class="small muted">${uiTextReviewFilters("Только работы со всеми выбранными метками.", "Only submissions with all selected tags.")}${view === "check" ? uiTextReviewFilters(" Метки не меняют состав запуска.", " Tags do not change which submissions will be graded.") : view === "report" ? uiTextReviewFilters(" На экспорт оценок и запись в журнал влияют только группа и задание.", " Only the group and assignment affect grade export and gradebook updates.") : ""}</div>` : ""}`;
    $$("[data-filter-tag]", box).forEach(b => b.onclick = () => {
      const tag = b.dataset.filterTag;
      active[view] = keys.filter(k => k === tag ? !active[view].includes(k) : active[view].includes(k));
      paint(view);
    });
    $("[data-rv-reset]", box).onclick = () => apply(view);
    $("[data-rv-save]", box)?.addEventListener("click", () => edit(view));
    $$("[data-rv-apply]", box).forEach(b => b.onclick = () => apply(view, presets[+b.dataset.rvApply]));
    $$("[data-rv-del]", box).forEach(b => b.onclick = () => edit(view, presets[+b.dataset.rvDel]));
  }
  function clearActive() {
    for (const view of Object.keys(active)) active[view] = [];
  }
  return {bind, matches, badges, editor, bindEditor, clearActive, queueState, queueControls, bindQueue, queueMatches, queueSort, refreshQueueGrades};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextReviewFilters(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
