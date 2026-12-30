// Это плотность представления, а не права и не режим работы ядра.
// Не меняем значения скрытых полей или уже сохранённые результаты.
/** @param {{ui?: {detail_level?:unknown}}} settings */
export const levelOf = settings => settings.ui?.detail_level === "basic" ? "basic" : "professional";

/** @param {HTMLElement} root @param {{ui?: {detail_level?:unknown}}} settings */
export function apply(root, settings) {
  const level = levelOf(settings);
  if (root.dataset.interfaceLevel !== level) {
    root.dataset.interfaceLevel = level;
  }
}

/** @param {(ru:string,en:string)=>string} t @param {{ui?: {detail_level?:unknown}}} settings */
export function control(t, settings) {
  const basic = levelOf(settings) === "basic";
  return `<section class="set-sec"><label class="field"><b id="sInterfaceLabel">${t("Вид интерфейса","Interface detail")}</b>
    <select class="select input lock-ok" id="sInterfaceLevel" aria-labelledby="sInterfaceLabel" aria-describedby="sInterfaceHint">
    <option value="basic"${basic?" selected":""}>${t("Базовый","Basic")}</option>
    <option value="professional"${basic?"":" selected"}>${t("Профессиональный","Professional")}</option>
    </select></label><p class="small muted" id="sInterfaceHint">${t("Базовый вид оставляет основные инструменты. Профессиональный открывает технические сведения и, в редакциях с проверкой, историю запросов и тонкие настройки модели. Данные и правила работы не меняются.","Basic keeps the everyday tools in view. Professional shows technical details and, in editions with grading, request history and advanced model settings. Neither changes your data or grading rules.")}</p></section>`;
}

/** @param {HTMLSelectElement} picker @param {()=>{ui?:{detail_level?:unknown}}} settings
 * @param {(patch:{ui:{detail_level:string}})=>Promise<boolean>} save */
export function bind(picker, settings, save) {
  const previous = () => { picker.value = levelOf(settings()); };
  previous();
  picker.addEventListener("change", async () => {
    const next = picker.value;
    if (picker.getAttribute("aria-busy") === "true" || !["basic", "professional"].includes(next)) { previous(); return; }
    picker.setAttribute("aria-busy","true");
    try { await save({ui:{detail_level:next}}); }
    finally {
      previous();
      picker.removeAttribute("aria-busy");
    }
  });
}
