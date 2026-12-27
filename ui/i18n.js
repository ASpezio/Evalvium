// UI language only. Never pass document text, names, model output or HTML from a file here.
// localStorage is an early-paint hint shared by same-origin windows; the profile is authoritative.
var PVI18n = (() => {
  const key = "pv.ui-language.v1";
  /** @type {"ru"|"en"} */
  let language = "ru";
  try { if (localStorage.getItem(key) === "en") language = "en"; } catch { /* No persistent web storage. */ }
  /** @type {(()=>void)[]} */
  const staticLabels = [];
  /** @param {string} ru @param {string} en */
  function t(ru,en){return language === "en" ? en : ru;}
  /** Display name of the compiled edition; never used as a path or identifier.
   * @param {string} [edition] */
  function brand(edition="full"){
    if(edition==="checking")return t("Evalvium — Проверка","Evalvium — Grading");
    if(edition==="journal")return t("Evalvium — Журнал","Evalvium — Gradebook");
    return "Evalvium";
  }
  /** @param {string} value */
  function setLanguage(value){
    if(value !== "ru" && value !== "en")return false;
    const changed = language !== value;
    language=value;
    if(typeof document !== "undefined")document.documentElement.lang=value;
    try{if(localStorage.getItem(key)!==value)localStorage.setItem(key,value);}catch{/* Profile saving is independent. */}
    if(changed){
      staticLabels.forEach(fn=>fn());
      if(typeof window!=="undefined")window.dispatchEvent(new CustomEvent("pv-languagechange",{detail:value}));
    }
    return true;
  }
  // Called exactly once, before the first render, on the authored static shell only.
  /** @param {Document} root */
  function bindShell(root){
    root.documentElement.lang=language;
    for(const [marker,attr] of [["data-en",""],["data-en-title","title"],["data-en-label","aria-label"],["data-en-placeholder","placeholder"]]){
      root.querySelectorAll("["+marker+"]").forEach(el=>{
        const ru=(attr?el.getAttribute(attr):el.textContent)||"", en=el.getAttribute(marker)||"";
        const apply=()=>{if(attr)el.setAttribute(attr,t(ru,en));else el.textContent=t(ru,en);};
        staticLabels.push(apply);apply();
      });
    }
  }
  if(typeof window!=="undefined")window.addEventListener("storage",e=>{
    if(e.key===key && (e.newValue==="ru"||e.newValue==="en"))setLanguage(e.newValue);
  });
  return {t,brand,getLanguage:()=>language,locale:()=>language==="en"?"en-US":"ru-RU",setLanguage,bindShell};
})();
