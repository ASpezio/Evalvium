// Выбор в мастере живёт только в памяти до последнего шага. Формат журнала
// меняет проверенный перенос ядра, а не флаг в общих настройках.
/**
 * @typedef {{id:string,title:string,hint:string,start:string,lead:string,model?:()=>void}} StartRoute
 * @typedef {{backend:string,protected:boolean,issue?:string,cleanup?:boolean}} StoreInfo
 * @typedef {{read:()=>Promise<StoreInfo>,change:(target:string)=>Promise<void>}} Store
 * @typedef {{el:HTMLElement,close:()=>void}} Dialog
 * @typedef {{routes:StartRoute[], preferred:string, edition:string, dataDir:string, vault:boolean|null,
 * errorText:(e:unknown)=>string, setLanguage:(lang:string)=>Promise<boolean>, passwordVault?:boolean, storage?:Store, storeInfo:StoreInfo|null, styles:{id:string,name:string,palette:boolean}[],themes:{id:string,name:string}[],suggestTheme:(id:string)=>string,style:string,size:number,
 * preview:(node:HTMLElement,id:string,size:number,theme:string)=>void,
 * modal:(title:string,body:string,options:{width:number,foot:string,canDismiss:()=>boolean})=>Dialog,
 * esc:(s:string)=>string, refreshVault:()=>Promise<boolean>, enable:()=>Promise<void>,
 * save:(id:string,style:string,size:number,theme:string)=>Promise<boolean>, leave:(id:string)=>void}} Wizard
 */
/** @param {Wizard} ctx */
export function showFirstRun(ctx) {
  const {routes,esc,storage}=ctx;
  let route=routes.find(item=>item.id===ctx.preferred) || routes[0];
  const steps=()=>[PVI18n.t("Начало работы","Getting started"),PVI18n.t("Защита профиля","Profile protection"),...(storage?[PVI18n.t("Формат журнала","Gradebook format")]:[]),PVI18n.t("Рабочее место","Workspace")];
  let step=0, busy=false, left=false, vault=ctx.vault, info=ctx.storeInfo;
  let protection="", target="keep", style=ctx.style, size=ctx.size, palette="", lastStep=-1;
  const paletteEnabled=()=>!!ctx.styles.find(x=>x.id===style)?.palette;
  const modal=ctx.modal(PVI18n.t("Первый запуск","First-time setup"), '<div class="fr-welcome" id="frContent"></div>', {
    width:630, canDismiss:()=>!busy,
    foot:`<button type="button" class="btn ghost" id="frSkip">${PVI18n.t("Позже","Later")}</button><button type="button" class="btn" id="frBack" hidden>${PVI18n.t("Назад","Back")}</button><span class="fr-spacer"></span><button type="button" class="btn primary" id="frOk">${PVI18n.t("Далее","Next")}</button>`
  });
  const el=modal.el;
  /** @param {string} s */
  function one(s){return /** @type {HTMLElement} */ (el.querySelector(s));}
  const panel=one("#frContent");
  el.classList.add("fr-overlay");
  /** @param {string} id */
  function leave(id){if(!left){left=true;ctx.leave(id);}}
  const scheme=window.matchMedia("(prefers-color-scheme: dark)");
  const systemPreview=()=>{if(one("#frTheme") && /** @type {HTMLSelectElement} */(one("#frTheme")).value==="auto") ctx.preview(one("#frPreview"),style,size,"auto");};
  scheme.addEventListener("change",systemPreview);
  const removed=new MutationObserver(()=>{if(!el.isConnected){removed.disconnect();scheme.removeEventListener("change",systemPreview);leave("");}});
  removed.observe(document.body,{childList:true});
  /** @param {string} id */
  function exit(id){modal.close();leave(id);}
  function sync(){
    one(".modal-head h2").textContent=PVI18n.t("Первый запуск","First-time setup");
    one("[data-close]").setAttribute("aria-label",PVI18n.t("Закрыть","Close"));
    one("#frSkip").textContent=PVI18n.t("Позже","Later");
    one("#frBack").textContent=PVI18n.t("Назад","Back");
    const submit=/** @type {HTMLButtonElement} */(one("#frOk"));
    submit.textContent=busy?PVI18n.t("Сохраняю…","Saving…"):step===steps().length-1?route.start:PVI18n.t("Далее","Next");
    submit.disabled=busy||(step===1&&(vault===null||(!vault&&!protection)));
    const back=/** @type {HTMLButtonElement} */(one("#frBack"));
    back.hidden=step===0;back.disabled=busy;
    /** @type {HTMLButtonElement} */(one("#frSkip")).disabled=busy;
    /** @type {HTMLButtonElement} */(one("[data-close]")).disabled=busy;
    panel.toggleAttribute("inert",busy);
  }
  /** @param {string} message */
  function status(message){one("#frError").textContent=message;}
  /** @param {string} name @param {string} value @param {string} selected @param {string} label @param {string} hint @param {boolean} [disabled] @param {string} [minus] */
  function choice(name,value,selected,label,hint,disabled=false,minus=""){
    return '<label class="fr-choice"><input type="radio" name="'+esc(name)+'" value="'+esc(value)+'" '+(value===selected?'checked ':'')+(disabled?'disabled':'')+'><span><b>'+esc(label)+'</b><small>'+(minus?`<strong>${PVI18n.t("Плюс:","Advantage:")}</strong> `:'')+esc(hint)+'</small>'+(minus?`<small><strong>${PVI18n.t("Минус:","Trade-off:")}</strong> `+esc(minus)+'</small>':'')+'</span></label>';
  }
  const known=()=>info?.backend==="json"||info?.backend==="sqlite";
  const active=()=>info?.backend==="sqlite"?"SQLite":info?.backend==="json"?"JSON":PVI18n.t("формат требует проверки","format needs checking");
  const protectedNow=()=>!!vault || protection==="on" || !!info?.protected;
  const storageLocked=()=>!known() || !!info?.cleanup || protectedNow();
  function draw(){
    const choices=routes.map(item=>choice("frRoute",item.id,route.id,item.title,item.hint)).join("");
    let optional = "", manualQuick = "";
    /* @edition checking */
    if(routes.some(item=>item.id==="tasks"))manualQuick=`<section class="fr-optional"><button class="btn primary" type="button" id="frManualQuick">${PVI18n.t("Просто проверить одну работу","Review one submission")}</button><p>${PVI18n.t("Вручную, без модели и настройки журнала. Начните со своей работы или попробуйте учебный пример.","Review it yourself. No model or gradebook setup needed. Start with your own submission or try a demo.")}</p></section>`;
    if (route.model) optional = `<section class="fr-optional"><b>${PVI18n.t("Нейросеть — по желанию","AI is optional")}</b><p>${PVI18n.t("Задание можно добавить без модели. Отдельный мастер подключения сохраняет провайдера только по вашему подтверждению.","You can add an assignment without an AI model. The separate connection wizard only saves a provider after you confirm.")}</p><button type="button" class="btn sm" id="frModelSetup">${PVI18n.t("Подключить нейросеть…","Connect an AI model…")}</button></section>`;
    /* @end */
    const encryptionBlocked=storage && (!known() || info?.backend==="sqlite" || info?.cleanup);
    let body;
    if(step===0)body=`<label class="fr-language field"><span>Язык / Language</span><select id="frLanguage" class="input select"><option value="ru" lang="ru" ${PVI18n.getLanguage()==="ru"?"selected":""}>Русский</option><option value="en" lang="en" ${PVI18n.getLanguage()==="en"?"selected":""}>English</option></select></label>`+'<h3 tabindex="-1">'+(routes.length>1?PVI18n.t('С чего начнём?',"Where would you like to start?"):esc(route.title))+'</h3><p class="fr-lead">'+esc(ctx.edition)+`${PVI18n.t(". Выбор первого экрана не меняет состав приложения.",". Choosing the first screen does not change which modules are installed.")}</p>`+
      manualQuick+(routes.length>1?`<fieldset class="fr-choices"><legend class="sr-only">${PVI18n.t("Первый экран после настройки","First screen after setup")}</legend>`+choices+'</fieldset>':'<p>'+esc(route.hint)+'</p>')+
      `<details class="fr-other"><summary>${PVI18n.t("Уже работали в программе? Другие настройки","Used this app before? Other options")}</summary><p>${PVI18n.t("Откройте сохранённую копию вместо настройки с нуля или перейдите к параметрам существующего профиля.","Restore a saved copy instead of starting from scratch, or open the settings for an existing profile.")}</p><div class="fr-actions"><button type="button" class="btn sm" id="frImp">${PVI18n.t("Открыть копию…","Open a backup…")}</button><button type="button" class="btn sm" id="frAdvanced">${PVI18n.t("Все настройки","All settings")}</button></div></details>`;
    else if(step===1)body=`<h3 tabindex="-1">${PVI18n.t("Защитить данные на компьютере?","Protect data on this computer?")}</h3>`+
      (vault===null?`<p role="status">${PVI18n.t("Не удалось узнать, защищён ли профиль. Проверьте ещё раз, прежде чем продолжать.","Could not check whether the profile is protected. Try again before continuing.")}</p><button class="btn sm" id="frRetry">${PVI18n.t("Проверить снова","Check again")}</button>`:
      vault?`<p class="fr-protected"><b>${PVI18n.t("Шифрование уже включено.","Encryption is already enabled.")}</b> ${PVI18n.t("Защита профиля останется прежней.","Your profile protection will stay the same.")}</p>`:
      `<fieldset class="fr-choices"><legend class="sr-only">${PVI18n.t("Защита данных","Data protection")}</legend>`+
      choice("frV","on",protection,PVI18n.t("Включить шифрование","Enable encryption"),encryptionBlocked?PVI18n.t('Сначала проверьте хранилище журнала в настройках и верните его в JSON.',"Check the gradebook storage in Settings and switch it back to JSON first."):ctx.passwordVault?PVI18n.t("При завершении настройки задайте пароль и сохраните код восстановления отдельно.","At the end of setup, choose a password and keep the recovery code separately."):PVI18n.t('После подтверждения сохраните код восстановления отдельно от компьютера.',"After confirming, keep your recovery code somewhere safe away from this computer."),!!encryptionBlocked)+
      choice("frV","off",protection,PVI18n.t("Без шифрования","No encryption"),PVI18n.t("Тот, у кого есть доступ к папке, сможет прочитать данные.","Anyone who can access the folder will be able to read its contents."))+'</fieldset>')+
      `<details class="fr-other"><summary>${PVI18n.t("Где находится папка данных?","Where is my data stored?")}</summary><p class="fr-path">`+esc(ctx.dataDir||PVI18n.t('Текущая папка профиля',"Current profile folder"))+`</p><p>${PVI18n.t("Сменить её можно в настройках, в разделе «О программе».","You can change this in Settings under About.")}</p></details>`+optional;
    else if(step===2 && storage)body=`<h3 tabindex="-1">${PVI18n.t("В каком формате вести журнал?","Which gradebook format would you like?")}</h3><p class="fr-lead">${PVI18n.t("Формат относится к журналу, а не к работам и заданиям. Сейчас:","This applies only to the gradebook, not to assignments or submissions. Current format:")} <b>`+esc(active())+'</b>.</p>'+
      `<fieldset class="fr-choices"><legend class="sr-only">${PVI18n.t("Формат хранения журнала","Gradebook storage format")}</legend>`+
      choice("frStorage","keep",target,PVI18n.t("Пропустить, не менять формат","Skip and keep the current format"),PVI18n.t("В новом профиле останется JSON. Выбор доступен и в настройках.","New profiles use JSON. You can change this in Settings."))+
      choice("frStorage","json",target,"JSON",PVI18n.t("Один текстовый файл, совместимый с шифрованием и прежними версиями.","One text file, compatible with encryption and older versions."),!known()||!!info?.cleanup||(protectedNow()&&info?.backend!=="json"),PVI18n.t("При изменении пересохраняется весь журнал.","Each edit rewrites the whole gradebook."))+
      choice("frStorage","sqlite",target,"SQLite",PVI18n.t("Для больших журналов: при правке обновляются отдельные записи.","Suited to large gradebooks: edits update individual records."),storageLocked(),PVI18n.t("Несовместим с шифрованием профиля. Перед открытием в прежней версии верните журнал в JSON.","Not compatible with profile encryption. Switch back to JSON before using an older version."))+'</fieldset>'+
      (protectedNow()?`<p class="fr-protected">${PVI18n.t("SQLite недоступен при шифровании. Мастер не отключает защиту.","SQLite is unavailable with encryption. Setup will not turn protection off.")}</p>`:'')+
      (!known()||info?.cleanup?`<p class="fr-protected">${PVI18n.t("Состояние хранилища требует проверки. Можно продолжить без переноса.","The storage needs checking. You can continue without migrating.")}</p><button type="button" class="btn sm" id="frRetryStore">${PVI18n.t("Проверить снова","Check again")}</button>`:'');
    else body=`<h3 tabindex="-1">${PVI18n.t("Готово к работе","Ready to go")}</h3><p class="fr-lead">`+esc(route.lead)+'</p>'+
      `<div class="fr-look"><label class="field"><span>${PVI18n.t("Стиль интерфейса","Interface style")}</span><select class="select input" id="frStyle">`+ctx.styles.map(s=>'<option value="'+esc(s.id)+'" '+(style===s.id?'selected':'')+'>'+esc(s.name)+'</option>').join("")+'</select></label>'+
      `<label class="field"><span>${PVI18n.t("Цветовая схема","Colour palette")}</span><select class="select input" id="frTheme" aria-describedby="frThemeHint">`+ctx.themes.map(t=>'<option value="'+esc(t.id)+'">'+esc(t.name)+'</option>').join("")+`</select><small id="frThemeHint" hidden>${PVI18n.t("У этого стиля свои цвета.","This style has its own colours.")}</small></label>`+
      `<label class="field fr-size"><span>${PVI18n.t("Размер текста:","Text size:")} <output id="frSizeVal"></output></span><input id="frSize" type="range" min="12.5" max="18" step="0.5" value="`+size+'"></label></div>'+
      `<div class="pv fr-sample" id="frPreview"><strong>${PVI18n.t("Ваше рабочее место","Your workspace")}</strong><span>${PVI18n.t("Так будут выглядеть заголовки и основной текст.","This is how headings and body text will look.")}</span></div>`+
      `<dl class="fr-summary"><dt>${PVI18n.t("Первый экран","First screen")}</dt><dd>`+esc(route.title)+`</dd><dt>${PVI18n.t("Защита","Protection")}</dt><dd>`+(vault?PVI18n.t('Шифрование включено',"Encryption enabled"):protection==="on"?PVI18n.t('Включить шифрование',"Enable encryption"):PVI18n.t('Без шифрования',"No encryption"))+'</dd>'+
      (storage?`<dt>${PVI18n.t("Журнал","Gradebook")}</dt><dd>`+(target==="keep"?PVI18n.t('Без изменений: ',"Unchanged: ")+esc(active()):target===info?.backend?esc(active()):PVI18n.t('Перенести в ',"Migrate to ")+(target==="sqlite"?PVI18n.t('SQLite с проверкой и копией JSON',"SQLite with verification and a JSON backup"):PVI18n.t('JSON с проверкой и удалением рабочей SQLite',"JSON with verification and removal of the working SQLite file")))+'</dd>':'')+`<dt>${PVI18n.t("Оформление","Appearance")}</dt><dd id="frLookSummary"></dd></dl>`;
    const enter=lastStep>=0&&lastStep!==step;
    lastStep=step;
    const meter='<div class="fr-meter" aria-hidden="true">'+steps().map((_,i)=>'<span class="'+(i===step?'current':i<step?'complete':'')+'"></span>').join("")+'</div>';
    panel.innerHTML=`<div class="fr-kicker"><span>${PVI18n.t("Шаг","Step")} `+(step+1)+PVI18n.t(' из '," of ")+steps().length+'</span><i></i><span>'+esc(steps()[step])+'</span></div>'+meter+'<div class="fr-stage'+(enter?' enter':'')+'">'+body+'</div><p class="fr-error" role="status" id="frError"></p>';
    const language=/** @type {HTMLSelectElement|null} */(el.querySelector("#frLanguage"));
    if(language)language.onchange=async()=>{
      if(busy)return;
      const selected=language.value;busy=true;sync();
      let saved=false;
      try{saved=await ctx.setLanguage(selected);}finally{
        busy=false;
        if(!left){draw();one("#frLanguage").focus({preventScroll:true});
          if(!saved)status(PVI18n.t("Не удалось сохранить язык. Попробуйте ещё раз.","Could not save your language. Please try again."));
        }
      }
    };
    panel.querySelectorAll('input[type="radio"]').forEach(node=>{
      const radio=/** @type {HTMLInputElement} */(node);
      radio.onchange=()=>{
        if(radio.name==="frRoute")route=routes.find(item=>item.id===radio.value)||route;
        if(radio.name==="frV"){protection=radio.value;if(protectedNow()&&target==="sqlite")target="keep";}
        if(radio.name==="frStorage")target=radio.value;
        sync();
      };
    });
    /* @edition checking */
    if(one("#frManualQuick"))one("#frManualQuick").onclick=()=>exit("manual-quick");
    /* @end */
    if(one("#frAdvanced"))one("#frAdvanced").onclick=()=>exit("settings");
    if(one("#frImp"))one("#frImp").onclick=()=>exit("import");
    if(one("#frModelSetup"))one("#frModelSetup").onclick=()=>route.model?.();
    if(one("#frRetry"))one("#frRetry").onclick=async()=>{try{vault=await ctx.refreshVault();if(!left)draw();}catch(e){if(!left)status(ctx.errorText(e));}};
    if(one("#frRetryStore") && storage)one("#frRetryStore").onclick=async()=>{try{info=await storage.read();if(!left)draw();}catch(e){if(!left)status(ctx.errorText(e));}};
    if(one("#frStyle")){
      const sel=/** @type {HTMLSelectElement} */(one("#frStyle")),range=/** @type {HTMLInputElement} */(one("#frSize"));
      const colors=/** @type {HTMLSelectElement} */(one("#frTheme"));
      const preview=()=>{
        style=sel.value;size=Number(range.value);
        const enablePalette=paletteEnabled(), effective=palette || ctx.suggestTheme(style);
        colors.value=ctx.themes.some(t=>t.id===effective)?effective:"paper";
        colors.disabled=!enablePalette;one("#frThemeHint").hidden=enablePalette;
        const sizeLabel=size.toLocaleString(PVI18n.locale())+PVI18n.t(" пикс."," px");
        one("#frSizeVal").textContent=sizeLabel;
        one("#frLookSummary").textContent=[sel.selectedOptions[0].textContent,enablePalette?colors.selectedOptions[0].textContent:"",sizeLabel].filter(Boolean).join(" · ");
        ctx.preview(one("#frPreview"),style,size,enablePalette?colors.value:"");
      };
      colors.onchange=()=>{palette=colors.value;preview();};
      sel.onchange=range.oninput=preview;preview();
    }
    sync();one(step===0?"#frLanguage":"h3").focus({preventScroll:true});
  }
  one("#frSkip").onclick=()=>exit("");
  one("#frBack").onclick=()=>{if(!busy&&step>0){step--;draw();}};
  one("#frOk").onclick=async()=>{
    if(busy||(step===1&&(vault===null||(!vault&&!protection))))return;
    if(step<steps().length-1){step++;draw();return;}
    busy=true;sync();status("");
    let original="",note="";
    try{
      if(storage && target!=="keep"){
        const current=await storage.read();
        if(current.backend!==info?.backend || !known() || current.cleanup || (target==="sqlite"&&(current.protected||protectedNow())))
          throw Error(PVI18n.t("Состояние хранилища изменилось. Проверьте выбор формата ещё раз.","Storage changed. Check the selected format again."));
        if(current.backend!==target){await storage.change(target);original=current.backend;}
      }
      if(!vault&&protection==="on"){await ctx.enable();vault=true;}
      if(!await ctx.save(route.id,style,size,paletteEnabled()?palette:""))throw Error(PVI18n.t("Не удалось сохранить выбор. Попробуйте ещё раз.","Could not save your choices. Please try again."));
      busy=false;exit(route.id);
    }catch(e){
      try{vault=await ctx.refreshVault();}catch{vault=null;}
      if(storage){
        if(original && vault===false)try{
          const now=await storage.read();
          if(now.backend!==target || now.protected || now.cleanup)throw Error();
          await storage.change(original);
          note=PVI18n.t(" Исходный формат журнала восстановлен."," Restored the original gradebook format.");
        }catch{note=PVI18n.t(" Не удалось подтвердить откат. Проверьте фактический формат журнала в настройках."," Could not confirm rollback. Check the actual gradebook format in Settings.");}
        try{info=await storage.read();}catch{info=null;}
        if(!known()||target==="sqlite"&&storageLocked())target="keep";
      }
      if(vault===null || (!vault&&protection==="on"&&storage&&(!known()||info?.backend==="sqlite"||info?.cleanup))){protection="";step=1;}
      busy=false;draw();status(ctx.errorText(e)+note+(vault&&protection==="on"?PVI18n.t(" Шифрование уже включено и сохранено."," Encryption is already enabled and saved."):""));
    }
  };
  draw();
}
