// Кнопка доступна только для известного приложению документа; отображение ничего не запускает.
import {call} from "../ipc.mjs";

/** @typedef {(ru: string, en: string) => string} T */
/** @typedef {{path?:string, source_revision?:string, office_original_status?:string, work?:boolean, task?:boolean}} OfficeModel */
/** @param {string} path */
export function officeApp(path) {
  const ext = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase();
  if (ext === "doc" || ext === "docx") return "Word";
  if (ext === "xls" || ext === "xlsx") return "Excel";
  if (ext === "ppt" || ext === "pptx") return "PowerPoint";
  return "";
}

/** Дополнительные шаблоны и макроформаты можно показать, но не открывать этой командой.
 * @param {string} path */
export function officeLayout(path) {
  return officeApp(path) || (/\.(?:docm|dotx)$/i.test(path)?"Word":/\.(?:xlsm|xltx)$/i.test(path)?"Excel":/\.(?:pptm|potx|ppsx)$/i.test(path)?"PowerPoint":"");
}

/** @param {string} app @param {T} t */
export function approximateNote(app, t) {
  if (app === "Word") return t("Шрифты, таблицы и разбивка на страницы могут отличаться от Word.", "Fonts, tables and pagination may differ from Word.");
  if (app === "Excel") return t("Показаны сохранённые значения. Формулы не пересчитываются, оформление может отличаться от Excel.", "Shows saved values. Formulas are not recalculated and formatting may differ from Excel.");
  return t("Шрифты и положение объектов могут отличаться от PowerPoint. Анимация не воспроизводится.", "Fonts and object placement may differ from PowerPoint. Animations are not played.");
}

/** @param {HTMLElement} host @param {OfficeModel} model @param {string} path
 * @param {{ t:T, api:import("../ipc.mjs").Transport, askConfirm:(s:string,o:{title:string,ok:string})=>Promise<boolean>, current:()=>boolean, editing?:()=>boolean }} deps */
export function mountOfficeOriginal(host, model, path, {t, api, askConfirm, current, editing=()=>false}) {
  host.replaceChildren();
  const app = officeApp(path);
  if (!app) return;
  const btn = document.createElement("button"), note = document.createElement("span");
  btn.className = "btn sm"; btn.type = "button";
  btn.textContent = t("Открыть в ", "Open in ") + app;
  note.className = "small muted"; note.setAttribute("role","status");
  host.append(btn, note);
  const state = model.office_original_status;
  const usable = state === "available" && !!(model.work || model.task) && /^[a-f0-9]{64}$/i.test(model.source_revision || "");
  let reason = "";
  if (editing()) reason = t("Сначала завершите правку в Evalvium.", "Finish editing in Evalvium first.");
  else if (!usable) {
    if (state === "not_detected") reason = t("Не найдена настольная программа ", "Desktop application not detected: ") + app + ".";
    else if (state === "protected_profile") reason = t("Внешний просмотр отключён для защищённого профиля.", "External viewing is disabled for protected profiles.");
    else if (state === "not_registered") reason = t("Доступно для файлов текущей работы или задания.", "Available for files registered with this submission or assignment.");
    else if (state === "desktop_only") reason = t("Для открытия нужен Evalvium для Windows.", "Opening requires Evalvium for Windows.");
    else reason = t("Доступен встроенный просмотр.", "The built-in preview is available.");
  }
  btn.disabled = !!reason;
  note.textContent = reason;
  if (reason) {btn.title = reason; return;}
  btn.title = t("Открыть оригинал в отдельном защищённом окне ", "Open the original in a separate Protected View window in ") + app;
  const revision = /** @type {string} */(model.source_revision);
  const valid = () => btn.isConnected && current() && !editing();
  btn.onclick = async () => {
    if (btn.disabled || !valid()) return;
    btn.disabled = true;
    try {
      if (!await askConfirm(t("Будет открыт исходный файл в режиме защищённого просмотра. В нём могут быть видны имя автора и другие свойства. Не включайте редактирование или макросы для незнакомого файла.", "The original will open in Protected View. Its author and other properties may be visible. Do not enable editing or macros for an unfamiliar file."),{title:t("Открыть в ", "Open in ") + app + "?",ok:t("Открыть оригинал","Open original")}) || !valid()) return;
      note.textContent = t("Открываю…","Opening…");
      const response = await call(api,"office_open_original",{path,source_revision:revision,confirmed:true});
      if (valid()) note.textContent = response?.protected_view===true ? t("Открыто в защищённом просмотре.","Opened in Protected View.") : t("Office не подтвердил открытие. Проверьте его окно.","Office did not confirm opening. Check its window.");
    } catch {
      if (valid()) note.textContent = t("Не удалось подтвердить открытие в Office. Проверьте его окно; встроенный просмотр остаётся доступен.","Could not confirm opening in Office. Check its window; the built-in preview is still available.");
    } finally { if (valid()) btn.disabled = false; }
  };
}
