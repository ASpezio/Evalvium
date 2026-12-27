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

  function current(view) {
    const {wGroup, wStatus, wQuery, rGroup, rSet} = S.filters;
    const p = {view, group: "", set: "", q: "", status: "all", issue: "", tags: active[view].slice()};
    if (view === "works") return {...p, group: wGroup === "all" ? "" : wGroup, q: wQuery, status: wStatus};
    if (view === "report") return {...p, group: rGroup === "all" ? "" : rGroup, set: rSet || "", status: S.reportFilter};
    return {...p, group: S.checkGroup || "", set: S.checkSet || "", status: S.qf?.st || "all",
      q: S.qf?.q || "", issue: S.qf?.issue || ""};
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
      S.qf = {st: status, q};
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
  return {bind, matches, badges, editor, bindEditor, clearActive};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextReviewFilters(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
