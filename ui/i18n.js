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
  function t(ru,en){
    if(capture && ru!==en && !/<[a-z][^>]*>/i.test(ru+en)){
      return capture.prefix + (capture.pairs.push([ru,en])-1) + "~";
    }
    return language === "en" ? en : ru;
  }
  // Привязка только авторских вызовов t() в синхронном шаблоне. Никогда не ищем
  // перевод по содержимому ячейки: "Настройки" может быть названием работы.
  /** @type {{prefix:string,pairs:[string,string][]}|null} */
  let capture=null;
  /** @type {WeakMap<Element, Array<()=>void>>} */
  const bindings=new WeakMap();
  /** @type {WeakMap<Node,()=>void>} */
  const textBindings=new WeakMap();
  /** @param {Element} el @param {()=>void} apply */
  function bind(el,apply){
    let list=bindings.get(el);
    if(!list){list=[];bindings.set(el,list);el.setAttribute("data-pv-i18n","");}
    list.push(apply);
  }
  /** @param {Element|null} root @param {()=>string} build */
  function renderHTML(root,build){
    if(!root)return;
    const prefix="~pv"+Array.from(crypto.getRandomValues(new Uint32Array(4)),x=>x.toString(16).padStart(8,"0")).join("")+":";
    /** @type {[string,string][]} */
    const pairs=[];
    const prior=capture;capture={prefix,pairs};
    let raw;
    try{raw=build();}finally{capture=prior;}
    if(!pairs.length){root.innerHTML=raw;return;}
    // Разбираем в том же HTML-контексте; ни один служебный маркер не
    // попадает в видимую разметку или в значение нативного контрола.
    const temp=/** @type {Element} */(root.cloneNode(false));
    temp.innerHTML=raw;
    const marker=new RegExp(prefix+"(\\d+)~","g");
    /** @param {Element} owner @param {string} source @param {()=>string|null} read @param {(value:string)=>void} write @param {boolean} live @param {Node|null} [textNode] */
    function hydrate(owner,source,read,write,live,textNode=null){
      if(!source.includes(prefix))return;
      // Храним только пары этой подписи, а не все строки экрана.
      const pieces=source.split(marker).map((part,i)=>i%2?(pairs[Number(part)]||["",""]):part);
      const value=()=>pieces.map(x=>typeof x==="string"?x:x[language==="en"?1:0]).join("");
      let previous=value();write(previous);
      if(live){
        const apply=()=>{if(read()!==previous)return;const next=value();if(previous!==next)write(next);previous=next;};
        if(textNode){owner.setAttribute("data-pv-i18n","");textBindings.set(textNode,apply);}
        else bind(owner,apply);
      }
    }
    const walk=document.createTreeWalker(temp,NodeFilter.SHOW_ELEMENT|NodeFilter.SHOW_TEXT);
    for(let n=walk.nextNode();n;n=walk.nextNode()){
      if(n instanceof Element){
        const el=n;
        for(const a of Array.from(el.attributes)){
          const key=a.name;
          hydrate(el,a.value,()=>el.getAttribute(key),v=>el.setAttribute(key,v),["title","aria-label","aria-description","placeholder","alt","label"].includes(key));
        }
      }else if(n.parentElement && n.nodeValue?.includes(prefix)){
        const node=n;
        hydrate(n.parentElement===temp?root:n.parentElement,n.nodeValue,()=>node.nodeValue,v=>{node.nodeValue=v;},!n.parentElement.closest('textarea,[contenteditable="true"]'),node);
      }
    }
    root.replaceChildren(...Array.from(temp.childNodes));
  }
  function applyLiveLabels(){
    if(typeof document!=="undefined")document.querySelectorAll("[data-pv-i18n]").forEach(el=>{
      bindings.get(el)?.forEach(f=>f());
      for(const child of Array.from(el.childNodes))if(child.nodeType===Node.TEXT_NODE)textBindings.get(child)?.();
    });
  }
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
      applyLiveLabels();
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
  return {t,brand,renderHTML,watch:bind,getLanguage:()=>language,locale:()=>language==="en"?"en-US":"ru-RU",setLanguage,bindShell};
})();
