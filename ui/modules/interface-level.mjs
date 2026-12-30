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
  // Если панель закрыли и снова открыли во время записи, обновляем новый
  // экземпляр поля принятой настройкой, не перезаписывая незавершённый выбор.
  const picker = root.querySelector("#drawer.on:not([inert]) #sInterfaceLevel");
  if (picker instanceof HTMLSelectElement && picker.getAttribute("aria-busy") !== "true") picker.value = level;
}

/** @param {(ru:string,en:string)=>string} t @param {{ui?: {detail_level?:unknown}}} settings */
export function control(t, settings) {
  const basic = levelOf(settings) === "basic";
  return `<section class="set-sec"><label class="field"><b id="sInterfaceLabel">${t("Вид интерфейса","Interface detail")}</b>
    <select class="select input lock-ok" id="sInterfaceLevel" aria-labelledby="sInterfaceLabel" aria-describedby="sInterfaceHint">
    <option value="basic"${basic?" selected":""}>${t("Базовый","Basic")}</option>
    <option value="professional"${basic?"":" selected"}>${t("Профессиональный","Professional")}</option>
    </select></label><p class="small muted" id="sInterfaceHint">${t("В базовом виде вы работаете с заданиями, проверками и журналом своей редакции. Для журналов диагностики, массовых изменений и тонкой настройки выберите профессиональный вид. Данные и правила проверки не меняются.","Basic shows the everyday grading and gradebook tools included in your edition. Choose Professional for diagnostic logs, bulk changes and advanced settings. Neither changes your data or grading rules.")}</p></section>`;
}

/** @param {HTMLSelectElement} picker @param {()=>{ui?:{detail_level?:unknown}}} settings
 * @param {(patch:{ui:{detail_level:string}})=>Promise<boolean>} save */
export function bind(picker, settings, save) {
  const previous = () => { picker.value = levelOf(settings()); };
  previous();
  picker.addEventListener("change", async () => {
    const next = picker.value;
    // Закрытая панель остаётся в DOM для анимации, но не должна сохранять настройки.
    if (!picker.isConnected || picker.closest("[inert]") || picker.getAttribute("aria-busy") === "true" || !["basic", "professional"].includes(next)) { previous(); return; }
    picker.setAttribute("aria-busy","true");
    try { await save({ui:{detail_level:next}}); }
    finally {
      previous();
      picker.removeAttribute("aria-busy");
    }
  });
}
