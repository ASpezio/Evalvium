"use strict";
// Распознавание не имеет адреса сервера или механизма отправки сообщения.
window.ChatTinyAsr = (() => {
 function t(ru,en){return typeof PVI18n==="undefined"?ru:PVI18n.t(ru,en);}
 const failures={
  ASR_NETWORK:["Не удалось скачать модель. Проверьте подключение и повторите. Звук не записывался.","Download failed. Check your connection and retry. No audio was recorded."],
  ASR_INTEGRITY:["Модель повреждена. Загрузите пакет заново в настройках диктовки.","The model failed verification. Download the pack again in Dictation."],
  ASR_STORAGE:["Не удалось сохранить модель. Проверьте свободное место и доступ к папке приложения.","Cannot save the model. Check free disk space and access to app storage."],
  ASR_CANCELLED:["Отменено.","Canceled."],
  ASR_MISSING:["Сначала скачайте пакет TinyASR в настройках диктовки.","Download the TinyASR pack in Dictation first."],
  ASR_BUSY:["Другая операция ещё не закончилась.","Another operation is still in progress."],
  ASR_INPUT:["Запись недоступна или превышает две минуты. Повторите запись.","Audio is unavailable or longer than two minutes. Record again."],
  ASR_FAILED:["Не удалось выполнить локальное распознавание.","Local recognition failed."]
 };
 function problem(e){const code=String(e?.message||e);return failures[code]?t(...failures[code]):code;}
 const key="pv.chat.tinyasr.language.v1"; const langs=["ru","en","uk"];
 function language(){
  try{const id=localStorage.getItem(key);if(langs.includes(id))return id;}catch(_){}
  return typeof PVI18n!=="undefined"&&String(PVI18n.locale()).startsWith("en")?"en":"ru";
 }
 function saveLanguage(id){try{if(langs.includes(id))localStorage.setItem(key,id);}catch(_){}}
 function panel(api){
  const root=document.createElement("section");root.hidden=true;
  const make=(tag,ru,en)=>{const n=document.createElement(tag);if(ru)n.textContent=t(ru,en);return n;};
  root.append(make("p","Диктовка без интернета после установки: звук остаётся на этом компьютере. После остановки текст появится в черновике. Прочитайте его перед отправкой.","Works offline after installation. Audio stays on this computer. Stop dictating to see editable text in your draft. Review it before sending."));
  const label=make("label","Язык речи","Speech language"), lang=make("select");
  for(const [code,name] of [["ru","Русский"],["en","English"],["uk","Українська"]]){const n=make("option",name,name);n.value=code;lang.append(n);}
  lang.value=language();label.append(lang);root.append(label);
  root.append(make("p","Пакет речи и детектор пауз: 33,7 МиБ. Будут скачаны с GitHub и проверены. Микрофон при этом не включается.","Speech model and voice activity detector: 33.7 MiB. Downloads from GitHub are verified. Downloading never turns on the microphone."));
  const info=make("p");info.setAttribute("role","status");info.id="tinyasrStatus";
  const progress=make("progress");progress.max=35337796;progress.value=0;progress.hidden=true;progress.setAttribute("aria-label",t("Загрузка модели","Model download"));
  const start=make("button","Скачать модель (33,7 МиБ)","Download model (33.7 MiB)"),cancel=make("button","Отменить загрузку","Cancel download");
  start.type=cancel.type="button";start.className=cancel.className="btn";start.id="tinyasrDownload";cancel.id="tinyasrCancel";cancel.hidden=true;
  const details=make("details"),summary=make("summary","Лицензии и источники","Licenses and sources"),terms=make("pre");terms.style.whiteSpace="pre-wrap";details.append(summary,terms);root.append(info,progress,start,cancel,details);
  let live=true,owned=false,timer=0,refreshNo=0;
  async function refresh(){
   const n=++refreshNo;
   try{const s=await api("tinyasr_status");if(!live||root.hidden||n!==refreshNo)return;
    const running=owned||s.busy;start.disabled=running;cancel.hidden=!running;progress.hidden=!running;progress.max=s.total;progress.value=s.downloaded;
    start.textContent=s.ready?t("Скачать заново","Download again"):t("Скачать модель (33,7 МиБ)","Download model (33.7 MiB)");
    info.textContent=running?t("Загрузка: ","Downloading: ")+Math.floor(100*s.downloaded/s.total)+"%":s.ready?t("Модель установлена. Интернет для диктовки не нужен.","Model installed. Dictation works offline."):t("Модель ещё не установлена.","Model not installed.");
   }catch(e){if(live&&n===refreshNo)info.textContent=problem(e);}
  }
  async function abort(){if(owned)try{await api("tinyasr_cancel_download");}catch(_){}}
  start.onclick=async e=>{
   if(!e.isTrusted||owned||root.hidden||!live)return;
   owned=true;start.disabled=true;cancel.hidden=progress.hidden=false;progress.value=0;
   info.textContent=t("Соединение с GitHub…","Connecting to GitHub…");timer=setInterval(refresh,350);
   let failure="";try{await api("tinyasr_install",{confirmed:true});}catch(e){failure=problem(e);}
   finally{clearInterval(timer);owned=false;await refresh();if(live&&failure)info.textContent=failure;}
  };
  cancel.onclick=async e=>{if(e.isTrusted&&!root.hidden){try{await api("tinyasr_cancel_download");}catch(e){info.textContent=problem(e);}}};
  details.ontoggle=async()=>{if(details.open&&!terms.textContent&&live){try{const v=await api("tinyasr_notices");if(live)terms.textContent=v.notice;}catch(e){if(live)terms.textContent=problem(e);}}};
  return {root,refresh,on(active){root.hidden=!active;if(active)refresh();else abort();},save(){saveLanguage(lang.value);},close(){live=false;clearInterval(timer);abort();}};
 }
 async function pcm(blob){
  if(!blob?.size||blob.size>10*1024*1024)throw Error("ASR_INPUT");
  const ctx=new OfflineAudioContext(1,1,16000);
  const a=await ctx.decodeAudioData(await blob.arrayBuffer());
  if(a.sampleRate!==16000||a.length<1||a.length>121*16000||a.numberOfChannels<1||a.numberOfChannels>8)throw Error("ASR_INPUT");
  const channels=Array.from({length:a.numberOfChannels},(_,i)=>a.getChannelData(i)),count=Math.min(a.length,120*16000),out=new Uint8Array(count*2),view=new DataView(out.buffer);
  for(let i=0;i<count;i++){let x=0;for(const c of channels)x+=c[i];x=Math.max(-1,Math.min(1,x/channels.length));view.setInt16(i*2,Math.round(x*(x<0?32768:32767)),true);}
  return out;
 }
 return {panel,language,problem,pcm};
})();
