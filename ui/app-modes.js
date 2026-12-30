"use strict";

// Один профиль данных для всех модулей. «Проверка» использует общие списки
// студентов и варианты, но не показывает и не заполняет журнал оценок.
const AppModules = (() => {
  const options = () => ({
    /* @edition full */
    full: [uiTextAppModes("Полная версия", "Full edition"), uiTextAppModes("Проверка работ и журнал группы. Оценки из ведомости можно перенести в журнал.", "Grade submissions and keep a group gradebook. Transfer results from the grade sheet to the gradebook.")],
    /* @end */
    /* @edition journal */
    journal: [uiTextAppModes("Только журнал", "Gradebook only"), uiTextAppModes("Группы, оценки, посещаемость, аттестация и выгрузка. Подключать нейросеть не нужно.", "Groups, grades, attendance, assessment and export. No AI model needed.")],
    /* @end */
    /* @edition checking */
    checking: [uiTextAppModes("Только проверка", "Grading only"), uiTextAppModes("Задания, списки студентов, проверка и ведомость. Оценки выгружаются в файл без записи в журнал.", "Assignments, class lists, grading and grade sheets. Export grades to a file without updating the gradebook.")]
    /* @end */
  });
  // Подставляется перед встраиванием ресурсов. Выбор из профиля существует только в полном комплекте.
  const fixed = /* @fixed */ "";
  const current = () => fixed || settings().app_mode || "full";
  const checking = () => current() !== "journal";
  const journal = () => current() !== "checking";
  const full = () => current() === "full";
  const allowed = view => Object.hasOwn(VIEWS,view) && (view !== "mcplog" || settings().ui?.detail_level !== "basic") && (view === "journal" ? journal() : checking());
  function home() {
    if (!checking()) return "journal";
    /* @edition checking */
    const st = S.state;
    if (!st.tasks.length && !st.works.some(w => w.free_check)) return "tasks";
    return !st.works.length ? "works" : !activeProvider()?.model && settings().ui?.detail_level !== "basic" ? "model" : "check";
    /* @end */
  }
  function rail() {
    const mode = current();
    const language = typeof PVI18n === "undefined" ? "ru" : PVI18n.getLanguage();
    const level = settings().ui?.detail_level === "basic" ? "basic" : "professional";
    if (document.body.dataset.appMode === mode && document.body.dataset.railLanguage === language && document.body.dataset.railLevel === level) return;
    document.body.dataset.railLevel = level;
    document.body.dataset.railLanguage = language;
    document.body.dataset.appMode = mode;
    let number = 0;
    for (const step of $$("#steps .step")) {
      step.hidden = !allowed(step.dataset.view) || (level === "basic" && step.dataset.view === "model");
      if (!step.hidden) $(".step-n", step).textContent = ++number;
    }
    $("#steps").setAttribute("aria-label", checking() ? uiTextAppModes("Шаги", "Steps") : uiTextAppModes("Журнал", "Gradebook"));
    /* @edition checking */
    $("#modelPill").hidden = $(".rail .ai-note").hidden = !checking();
    /* @end */
    $("#brandSub").textContent = full() ? uiTextAppModes("проверка студенческих работ", "student work assessment") : options()[mode][0];
    moveRibbon();
  }
  function section() {
    if (fixed) return `<div class="set-sec" data-professional-only id="sModules"><h3>${uiTextAppModes("Модули", "Modules")}</h3>
      <b>${options()[fixed][0]}</b><p class="small">${options()[fixed][1]}</p>
      <p class="small muted">${uiTextAppModes("Для переключения модулей установите полную версию приложения.", "Install the full edition to switch between modules.")}</p>
    </div>`;
    /* @edition full */
    return `<div class="set-sec" data-professional-only id="sModules"><h3>${uiTextAppModes("Модули", "Modules")}</h3>
      <label class="field"><span>${uiTextAppModes("Режим работы", "App mode")}</span>
      <select class="select input" id="sMode">${Object.entries(options()).map(([id, [name]]) =>
        `<option value="${id}" ${current() === id ? "selected" : ""}>${name}</option>`).join("")}</select></label>
      <p class="small" id="sModeHint" aria-live="polite"></p>
      <p class="small muted">${uiTextAppModes("Смена режима не удаляет данные и настройки. Вернуться можно здесь же, без переустановки.", "Switching modes keeps your data and settings. Switch back here without reinstalling.")}</p>
      <button class="btn primary" id="sModeApply" disabled>${uiTextAppModes("Применить", "Apply")}</button>
    </div>`;
    /* @end */
  }
  function bind() {
    /* @edition full */
    const select = $("#sMode"), button = $("#sModeApply"), hint = $("#sModeHint");
    const update = () => {
      button.disabled = select.value === current();
      hint.textContent = options()[select.value][1];
    };
    select.onchange = update;
    PVI18n.watch(hint,update);
    update();
    button.onclick = async () => {
      if (select.value === current()) return;
      if (subjectInstalling) return toast(uiTextAppModes("Дождитесь установки предметных модулей.", "Wait for the subject modules to finish installing."), "err");
      select.disabled = button.disabled = true;
      try {
        const mode = select.value;
        S.state.settings = await api("set_app_mode", {app_mode:mode});
        closeDrawer();
        $("#drawerBody").replaceChildren();
        $("#dropVeil").classList.remove("on");
        S.journal = S.repGroups = null;
        S.reminders = [];
        updateRail();
        go(allowed(S.view) ? S.view : home());
        if (checking()) extractPdfs();
        toast(`${uiTextAppModes("Режим:", "Mode:")} ${options()[mode][0]}`);
      } catch (e) {
        select.disabled = false;
        update();
        toast(String(e), "err");
      }
    };
    /* @end */
  }
  /* @edition checking */
  async function roster() {
    if (BlindReview.active()) return toast(uiTextAppModes("Сначала верните ФИО в разделе «Работы студентов».", "First restore names under Student submissions."));
    try {
      const groups = groupsList().map(g => g.name).filter(Boolean);
      const group = groups.length ? await askChoice(uiTextAppModes("Список студентов и варианты", "Students and variants"),
        [["new", uiTextAppModes("Новая группа", "New group")], ...groups.map((name,i) => [String(i), name])]) : "new";
      if (!group) return;
      await loadJournal();
      editRoster(group === "new" ? "" : groups[Number(group)]);
    } catch (e) { toast(String(e), "err"); }
  }
  /* @end */
  return { checking, journal, full, allowed, home, rail, section, bind,
    /* @edition checking */
    roster,
    /* @end */
  };
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextAppModes(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
