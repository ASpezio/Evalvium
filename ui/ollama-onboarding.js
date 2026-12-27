// Optional local setup only (excluded from the gradebook-only package). Inspecting hardware
// never installs Ollama, requests a model list or reads submissions. Only a separate, explicit
// download click can make the local Ollama server fetch model weights.
const OllamaOnboarding=(()=>{
  let subscribed=false, progress=null;
  function localDefault(value){try{const u=new URL(value);return u.protocol==="http:"&&["localhost","127.0.0.1","[::1]"].includes(u.hostname)&&u.port==="11434"&&u.pathname==="/"&&!u.username&&!u.password&&!u.search&&!u.hash;}catch{return false;}}
  const tr=(ru,en)=>PVI18n.t(ru,en);
  const errorText=e=>typeof PVBackendMessages==="undefined"?String(e):PVBackendMessages.translate(e);
  const gib=n=>Number.isFinite(n)&&n>=0?(n/1024).toLocaleString(PVI18n.locale(),{maximumFractionDigits:1})+" GiB":tr("не определено","unknown");
  const gb=n=>(n/1000).toLocaleString(PVI18n.locale(),{maximumFractionDigits:1});
  async function mount(box, {address,setBusy,ready}) {
    const row=(t,v)=>'<dt>'+esc(t)+'</dt><dd>'+esc(v)+'</dd>';
    box.innerHTML='<b>'+tr("Подбор модели для этого компьютера","Model recommendation for this computer")+'</b><p role="status">'+tr("Измеряю память и место на диске…","Checking memory and disk space…")+'</p>';
    let hw;
    try{hw=await api("local_hardware");}catch(e){if(box.isConnected)box.querySelector("p").textContent=errorText(e);return;}
    if(!box.isConnected)return;
    const rec=hw.recommendation;
    const gpu=(hw.cards||[]).map(g=>g.name+(g.mib>0?" · "+gib(g.mib)+(Number.isFinite(g.free_mib)?" ("+gib(g.free_mib)+" "+tr("свободно","free")+")":""):"")).join("; ");
    box.innerHTML='<h4>'+tr("Подбор по памяти","Recommended for your hardware")+'</h4><dl class="fr-summary">'+
      row(hw.unified?tr("Общая память CPU/GPU","Unified CPU/GPU memory"):"RAM",hw.ram_mib>0?gib(hw.ram_mib)+(Number.isFinite(hw.available_mib)?" ("+gib(hw.available_mib)+" "+tr("доступно","available")+")":""):"—")+
      row("GPU",gpu||tr("VRAM не определена; оценка по CPU","VRAM unknown; using CPU estimate"))+
      row(tr("Свободно на диске","Disk space available"),gib(hw.disk_mib))+'</dl>';
    const para=(text,css="small muted")=>{const p=document.createElement("p");p.className=css;p.textContent=text;box.append(p);return p;};
    if(hw.disk_path)para(tr("Проверена предполагаемая папка Ollama: ","Assumed Ollama model folder: ")+hw.disk_path+". "+tr("У системной службы она может отличаться.","A system service may use another location."));
    if(!rec){
      para(hw.reason==="disk"?tr("На проверенном диске мало места даже для самой компактной модели. Освободите место или выберите уже установленную модель.","The checked disk has too little space even for the smallest model. Free space or use an installed model."):tr("Не удалось подобрать модель с достаточным запасом памяти. Можно использовать уже установленную модель или пропустить подключение.","There is not enough verified memory headroom to recommend a model. Use an installed model or skip setup."));
    }else{
      const strong=document.createElement("strong");strong.textContent=rec.tag;box.append(strong);
      const volume=rec.min_mb===rec.max_mb?gb(rec.max_mb):gb(rec.min_mb)+"–"+gb(rec.max_mb);
      para(tr("Скачивание: около ","Download: about ")+volume+" GB. "+tr("Места с запасом: ","Free space with headroom: ")+gib(rec.disk_mib)+". "+tr("Контекст профиля: ","Profile context: ")+rec.ctx.toLocaleString(PVI18n.locale())+tr(" токенов."," tokens."));
      para(hw.mode==="cpu"?tr("Компактный вариант для CPU. Ответ может быть медленным; перепроверяйте выводы по критериям.","Compact CPU option. Responses may be slow; check the results against your rubric."):tr("Оценка для одной работы за раз, с запасом для системы и контекста. Скорость и поддержка ускорения зависят от драйвера и версии Ollama.","Estimate for one submission at a time, leaving room for the system and context. Speed and acceleration depend on your driver and Ollama version."));
      para(tr("Каталог: ","Catalog: ")+hw.catalog_date+". "+tr("Размер приблизительный. Загружаются только веса модели, работы студентов не отправляются.","Size is approximate. Only model weights are downloaded; student data is not sent."));
    }
    const group=document.createElement("div");group.className="section-actions";box.append(group);
    const button=(id,label)=>{const b=document.createElement("button");b.type="button";b.className="btn sm";b.id=id;b.textContent=label;group.append(b);return b;};
    const manual=button("msOllamaSite",hw.installed?tr("Каталог Ollama","Ollama catalog"):tr("Установить Ollama: официальный сайт","Install Ollama: official site"));
    manual.onclick=()=>api("open_url",{url:hw.installed?"https://ollama.com/library":"https://ollama.com/download"}).catch(e=>{status.textContent=errorText(e);});
    const refresh=button("msHardwareRefresh",tr("Проверить ещё раз","Check again"));
    refresh.onclick=()=>mount(box,{address,setBusy,ready});
    const status=para("","small");status.setAttribute("role","status");
    if(!rec||!hw.installed){if(!hw.installed)status.textContent=tr("Локальная программа Ollama не найдена. Установите её и нажмите «Проверить ещё раз». Можно пропустить этот шаг.","The local Ollama program was not found. Install it and choose Check again, or skip this step.");return;}
    const get=button("msRecommendedPull",tr("Скачать рекомендуемую модель","Download recommended model"));get.classList.add("primary");
    let acknowledge=null;
    if(!Number.isFinite(hw.disk_mib)){
      const label=document.createElement("label");label.className="idea";acknowledge=document.createElement("input");acknowledge.type="checkbox";
      label.append(acknowledge,document.createTextNode(tr("Я проверил свободное место в папке моделей: не меньше ","I verified the model folder has at least ")+gib(rec.disk_mib)));
      box.insertBefore(label,group);
    }
    const cancel=button("msPullCancel",tr("Отменить загрузку","Cancel download"));cancel.hidden=true;
    const meter=document.createElement("progress");meter.max=100;meter.hidden=true;meter.setAttribute("aria-label",tr("Загрузка модели","Model download"));box.insertBefore(meter,status);
    let active=false, acknowledged=false, request="", cancels=false;
    const sync=()=>{if(!box.isConnected)return;
      get.disabled=active||!localDefault(address.value)||!!acknowledge&&!acknowledge.checked;
      if(!active&&!localDefault(address.value))status.textContent=tr("Автозагрузка доступна для локального Ollama на порту 11434. Для другого адреса получите список установленных моделей.","One-click download is for this computer’s Ollama server on port 11434. Use Get models for other addresses.");
      else if(!active && status.dataset.custom!=="true")status.textContent="";
    };
    address.oninput=sync;if(acknowledge)acknowledge.onchange=sync;sync();
    cancel.onclick=async()=>{if(!active||!acknowledged||cancels)return;cancels=true;cancel.disabled=true;
      try{const r=await api("local_cancel",{request_id:request});if(r.cancelled)status.textContent=tr("Останавливаю скачивание…","Stopping download…");else cancels=false;}
      catch(e){cancels=false;status.textContent=errorText(e);}finally{if(!cancels)cancel.disabled=false;}
    };
    get.onclick=async()=>{
      if(active || get.disabled || !localDefault(address.value))return;
      active=true;acknowledged=false;cancels=false;request="setup-"+crypto.randomUUID();
      setBusy(true);refresh.disabled=manual.disabled=true;if(acknowledge)acknowledge.disabled=true;sync();cancel.hidden=meter.hidden=false;cancel.disabled=true;
      meter.removeAttribute("value");status.dataset.custom="true";status.textContent=tr("Подключаюсь к локальному Ollama…","Connecting to local Ollama…");
      if(!subscribed){onEvent("local_progress",e=>progress?.(e));subscribed=true;}
      progress=e=>{if(!active||!box.isConnected||e.request_id!==request||e.kind!=="ollama"||e.done||cancels)return;
        acknowledged=true;cancel.disabled=false;
        if(Number.isFinite(e.pct))meter.value=Math.max(0,Math.min(100,e.pct));else meter.removeAttribute("value");
        status.textContent=tr("Загрузка модели… ","Downloading model… ")+(e.line||"");
      };
      try{const r=await api("local_pull",{kind:"ollama",model:rec.tag,request_id:request,confirmed:true});
        if(!box.isConnected)return;
        if(cancels){status.textContent=tr("Загрузка остановлена. Настройки не изменены.","Download stopped. Settings were not changed.");return;}
        const models=(r.ollama?.models||[]).map(m=>m.name).filter(m=>typeof m==="string");
        if(!models.includes(rec.tag))throw Error(tr("Ollama не подтвердила наличие модели. Обновите список, прежде чем сохранять подключение.","Ollama did not confirm the installed tag. Refresh the model list before saving a connection."));
        ready(models,rec.tag,rec.ctx);
      }catch(e){if(box.isConnected)status.textContent=cancels?tr("Загрузка отменена. Уже скачанные слои могут остаться на диске; профиль не менялся.","Download cancelled. Downloaded layers may remain on disk; your profile was not changed."):errorText(e);}
      finally{active=false;progress=null;setBusy(false);if(box.isConnected){refresh.disabled=manual.disabled=false;if(acknowledge)acknowledge.disabled=false;cancel.hidden=meter.hidden=true;sync();}}
    };
  }
  return {mount};
})();
