/* Слепая проверка — только представление. Ни карта имён, ни псевдонимы
 * не подменяют данные в ядре. Обезличивание запросов модели настраивается отдельно. */
"use strict";

window.BlindReview = (() => {
  const people = new Map(), aliases = new Map(), personal = new Map();
  const comments = new WeakMap();
  let snapshot, rows, revealed = new Map();
  const active = () => settings().blind_review === true;
  const clean = s => String(s || "").trim().toLowerCase().replace(/ё/g, "е").replace(/\s+/gu," ");
  const ext = name => String(name || "").match(/\.[a-z0-9]{1,6}$/i)?.[0] || "";
  const generic = /^(?:студент|практическая|практическаяработа|работа|отчет|документ|задание|вариант|семестр|часть|решение|неизвестно|определен|файл|база|данных|группа|excel|word|access|docx|xlsx|pdf|accdb|txt)$/;
  const token = /\p{L}{3,}/gu;
  const shortFile = (name, i) => uiTextBlindReview("Файл ", "File ") + (i + 1) + ext(name);

  function number(w, author) {
    const name = clean(author);
    // Не объединять всех неопознанных в одного студента.
    const key = name && name !== "не определен" && !generic.test(name)
      ? JSON.stringify([w.group, name]) : "work:" + w.id;
    if (!people.has(key)) people.set(key, uiTextBlindReview("Студент ", "Student ") + String(people.size + 1).padStart(2, "0"));
    const alias = people.get(key);
    for (const word of name.match(token) || []) {
      if (generic.test(word)) continue;
      personal.set(word, personal.has(word) && personal.get(word) !== alias ? uiTextBlindReview("[имя]", "[name]") : alias);
    }
    return alias;
  }

  function index() {
    const input = S.state?.works || [];
    if (snapshot === input) return;
    snapshot = input;
    rows = null;
    aliases.clear();
    personal.clear();
    if (!input.length) people.clear();
    // Нумерация по списку всей проверки, а не по отфильтрованным строкам.
    for (const w of input) {
      const authors = w.authors?.length ? w.authors : [w.student];
      const names = authors.map(name => number(w, name));
      aliases.set(w.id, names);
    }
  }

  function label(id) {
    if (!active()) return "";
    index();
    return aliases.get(id)?.join(uiTextBlindReview(" и ", " and ")) || uiTextBlindReview("Студент", "Student");
  }

  function redact(text) {
    if (!active() || typeof text !== "string" || !text) return text;
    index();
    return text.replace(token, word => personal.get(clean(word)) || word)
      .replace(/((?:Студент|Student) \d+)(?:[ \t]+\1(?!\d))+/g,"$1");
  }

  // Данные для вывода. Не прогонять через эту функцию пути, ключи для API,
  // имена групп или идентификаторы заданий.
  function mask(value) {
    if (typeof value === "string") return redact(value);
    if (Array.isArray(value)) return value.map(mask);
    if (!value || typeof value !== "object") return value;
    return Object.fromEntries(Object.entries(value).map(([k, v]) =>
      [k, /^(id|work_id|path|src|status|phase|type|kind|fingerprint|version)$/.test(k) ? v : mask(v)]));
  }

  function work(raw) {
    if (!active() || !raw) return raw;
    const student = label(raw.id);
    const w = { ...raw, student, authors: aliases.get(raw.id) || [student],
      name: raw.student_in_roster ? shortFile(raw.name, 0) : student + ext(raw.name), sources: (raw.sources || []).map((s, i) => shortFile(s, i+1)),
      archive_hits: (raw.archive_hits || []).map((x, i) => ({...x, who:uiTextBlindReview("Архивная работа ", "Archived submission ") + (i+1)})),
      file_meta: [], links: [], page_list: [],
      team_twin: (raw.team_twin || []).map(() => uiTextBlindReview("работа напарника", "partner’s submission")) };
    for (const key of ["notes","hidden","text","outcome","scan","variant_notes","excel_findings","excel_ok","free_note"]) {
      if (raw[key] != null) w[key] = mask(raw[key]);
    }
    w.masked_note = raw.free_note !== w.free_note;
    if (raw.plag) w.plag = raw.plag.map(x => ({...x, name: label(x.id)}));
    comments.set(w, raw.outcome?.override_comment || "");
    return w;
  }

  // Держим эти же объекты между снимками: события прогресса меняют их на месте.
  function list() {
    if (!active()) return S.state?.works || [];
    index();
    return rows ||= snapshot.map(work);
  }

  function present(method, result, payload) {
    if (!active() || !result) return result;
    if (method === "work") return work(result);
    if (method === "report_preview") {
      const assignments = new Map(list().map(w => [w.id, w.assignment]));
      return {...result, rows:result.rows.map(r => ({...r,
        file:[label(r.id), assignments.get(r.id)].filter(Boolean).join(" · "),
        comment:redact(r.comment), violation:redact(r.violation)}))};
    }
    if (method === "compare_works") {
      const column = (x, id) => ({...x, student:label(id), name:uiTextBlindReview("Работа", "Submission"), segments:mask(x.segments)});
      return {...result, a:column(result.a,payload.a), b:column(result.b,payload.b)};
    }
    return result;
  }

  async function toggle(on) {
    if (S.run.running) return toast(uiTextBlindReview("Дождитесь окончания проверки.", "Wait for grading to finish."), "err");
    const previous = !on ? new Map(list().map(w => [w.id, w.student])) : new Map();
    if (!await saveSettings({blind_review:on})) { go(S.view); return; }
    snapshot = rows = null;
    people.clear(); personal.clear(); aliases.clear();
    revealed = previous;
    S.filters.wQuery = "";
    if (S.qf) S.qf.q = "";
    closeDrawer();
    $("#drawerBody").replaceChildren();
    try { await refresh(); } catch (e) { toast(String(e), "err"); }
    go(S.view);
    if (!on) toast(AppModules.journal() ? uiTextBlindReview("Имена возвращены. Сверьте ведомость перед записью в журнал.", "Names restored. Check the grade sheet before updating the gradebook.") : uiTextBlindReview("Имена возвращены. Сверьте ведомость перед выгрузкой.", "Names restored. Check the grade sheet before exporting."));
  }

  function controls() {
    return `<div class="br-controls">
      <label class="switch"><input id="blindReview" type="checkbox" ${active()?"checked":""}><span class="track"></span>
        <span class="lbl"><b>${uiTextBlindReview("Без имён", "Anonymous mode")}</b><small>${active()
          ? uiTextBlindReview("Вместо ФИО показаны номера. Верните ФИО в ведомости и сверьте оценки.", "Numbers replace names. Restore names in the grade sheet before checking grades.")
          : uiTextBlindReview("Скрыть ФИО и названия файлов в списке, очереди, разборе и ведомости.", "Hide names and file names in the list, queue, review and grade sheet.")}
        ${uiTextBlindReview("Только для экрана: текст самой работы может выдать автора. Данные для модели не меняются.", "This affects the screen only. The submission itself may identify the author. The data sent to the model does not change.")}</small></span></label>
      <button class="btn sm" id="freeRubricEdit">${uiTextBlindReview("Критерии «Без задания» ·", "No-assignment rubric ·")} ${esc(FreeRubric.title())}</button>
    </div>`;
  }

  function withhold(el) {
    el.hidden = true;
    el.disabled = true;
    el.classList.add("br-private");
  }

  function protectPaths(root) {
    if (!active()) return;
    // Оставить путь в обработчике, а не в подписи, подсказке или атрибутах DOM.
    for (const link of $$("[data-view-doc]",root)) {
      const path = link.dataset.viewDoc;
      link.removeAttribute("data-view-doc");
      link.onclick = e => { e.preventDefault(); openDocView(path); };
    }
  }

  function bind(v) {
    protectPaths(v);
    $("#blindReview",v).onchange = e => { e.target.disabled = true; toggle(e.target.checked); };
    $("#freeRubricEdit",v).onclick = FreeRubric.open;
  }

  function guard(v, title) {
    if (!active()) return false;
    v.innerHTML = `<h1 class="page-title">${esc(title)}</h1><p>${uiTextBlindReview("Здесь видны настоящие имена. Чтобы продолжить, выйдите из режима «Без имён».", "Real names are visible here. Leave anonymous mode to continue.")}</p>
      <button class="btn" id="blindShowNames">${uiTextBlindReview("Вернуть ФИО", "Restore names")}</button>`;
    $("#blindShowNames",v).onclick = () => toggle(false);
    return true;
  }

  function report(v) {
    if (!active()) return;
    const button = $("#toJournal, #reportGrades",v);
    for (const b of $$(".head-actions button",v)) if (b !== button) withhold(b);
    button.textContent = uiTextBlindReview("Вернуть ФИО и сверить", "Restore names and review");
    button.title = uiTextBlindReview("Отключить режим «Без имён». Выгрузка не начнётся.", "Turn off anonymous mode. This will not start the export.");
    button.onclick = () => toggle(false);
    $(".page-lead",v).textContent = uiTextBlindReview("Без имён. Перед выгрузкой и подготовкой отзывов сначала верните ФИО.", "Anonymous mode. Restore names before exporting or preparing feedback.");
  }

  function reportName(r,w) {
    const alias = !active() && revealed.get(r.id);
    if (!alias || !w) return r.file;
    return [alias, w.student && !r.file.includes(w.student) ? w.student : "", r.file].filter(Boolean).join(" · ");
  }

  function drawer(w) {
    if (!active()) return;
    const body = $("#drawerBody");
    protectPaths(body);
    for (const el of $$("[data-open-path]",body)) el.remove();
    for (const el of $$("#openFile,#fbOpen,#showPrompt,#oralGen,#oralCopy,#oralWord",body)) withhold(el);
    const comment = $("#ovrComment");
    if (comment && comments.get(w) !== comment.value) {
      comment.readOnly = true;
      comment.title = uiTextBlindReview("Верните имена, чтобы изменить исходный комментарий.", "Restore names to edit the original comment.");
    }
  }

  return {active, label, list, work, redact, present, controls, bind, report, guard, reportName, drawer, withhold,
    comment: (w, el) => el.readOnly && comments.has(w) ? comments.get(w) : el.value};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextBlindReview(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
