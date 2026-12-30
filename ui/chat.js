"use strict";
const $=id=>document.getElementById(id);
if(typeof PVI18n!=="undefined")PVI18n.bindShell(document);
const TAURI=window.__TAURI__, ui=$("composer");
let thread=null, refs=[], attachments=[], pending=null, run=null, busy=false, querySeq=0, record=null, voiceRev=0, stt={url:"",model:"",has_api_key:false,mode:"api"}, draftMap=new Map(), devToken="", lastShell="";
// Unknown or not yet initialized hosts do not advertise Windows-only actions.
let hostPlatform="unknown",micCanRemember=false;
let shellBusy=false, contextQueue=[], voiceProcessing=false, micState=0;
const getPresets=()=>({
 prepare:[uiTextChat("Найди двусмысленности в условии/эталоне", "Find ambiguities in the assignment or reference answer"),uiTextChat("Проверь структуру файла", "Check the file structure"),uiTextChat("Уточни инструкцию проверки", "Clarify the grading instructions")],
 review:[uiTextChat("Почему снят балл по критериям?", "Why were points deducted under the rubric?"),uiTextChat("Придумай вопрос для устной защиты", "Suggest a question for an oral defense"),uiTextChat("Смягчи формулировку отзыва", "Soften the wording of the feedback")],
 global:[uiTextChat("Помоги составить рубрику", "Help me build a rubric"),uiTextChat("Объясни критерии оценки", "Explain the grading criteria"),uiTextChat("Предложи вопрос для защиты", "Suggest a question for the defense")]
});
let chatLayout="", moving=false, probeHost="";
async function probeIsolation(layout){
 if(probeHost===layout)return;probeHost=layout;
 // Проверяем только отказ оболочки для заведомо неизвестного метода без данных.
 // Диспетчер ядра вернул бы другую ошибку. Не читать даже тестовые профили.
 let denied=false;
 try{await TAURI.core.invoke("api",{method:"__pv_qa_empty_boundary_probe",payload:"{}"});}catch(e){denied=String(e)==="Команда недоступна";}
 const status=$("chatIsolation");status.hidden=false;
 status.textContent=denied?uiTextChat("Изоляция подтверждена: ", "Isolation confirmed: ")+layout:uiTextChat("Ошибка изоляции: ", "Isolation failed: ")+layout;
}
function previewOwner(){if(TAURI)return null;try{const p=window.parent===window?window.opener:window.parent;return p?.location.origin===location.origin?p:null;}catch(_){return null;}}
function setLayout(mode,force=false){
 if(!["docked","window"].includes(mode)||(!force&&mode===chatLayout))return;
 chatLayout=mode;const dock=mode==="docked",b=$("dockChat");
 b.hidden=false;b.title=dock?uiTextChat("Открыть в отдельном окне", "Open in a separate window"):uiTextChat("Прикрепить к основному окну", "Dock in the main window");b.setAttribute("aria-label",b.title);
 b.firstElementChild.textContent=dock?"↗":"↙";b.lastElementChild.textContent=dock?uiTextChat("Отделить", "Detach"):uiTextChat("Прикрепить", "Dock");$("backToApp").hidden=!dock;
}
function previewSnapshot(){
 if(TAURI||!thread||run||busy||record||voiceProcessing||$("modal").open||shellBusy)return null;
 keepDraft();return {id:thread.id,drafts:[...draftMap],history:!$("history").hidden,query:$("historyQuery").value,
  scroll:$("messages").scrollTop,presets:!$("presets").hidden,start:ui.selectionStart,end:ui.selectionEnd};
}
async function toggleLayout(){
 if(moving)return;
 if(run||busy||record||voiceProcessing||$("modal").open){msg(uiTextChat("Дождитесь ответа или завершите диктовку, затем перенесите диалог.", "Wait for the response or finish dictation before moving the chat."));return;}
 const mode=chatLayout==="docked"?"window":"docked";
 moving=true;try{if(TAURI){const r=await api("place",{layout:mode});setLayout(r.layout);ui.focus();}else previewOwner()?.PreviewChat?.move(window,mode);}catch(e){err(e);}finally{moving=false;}
}
async function backToApp(){
 endVoice(true);
 if(TAURI)await api("back");else previewOwner()?.PreviewChat?.back(window);
}
$("dockChat").onclick=toggleLayout;$("backToApp").onclick=()=>backToApp().catch(err);
function el(tag,txt,cls){const node=document.createElement(tag);if(txt!=null)node.textContent=txt;if(cls)node.className=cls;if(tag==="button")node.classList.add("btn");if(tag==="select")node.classList.add("select");return node;}
function btn(txt,fn){const n=el("button",txt);n.addEventListener("click",fn);return n;}
function msg(s){$("status").textContent=String(s||"");}
function err(e){msg(typeof PVBackendMessages==="undefined"?String(e):PVBackendMessages.translate(e instanceof Error?e.message:String(e)));}
async function api(method,payload={}){
 if(TAURI)return JSON.parse(await TAURI.core.invoke("chat_bridge",{method,payload:JSON.stringify(payload),session:window.__PV_CHAT_SESSION}));
 if(!devToken){const r=await fetch("/dev-session",{headers:{"X-Proverka-Client":"devserver"}});devToken=(await r.json()).token;}
 const r=await fetch("/api/"+method,{method:"POST",headers:{"X-Proverka-Session":devToken,"Content-Type":"application/json"},body:JSON.stringify(payload)});
 const j=await r.json();if(!r.ok||j.error)throw Error(j.error||uiTextChat("Ошибка сервера", "Server error"));return j;
}
function confirmUi(title,content,ok=uiTextChat("Подтвердить", "Confirm"),valid=null){
 return new Promise(resolve=>{
  $("modalTitle").textContent=title;$("modalBody").replaceChildren(content);$("modalOk").textContent=ok;
  const dialog=$("modal");
  function end(v){dialog.oncancel=null;dialog.close();resolve(v);}
  $("modalOk").onclick=()=>{if(!valid||valid())end(true);};$("modalCancel").onclick=$("modalClose").onclick=()=>end(false);
  dialog.oncancel=e=>{e.preventDefault();end(false);};dialog.showModal();
 });
}
function askText(title,text,ok){return confirmUi(title,el("p",text),ok);}
function keepDraft(){if(thread)draftMap.set(thread.id,{body:ui.value,refs:refs.slice(),attachments:attachments.slice()});}
function updateButtons(){
 $("send").disabled=busy||!!run||!thread||!!thread.archived||!!thread.detached||(!ui.value.trim()&&!attachments.length);
 $("stop").hidden=!run;$("newChat").disabled=!thread||busy||!!run;
 $("attach").disabled=!thread||busy||!!run||!!thread?.archived||!!thread?.detached;$("mentionButton").disabled=!thread||!!thread?.archived||!!thread?.detached;
 $("mic").disabled=!thread||busy||!!run||(!TAURI||!["windows","setup"].includes(speechMode(stt))&&micState!==1)||!!thread?.archived||!!thread?.detached;
 $("mic").title=speechMode(stt)==="setup"?uiTextChat("Настроить диктовку и выбрать микрофон", "Set up dictation and select a microphone"):speechMode(stt)==="windows"?uiTextChat("Голосовой ввод Windows (Win+H), без сервера приложения", "Windows voice typing (Win+H), without the app server"):micState===1?uiTextChat("Диктовка (Ctrl+M)", "Dictation (Ctrl+M)"):micState===2?(hostPlatform==="windows"?uiTextChat("Микрофон недоступен: защита WebView2 не активна", "Microphone unavailable: WebView2 protection is inactive"):uiTextChat("Микрофон недоступен: защищённый доступ не активен", "Microphone unavailable: protected access is inactive")):uiTextChat("Ожидание защиты микрофона", "Waiting for microphone protection");
 $("forkArchive").hidden=!(thread?.archived||thread?.detached);
 ui.readOnly=!thread||!!(thread.archived||thread.detached);
}
function modeName(mode){return {prepare:uiTextChat("Подготовка к проверке", "Prepare for grading"),review:uiTextChat("Обсуждение результата", "Discuss results"),global:uiTextChat("Свободный диалог", "General chat")}[mode]||uiTextChat("Свободный диалог", "General chat");}
function showContext(){
 $("mode").textContent=modeName(thread?.mode);
 $("refs").replaceChildren(...refs.map((r,i)=>{
  const chip=el("span",null,"chip");chip.append(el("b",r.label||({work:uiTextChat("Работа", "Submission"),assignment:uiTextChat("Задание", "Assignment"),group:uiTextChat("Группа", "Group"),student:uiTextChat("Студент", "Student")}[r.kind]||uiTextChat("Источник", "Source"))+": "+r.id),
  ...((thread?.refs||[]).some(x=>x.kind===r.kind&&x.id===r.id&&x.group===r.group) && thread.mode!=="global"?[el("small",uiTextChat("Контекст диалога", "Chat context"))]:[btn("×",()=>{refs.splice(i,1);showContext();})]));return chip;
 }));
 $("attachments").replaceChildren(...attachments.map(a=>{
  const chip=el("span",null,"chip");chip.append(el("b",a.name||a.label||uiTextChat("Файл", "File")),el("span",a.status==="error"?uiTextChat("Не прочитан", "Could not read"):a.format||""),btn(uiTextChat("Просмотр", "Preview"),async()=>{
   try{const p=await api("chat_attachment_preview",{thread_id:thread.id,id:a.id,attachment_id:a.id}); const d=el("div");if(/^image\/(jpeg|png|webp)$/.test(p.mime||"")&&p.b64){const img=el("img");img.alt=a.name||uiTextChat("Изображение", "Image");img.style.maxWidth="100%";img.src="data:"+p.mime+";base64,"+p.b64;d.append(img);}d.append(el("pre",p.excerpt||p.text||p.preview||(p.notes||[]).join("\n")||uiTextChat("Нет извлечённого текста", "No extracted text")));await confirmUi(uiTextChat("Материал для модели", "Material for the model"),d,uiTextChat("Готово", "Done"));}catch(e){err(e);}
  }),btn("×",async()=>{try{if(a.draft)await api("chat_attach_remove",{thread_id:thread.id,id:a.id,attachment_id:a.id});attachments=attachments.filter(x=>x.id!==a.id);showContext();}catch(e){err(e);}}));return chip;
 }));
 const presets=getPresets();$("presets").replaceChildren(...(presets[thread?.mode]||presets.global).map(s=>btn(s,()=>{ui.setRangeText((ui.value?"\n":"")+s,ui.selectionStart,ui.selectionEnd,"end");ui.focus();updateButtons();})));
 updateButtons();
}
async function action(item,apply){
 const details=el("div");details.append(el("p",item.summary||uiTextChat("Подтвердите действие", "Confirm action")));for(const row of item.rows||[])details.append(el("b",row.label||uiTextChat("Изменение", "Change")),el("pre",uiTextChat("До: ", "Before: ")+String(row.before??"—")+uiTextChat("\nПосле: ", "\nAfter: ")+String(row.after??"—")));
 if(!await confirmUi(item.title||uiTextChat("Предложение", "Suggestion"),details,apply?uiTextChat("Применить", "Apply"):uiTextChat("Отклонить", "Reject")))return;
 await api(apply?"chat_action_confirm":"chat_action_reject",{thread_id:thread.id,action_id:item.action_id,revision:item.revision});
 await selectThread(thread.id,false);msg(apply?uiTextChat("Изменение применено", "Change applied"):uiTextChat("Предложение отклонено", "Suggestion rejected"));
}
async function editProposal(a){
 const box=el("div"),fields={};
 const names={grade:uiTextChat("Оценка", "Grade"),feedback:uiTextChat("Отзыв", "Feedback"),instruction:uiTextChat("Инструкция проверки", "Grading instructions"),title:uiTextChat("Название", "Title"),task:uiTextChat("Условие задания", "Assignment text"),key:uiTextChat("Эталон ответа", "Reference answer")};
 for(const [key,value] of Object.entries(a.values||{})){
  if(!["string","number","boolean"].includes(typeof value))continue;
  const label=el("label",names[key]||key,"form-field");const input=el(typeof value==="string"?"textarea":"input");if(typeof value==="number"){input.type="number";if(key==="grade"){input.min="2";input.max="5";input.step=".01";}}if(typeof value==="boolean"){input.type="checkbox";input.checked=value;}else input.value=String(value);label.append(input);box.append(label);fields[key]=[input,typeof value];
 }
 if(!Object.keys(fields).length)return;
 if(await confirmUi(uiTextChat("Уточнить предложение", "Edit suggestion"),box,uiTextChat("Сформировать новый предпросмотр", "Generate a new preview"))){
  const changes=Object.fromEntries(Object.entries(fields).map(([k,[input,type]])=>[k,type==="number"?Number(input.value):type==="boolean"?input.checked:input.value]));
  await api("chat_action_edit",{thread_id:thread.id,action_id:a.action_id,revision:a.revision,changes});await selectThread(thread.id,false);
 }
}
// Completed messages are immutable until reloaded from the backend. Do not reparse
// every old answer for each streaming update.
let formattedMessages=new WeakMap();
function renderMessage(m){
 const user=m.role==="user", wrap=el("article",null,"message "+(user?"user":"assistant"));
 let rich=null;
 if(!user){rich=formattedMessages.get(m)||ChatMarkdown.render(m);if(m.status==="done")formattedMessages.set(m,rich);}
 wrap.append(el("div",user?uiTextChat("Вы", "You"):uiTextChat("Модель • ", "Model • ")+(m.status==="cancelled"?uiTextChat("Остановлено", "Stopped"):m.status==="error"?uiTextChat("Ошибка", "Error"):uiTextChat("Ответ", "Response")),"who"),rich?.body||el("div",m.body||"", "body"));
 if(m.kind==="assignment_draft"&&m.draft){const d=el("section",null,"proposal");const text=[m.draft.title,uiTextChat("Условие:", "Assignment:"),m.draft.task,uiTextChat("Эталон (для преподавателя):", "Reference answer (instructor only):"),m.draft.key].filter(x=>x!=null).join("\n\n");d.append(el("strong",uiTextChat("Черновик задания · ", "Assignment draft · ")+(m.draft.title||"")),btn(uiTextChat("Открыть", "Open"),()=>confirmUi(uiTextChat("Черновик задания", "Assignment draft"),el("pre",text),uiTextChat("Готово", "Done"))),btn(uiTextChat("Копировать", "Copy"),()=>navigator.clipboard.writeText(text).then(()=>msg(uiTextChat("Черновик скопирован", "Draft copied"))).catch(err)));wrap.append(d);}
 if(m.attachments?.length){const d=el("small",uiTextChat("Вложения: ", "Attachments: ")+m.attachments.map(x=>typeof x==="string"?x:x.name||uiTextChat("Файл", "File")).join(", "));wrap.append(d);}
 if(m.usage){const n=m.usage.tokens_in,t=m.usage.tokens_out; if(n!=null||t!=null)wrap.append(el("small",uiTextChat("Токены: ", "Tokens: ")+(n??"—")+" → "+(t??"—")));}
 if(rich?.details)wrap.append(rich.details);
 for(const a of m.proposals||[]){
  const p=el("section",null,"proposal");p.append(el("strong",a.title||uiTextChat("Предложение", "Suggestion")),el("p",a.summary||""));
  for(const row of a.rows||[]){p.append(el("b",row.label||uiTextChat("Изменение", "Change")),el("pre",uiTextChat("До: ", "Before: ")+String(row.before??"—")+uiTextChat("\nПосле: ", "\nAfter: ")+String(row.after??"—")));}
  if(a.status==="pending"){if(a.values)p.append(btn(uiTextChat("Изменить", "Edit"),()=>editProposal(a).catch(err)));p.append(btn(/отзыв/i.test(a.title||"")?uiTextChat("Вставить в отзыв", "Insert into feedback"):/инструкци/i.test(a.title||"")?uiTextChat("Применить к инструкции", "Apply to instructions"):uiTextChat("Применить", "Apply"),()=>action(a,true).catch(err)),btn(uiTextChat("Отклонить", "Reject"),()=>action(a,false).catch(err)));}
  else p.append(el("small",({applied:uiTextChat("Применено", "Applied"),rejected:uiTextChat("Отклонено", "Rejected"),expired:uiTextChat("Устарело", "Outdated"),superseded:uiTextChat("Заменено новым предложением", "Replaced by a new suggestion"),imported_read_only:uiTextChat("Только чтение", "Read only")})[a.status]||a.status));wrap.append(p);
 }
 const directTransfer=!thread?.archived&&!thread?.detached&&["prepare","review"].includes(thread?.mode)&&!!thread?.owner?.work?.submission_id&&m.id&&m.role==="assistant"&&m.status==="done"&&m.kind==null&&String(m.body||"").trim()&&Array.isArray(m.transfer_targets)&&m.transfer_targets.length>0;
 if(directTransfer){
  const tools=el("div",null,"message-tools");
  const b=btn(thread.mode==="review"?uiTextChat("Вставить в отзыв", "Insert into feedback"):uiTextChat("Применить к инструкции задания", "Apply to assignment instructions"),async()=>{
   if(busy||run)return;b.disabled=true;
   try{const id=thread.id;keepDraft();await api("chat_action_from_message",{thread_id:id,message_id:m.id});await selectThread(id,false);msg(uiTextChat("Предложение подготовлено. Проверьте и подтвердите изменение отдельно.", "Suggestion ready. Review and confirm the change separately."));}
   catch(e){err(e);}finally{b.disabled=false;}
  });
  b.title=uiTextChat("Сначала показать редактируемое предложение; изменение не будет применено автоматически", "Show an editable suggestion first; nothing will be applied automatically.");tools.append(b);wrap.append(tools);
 }
 return wrap;
}
function drawMessages(extra){
 const box=$("messages");const oldScroll=box.scrollHeight-box.scrollTop-box.clientHeight;
 const ms=thread?.messages||[];
 if(!ms.length&&!extra){const div=el("section",null,"chat-empty");div.append(el("h1",uiTextChat("Обсудим работу?", "Discuss a submission?"),"page-title"),el("p",uiTextChat("Чат не выставляет оценки сам. Выберите источники, прикрепите документы или просто напишите вопрос.", "Chat does not assign grades. Choose sources, attach documents or ask a question.")));box.replaceChildren(div);return;}
 box.replaceChildren(...ms.map(renderMessage),...(extra?[renderMessage(extra)]:[]));if(oldScroll<120||extra)box.scrollTop=box.scrollHeight;
}
async function selectThread(id,save=true){
 if(run||busy)return;
 if(id!==thread?.id&&(record||voiceProcessing)){endVoice(true);voiceProcessing=false;}
 if(save)keepDraft();
 const t=await api("chat_history_get",{thread_id:id});thread=t.thread||t;
 const prev=draftMap.get(thread.id),last=[...(thread.messages||[])].reverse().find(m=>m.role==="user");
 ui.value=prev?.body||"";refs=prev?.refs||[...(thread.refs||[])];for(const r of last?.refs||[])if(r.id&&r.status!=="removed"&&!refs.some(x=>x.kind===r.kind&&x.id===r.id&&x.group===r.group))refs.push(r);
 const used=new Set((last?.attachments||[]).map(x=>typeof x==="string"?x:x.id));
 attachments=prev?.attachments||[...(thread.attachments||[])].filter(a=>a.draft||used.has(a.id));
 if(thread.archived||thread.detached)msg(uiTextChat("Архивный диалог: только чтение", "Archived chat: read only"));
 pending=null;drawMessages();showContext();await historyList();
}
async function newThread(mode="global",rs=[]){
 if(run||busy)return;if(record||voiceProcessing){endVoice(true);voiceProcessing=false;}keepDraft();const t=await api("chat_history_new",{mode,refs:rs});thread=t.thread||t;refs=thread.refs||rs;attachments=thread.draft_attachments||[];ui.value="";drawMessages();showContext();await historyList();ui.focus();
}
async function historyList(){
 const j=await api("chat_history_list",{query:$("historyQuery").value});const rows=j.threads||[];
 $("threadList").replaceChildren(...rows.map(t=>{
  const row=el("div",null,"thread"+(t.id===thread?.id?" active":""));const select=btn(t.title||modeName(t.mode),()=>selectThread(t.id).catch(err));select.title=t.title||"";row.append(select,
  btn("✎",async()=>{const name=el("input",null,"input");name.value=t.title||"";name.maxLength=120;if(await confirmUi(uiTextChat("Название диалога", "Chat title"),name,uiTextChat("Сохранить", "Save"))){await api("chat_history_rename",{thread_id:t.id,title:name.value.trim()});await historyList();}}),
  btn("×",async()=>{if(run||busy)return;if(await askText(uiTextChat("Удалить диалог?", "Delete chat?"),uiTextChat("Удаляется история только этого разговора.", "Only the history of this conversation will be deleted."),uiTextChat("Удалить", "Delete"))){await api("chat_history_delete",{thread_id:t.id,confirmed:true});draftMap.delete(t.id);if(t.id===thread?.id)await newThread();else await historyList();}}));return row;
 }));
}
let reviewVoiceOpened=false;
async function openContext(c){
 if(c.section==="review_voice"){
   reviewVoiceOpened=true;
   await ReviewVoice.open(c.ticket,{api,invoke:(bytes,headers)=>TAURI.core.invoke("chat_transcribe",bytes,{headers:{"x-chat-generation":String(window.__PV_CHAT_SESSION),...headers}}).then(JSON.parse),
     openInput:()=>openMicInput(chosenMic()),acknowledgeMic,micProblem,configureStt, releaseTracks, native:!!TAURI});
   return;
 }
 if(c.section==="history"){
  $("history").hidden=false;$("historyToggle").setAttribute("aria-expanded","true");await historyList();return;
 }
 if(c.section==="stt"){await configureStt();return;}
 const mode=c.mode||"global",incoming=c.refs||[];
 const matches=t=>t.mode===mode&&incoming.every(r=>(t.refs||[]).some(x=>x.kind===r.kind&&x.id===r.id&&(!r.group||x.group===r.group)));
 if(thread&&mode==="global")return; // ordinary reopen keeps active conversation
 if(thread&&matches(thread))return;
 const rows=(await api("chat_history_list")).threads||[];
 const same=rows.filter(matches);
 if(same.length){const d=el("div");d.append(el("p",uiTextChat("Можно открыть сохранённый диалог с этим контекстом или создать новый.", "Open a saved chat with this context or start a new one.")));const sel=el("select");let o=el("option",uiTextChat("Новый диалог", "New chat"));o.value="";sel.append(o);for(const t of same){const o=el("option",t.title||uiTextChat("Диалог", "Chat"));o.value=t.id;sel.append(o);}d.append(sel);if(!await confirmUi(uiTextChat("Выберите диалог", "Choose a chat"),d,uiTextChat("Открыть", "Open")))return;if(sel.value){await selectThread(sel.value);return;}}
 else if(thread&&(ui.value.trim()||thread.messages?.length||attachments.length)){if(!await askText(uiTextChat("Новый контекст", "New context"),uiTextChat("Текущий черновик сохранится отдельно. Открыть выбранную работу в новом диалоге?", "Your current draft will be kept separately. Open the selected submission in a new chat?"),uiTextChat("Открыть", "Open")))return;}
 await newThread(mode,incoming);
}
const chatFontFaces=new Map();
async function updateChatFonts(fonts={}) {
  const wanted=new Set(Object.values(fonts));
  for(const [name,state] of chatFontFaces) if(!wanted.has(name)){if(state.face)document.fonts.delete(state.face);chatFontFaces.delete(name);}
  for(const [role,name] of Object.entries(fonts)){
    if(!["ui","head"].includes(role)||typeof name!=="string"||!name||chatFontFaces.has(name))continue;
    const state={};chatFontFaces.set(name,state);
    try {
      const res = TAURI ? await api("theme_font",{role}) : await previewOwner()?.previewChatFont(role);
      if(res.name!==name||!res.b64)continue;
      const face=new FontFace(name,Uint8Array.from(atob(res.b64),c=>c.charCodeAt(0)).buffer);
      await face.load();if(chatFontFaces.get(name)===state){document.fonts.add(face);state.face=face;}
    }catch(_){/* The selected family's local fallback remains available. */}
  }
}
function useShellTheme(t) {
  const key=JSON.stringify(t||null);if(key===lastShell)return;
  lastShell=key;ChatAppearance.apply(t);void updateChatFonts(t?.fonts);
}
async function shellTick(){
 if(!TAURI){
  if(shellBusy)return;shellBusy=true;try{const owner=previewOwner(),s=owner?.PreviewChat?.poll(window);
   useShellTheme(owner?.currentChatTheme?.());setChatSoundSettings(owner?.previewChatSoundSettings?.());
   if(s){setLayout(s.layout);contextQueue.push(...s.contexts);if(contextQueue.length&&!run&&!busy&&!record&&!voiceProcessing&&!ReviewVoice.active()&&!$("modal").open)await openContext(contextQueue.shift());}
  }finally{shellBusy=false;}return;
 }
 if(shellBusy)return;shellBusy=true;
 try{
  const s=await api("shell");
  if(s.platform==="windows")hostPlatform=s.platform;
  if(typeof s.mic_can_remember==="boolean")micCanRemember=s.mic_can_remember;
  if((s.ui_language==="en"||s.ui_language==="ru")&&typeof PVI18n!=="undefined"&&PVI18n.getLanguage()!==s.ui_language)PVI18n.setLanguage(s.ui_language);
  setLayout(s.layout);if(s.close_requested){await closeChat();return;}if(s.probe_isolation)await probeIsolation(s.layout);if(micState!==s.mic_state){micState=s.mic_state??0;updateButtons();if(micState===2&&!["windows","setup"].includes(speechMode(stt))){ $("mic").textContent=uiTextChat("Микрофон недоступен", "Microphone unavailable");msg((hostPlatform==="windows"?uiTextChat("Микрофон недоступен: защита WebView2 не установлена. Можно писать текстом.", "Microphone unavailable: WebView2 protection is not installed. You can still type."):uiTextChat("Микрофон недоступен в этом окне. Можно писать текстом.", "Microphone unavailable in this window. You can still type.")));}else if(micState===1||["windows","setup"].includes(speechMode(stt)))$("mic").textContent=uiTextChat("🎙 Микрофон", "🎙 Microphone");}useShellTheme(s.theme);setChatSoundSettings(s.sound);
  contextQueue.push(...s.contexts||[]); if(contextQueue.length&&!run&&!busy&&!record&&!voiceProcessing&&!ReviewVoice.active()&&!$("modal").open)await openContext(contextQueue.shift());
  if(s.has_drop&&thread&&!thread.archived&&!thread.detached&&!run&&!busy){const r=await api("take_drop",{thread_id:thread.id});await acceptFiles(r.attachments||[]);}
 }catch(e){err(e);}finally{shellBusy=false;}
}
async function send(){
 if(record||voiceProcessing){msg(uiTextChat("Сначала завершите или отмените диктовку.", "Finish or cancel dictation first."));return;}
 if(!thread||thread.archived||thread.detached||run||busy||(!ui.value.trim()&&!attachments.length))return;
 busy=true;updateButtons();
 try{
  const submitted=ui.value;const body=submitted.trim()||uiTextChat("Изучи прикреплённые материалы.", "Review the attached materials.");const ids=attachments.map(a=>a.id);
  const plan=await api("chat_prepare_send",{thread_id:thread.id,body,refs,attachments:ids,forget_refs:true});pending=plan;
  $("model").textContent=(plan.provider||uiTextChat("Модель", "Model"))+" · "+(plan.model||"")+(plan.off_device?uiTextChat(" · Вне ПК", " · Outside this computer"):uiTextChat(" · Локально", " · Local"));
  let confirmed=false,remember=false;
  // Older engines do not return review_required: always show the preview in that case.
  if(plan.review_required!==false){
   const content=el("div"),choice=el("input"),label=el("label"),description=el("p");
   choice.type="checkbox";choice.id="rememberSendScope";choice.checked=false;
   label.htmlFor=choice.id;label.append(choice,document.createTextNode(plan.plain_local?uiTextChat(" Не спрашивать для этой локальной модели в свободных диалогах без источников", " Do not ask again for this local model in general chats without sources"):uiTextChat(" Не спрашивать для этой модели и этих материалов в этом диалоге", " Do not ask again for this model and these materials in this chat")));
   const destination=[plan.provider,plan.model,plan.origin].filter(Boolean).join(" · ");
   description.textContent=plan.plain_local?uiTextChat("Это касается ваших следующих вопросов и истории беседы. Файл, @источник или другая модель потребуют проверки.", "This applies to future questions and chat history. A file, @source or different model will require review."):uiTextChat("Новые вопросы и история с теми же материалами пойдут без этого окна. Новый файл, изменение источника, адреса или модели потребует проверки.", "New questions and history using these materials will be sent without this dialog. A new file or a change to the source, address or model requires review.");
   content.append(el("p",plan.off_device?uiTextChat("Текст уйдёт за пределы ПК. Проверьте, что можно передать.", "Text will leave this computer. Check that you can share it."):uiTextChat("Состав сообщения для локальной модели:", "Content to send to the local model:")),el("strong",destination),el("p",(plan.notes||[]).join("\n")),label,description,el("small",uiTextChat("Вернуть проверку: История → Всегда проверять отправку.", "Restore review under History → Always review before sending.")),el("pre",plan.preview||""));
   if(!await confirmUi(uiTextChat("Перед отправкой", "Before sending"),content,uiTextChat("Отправить", "Send"))){await api("chat_plan_cancel",{plan_id:plan.plan_id}).catch(()=>{});pending=null;return;}
   confirmed=true;remember=choice.checked;
  }
  primeChatAudio();
  const j=await api("chat_send",{plan_id:plan.plan_id,confirm:confirmed,remember_scope:remember});run=j.run_id;if(ui.value===submitted)ui.value="";attachments=attachments.filter(a=>!ids.includes(a.id));pending=null;keepDraft();thread.messages=(thread.messages||[]).concat({role:"user",body});drawMessages({role:"assistant",body:uiTextChat("Ожидание ответа…", "Waiting for response…")});showContext();msg(uiTextChat("Ответ модели", "Model response"));playChatSound("sent");
  pollRun();
 }catch(e){err(e);playChatSound("error");}finally{busy=false;updateButtons();}
}
async function pollRun(){
 const id=run;if(!id)return;
 try{
  const j=await api("chat_run_get",{run_id:id});if(run!==id)return;
  $("tokens").textContent=j.usage?uiTextChat("Токены: ", "Tokens: ")+(j.usage.tokens_in??"—")+" → "+(j.usage.tokens_out??"—"):uiTextChat("Токены: нет фактических данных", "Tokens: no actual usage reported");
  if(j.status==="running"){drawMessages({role:"assistant",body:j.body||uiTextChat("Ожидание ответа…", "Waiting for response…")});setTimeout(pollRun,280);return;}
  // Refresh only the completed conversation, never the active composer.
  // While the model works the user may draft the next message and change @ references.
  const tid=thread.id;const loaded=await api("chat_history_get",{thread_id:tid});
  if(run!==id||thread?.id!==tid)return;thread=loaded.thread||loaded;run=null;pending=null;keepDraft();drawMessages();showContext();
  msg(j.status==="error"?(j.error||uiTextChat("Ошибка модели", "Model error")):j.status==="cancelled"?uiTextChat("Остановлено", "Stopped"):uiTextChat("Ответ готов", "Response ready"));
  if(j.status==="done")playChatSound("finished");else if(j.status==="error")playChatSound("error");
  updateButtons();await historyList().catch(err);
 }catch(e){if(run===id){msg(uiTextChat("Связь с моделью потеряна. Повторная проверка состояния…", "Lost connection to the model. Checking status again…"));setTimeout(pollRun,1600);}}
}
async function acceptFiles(rows){
 attachments.push(...rows);showContext();
 const tid=thread.id;
 for(const a of rows){if(!a.needs_pdf)continue;
  try{
   const out=await api("chat_attachment_pdf_text",{thread_id:tid,attachment_id:a.id});
   if(thread.id===tid){attachments=attachments.map(x=>x.id===a.id?out:x);showContext();}
  }catch(e){msg(uiTextChat("Изолированное чтение PDF недоступно; текст не передан модели", "Confined PDF reading unavailable; no text was sent to the model"));}
 }
}
ui.addEventListener("paste",async e=>{
 const file=[...(e.clipboardData?.items||[])].find(x=>x.kind==="file"&&x.type.startsWith("image/"))?.getAsFile();if(!file||!TAURI||!thread||run||busy)return;
 e.preventDefault();if(file.type!=="image/png"){msg(uiTextChat("Из буфера поддерживается PNG; другие изображения прикрепите скрепкой", "Only PNG is supported from the clipboard; use the attachment button for other images"));return;}try{const j=JSON.parse(await TAURI.core.invoke("chat_paste_image",new Uint8Array(await file.arrayBuffer()),{headers:{"x-thread-id":thread.id,"x-chat-generation":String(window.__PV_CHAT_SESSION)}}));await acceptFiles(j.attachments||[]);}catch(e){err(e);}
});
async function pick(){if(!TAURI){msg(uiTextChat("Выбор файлов доступен в установленной программе", "File selection is available in the installed app"));return;}try{const j=await api("pick_files",{thread_id:thread.id});await acceptFiles(j.attachments||[]);}catch(e){err(e);}}
async function entities(){
 const seq=++querySeq;try{const j=await api("chat_entities_search",{query:$("entityQuery").value});if(seq!==querySeq)return;$("entityList").replaceChildren(...(j.items||[]).map(r=>btn(r.label||r.id,()=>{if(!refs.some(x=>x.kind===r.kind&&x.id===r.id&&x.group===r.group))refs.push(r);$("mentions").hidden=true;ui.focus();showContext();})));}catch(e){err(e);}
}
function openMentions(){$("mentions").hidden=false;$("entityQuery").value="";$("entityQuery").focus();entities();}
function inputField(label,value,type="text"){const l=el("label",label,"form-field"),i=el("input",null,"input");i.type=type;i.value=value;l.append(i);return [l,i];}
// A WebView device ID belongs to this installation/origin. Never export it in a chat,
// send it to the speech provider, or persist the hardware name.
const micPreferenceKey="pv.chat.audio-input.v1";
function chosenMic(){try{return localStorage.getItem(micPreferenceKey)||"";}catch(_){return "";}}
function rememberMic(id){try{if(id)localStorage.setItem(micPreferenceKey,id);else localStorage.removeItem(micPreferenceKey);}catch(_){} }
function micConstraints(id){return {audio:id?{deviceId:{exact:id}}:true,video:false};}
function releaseTracks(stream){for(const track of stream?.getTracks()||[])track.stop();}
async function openMicInput(id){
 const stream=await navigator.mediaDevices.getUserMedia(micConstraints(id));
 // A named input is a strict choice. Refuse ambiguous/broken driver fallback.
 const track=stream.getAudioTracks()[0];
 if(!track||id&&track.getSettings?.().deviceId!==id){releaseTracks(stream);throw new DOMException(uiTextChat("Устройство не подтверждено", "Device not confirmed"),"OverconstrainedError");}return stream;
}
// Only acknowledge while the user-requested input is actually open. A denial,
// a closed dialog or a canceled start cannot turn an opt-in into a saved grant.
async function acknowledgeMic(arm){
 if(arm?.ticket)try{await api("mic_acquired",{ticket:arm.ticket});}
 catch(e){err(uiTextChat("Доступ получен на этот раз, но разрешение не удалось запомнить: ", "Access was granted this time, but the permission could not be saved: ")+e);}
}
function speechMode(s){if(s.mode==="tinyasr")return "tinyasr";if(s.mode==="web")return "web";if(s.mode==="windows")return hostPlatform==="windows"?"windows":"setup";return s.url&&s.model?"api":"setup";}
function micProblem(e){
 const help={NotAllowedError:(hostPlatform==="windows"?uiTextChat("Микрофон не разрешён. Проверьте разрешение окна и Windows → Параметры → Конфиденциальность и безопасность → Микрофон → Разрешить классическим приложениям доступ.", "Microphone access was not granted. Check the app prompt and Windows Settings → Privacy & security → Microphone → Let desktop apps access your microphone."):uiTextChat("Доступ к микрофону не разрешён. Проверьте разрешение приложения и системные настройки конфиденциальности.", "Microphone access was not granted. Check app permissions and system privacy settings.")),SecurityError:(hostPlatform==="windows"?uiTextChat("Доступ к микрофону запрещён настройками Windows или WebView2.", "Microphone access was blocked by Windows or WebView2 settings."):uiTextChat("Операционная система или окно приложения блокирует доступ к микрофону.", "The operating system or app window is blocking microphone access.")),NotFoundError:(hostPlatform==="windows"?uiTextChat("Микрофон не найден. Подключите устройство и проверьте Параметры Windows → Система → Звук → Ввод.", "No microphone found. Connect a device and check Windows Settings → System → Sound → Input."):uiTextChat("Микрофон не найден. Подключите устройство и проверьте вход в настройках звука.", "Microphone not found. Connect a device and check the input selected in your sound settings.")),NotReadableError:uiTextChat("Микрофон занят другим приложением или отключён. Освободите устройство и повторите.", "The microphone is busy or disabled. Make it available and try again."),OverconstrainedError:uiTextChat("Выбранный микрофон больше не доступен. В «Диктовке» выберите другое устройство или системный вход.", "The selected microphone is no longer available. Choose another device or the default input in Dictation."),AbortError:uiTextChat("Подключение микрофона прервано. Проверьте устройство и повторите.", "Microphone connection interrupted. Check the device and try again.")};
 return help[e?.name]||e?.message||String(e);
}
function opt(sel,value,title){const o=el("option",title);o.value=value;sel.append(o);}
async function configureStt(){
 if($("modal").open)return;if(record||voiceProcessing){msg(uiTextChat("Сначала завершите или отмените диктовку.", "Finish or cancel dictation first."));return;}
 if(TAURI){try{stt={...stt,...await api("chat_stt_get")};}catch(e){err(e);return;}}
 const micPref=TAURI&&micCanRemember?await api("mic_permission_get").catch(()=>null):null;
 const prefSection=el("div"),remember=el("input"),rememberLabel=el("label",uiTextChat(" Запомнить разрешение на микрофон на этом компьютере", " Remember microphone permission on this computer"));
 remember.type="checkbox";remember.id="rememberMicPermission";remember.checked=micPref?.remember===true;rememberLabel.prepend(remember);
 if(micPref){prefSection.append(rememberLabel,el("p",uiTextChat("Первый запрос подтвердите в окне приложения. Потом микрофон будет включаться только по вашему нажатию. Чтобы снова спрашивать, снимите галочку и сохраните. Это не разрешение передавать звук; настройки Windows по-прежнему действуют.", "Confirm the first prompt in the app. After that, the microphone only turns on when you click it. Uncheck and save to ask again. This does not allow sending audio; Windows permissions still apply.")));}
 const d=el("div"),modeLabel=el("label",uiTextChat("Как распознавать речь", "Speech recognition method"),"form-field"),select=el("select");select.id="dictationMode";modeLabel.append(select);
 const tiny=ChatTinyAsr.panel(api);
 if(TAURI)opt(select,"tinyasr",uiTextChat("На этом компьютере · TinyASR","On this computer · TinyASR"));opt(select,"api",uiTextChat("Сервис распознавания · диктовка по фразам", "Speech recognition service · phrase-by-phrase dictation"));opt(select,"web",uiTextChat("Web Speech · системный микрофон", "Web Speech · default microphone"));if(hostPlatform==="windows")opt(select,"windows",uiTextChat("Запасной вариант · Win+H", "Fallback · Win+H"));select.value=speechMode(stt)==="setup"?(TAURI?"tinyasr":"api"):speechMode(stt);
 const osHelp=el("p",uiTextChat("Без настройки сервера. Поставьте курсор в поле сообщения и нажмите Win+H. Распознавание выполняет Windows и может использовать интернет (Microsoft). Выберите вход в Параметры Windows → Система → Звук → Ввод. Остановка — кнопкой микрофона на панели Windows.", "No server setup is needed. Focus the message box and press Win+H. Windows recognizes speech and may use the internet (Microsoft). Choose the input under Windows Settings → System → Sound → Input. Stop using the microphone button in the Windows toolbar."));
 const webHelp=el("p",(hostPlatform==="windows"?uiTextChat("Web Speech сам выбирает микрофон и может передавать звук службе браузера; поддерживается не во всех версиях WebView2. Чтобы указать конкретный вход, выберите «Сервис распознавания».", "Web Speech chooses its own microphone and may send audio to the browser’s service. Not all WebView2 versions support it. Choose Speech recognition service to select a specific input."):uiTextChat("Web Speech использует системный микрофон и может передавать звук службе браузера. Поддержка зависит от системы. Чтобы указать вход, выберите «Сервис распознавания».", "Web Speech uses the default microphone and may send audio to the browser’s service. Support varies by system. Choose Speech recognition service to select an input.")));
 const setup=el("div"),devLabel=el("label",uiTextChat("Устройство ввода", "Input device"),"form-field"),devices=el("select"),hint=el("p"),meter=el("meter");devices.id="dictationDevice";hint.id="dictationDeviceStatus";meter.min=0;meter.max=1;meter.value=0;meter.hidden=true;meter.setAttribute("aria-label",uiTextChat("Уровень сигнала микрофона", "Microphone signal level"));hint.setAttribute("role","status");devLabel.append(devices);
 const refresh=btn(uiTextChat("Показать микрофоны", "Show microphones"),e=>probe(false,e)),test=btn(uiTextChat("Проверить микрофон · 3 сек", "Test microphone · 3 sec"),e=>probe(true,e));
 let ended=false,attempt=0,stream=null,ctx=null,timer=0,frame=0,busyProbe=false,listEpoch=0;
 function stopProbe(){attempt++;clearTimeout(timer);cancelAnimationFrame(frame);releaseTracks(stream);stream=null;if(ctx){ctx.close().catch(()=>{});ctx=null;}meter.hidden=true;busyProbe=false;refresh.disabled=test.disabled=false;}
 function safe(){return !ended&&["tinyasr","api"].includes(select.value);}
 async function list(id){
  const epoch=++listEpoch;let found=[];try{found=await navigator.mediaDevices?.enumerateDevices()||[];}catch(_){}if(ended||epoch!==listEpoch)return;
  devices.replaceChildren();opt(devices,"",(hostPlatform==="windows"?uiTextChat("Системный микрофон Windows", "Windows default microphone"):uiTextChat("Системный микрофон", "System default microphone")));
  const inputs=found.filter(e=>e.kind==="audioinput"&&e.deviceId&&e.deviceId!=="default"&&e.deviceId!=="communications");
  for(const [i,e] of inputs.entries()) opt(devices,e.deviceId,e.label||uiTextChat("Микрофон ", "Microphone ")+(i+1));
  if(id&&!inputs.some(e=>e.deviceId===id))opt(devices,id,uiTextChat("Сохранённый микрофон (не виден сейчас)", "Saved microphone (currently unavailable)"));
  devices.value=id;return inputs.length;
 }
 async function probe(level,event){
  if(!event?.isTrusted||event.currentTarget!==(level?test:refresh))return;
  if(!safe()||busyProbe)return;if(!TAURI||micState!==1||!navigator.mediaDevices?.getUserMedia){hint.textContent=uiTextChat("Для проверки нужен доступ к микрофону в установленной программе.", "Testing requires microphone access in the installed app.");return;}
  busyProbe=true;refresh.disabled=test.disabled=true;const id=++attempt;hint.textContent=uiTextChat("Ожидаем разрешение на краткий доступ к микрофону…", "Waiting for permission to briefly access the microphone…");
  try{
   const arm=await api("mic_arm",{action:level?"device-test":"device-list"});if(!safe()||id!==attempt)return;
   const fresh=await openMicInput(level?devices.value:"");
   if(!safe()||id!==attempt){releaseTracks(fresh);return;}stream=fresh;await acknowledgeMic(arm);if(!safe()||id!==attempt)return;
   const name=stream.getAudioTracks()[0]?.label||uiTextChat("Микрофон", "Microphone");const count=await list(devices.value);if(!safe()||id!==attempt)return;
   if(!level){hint.textContent=count?uiTextChat("Список обновлён. Выберите нужный микрофон.", "List updated. Choose a microphone."):uiTextChat("Доступный вход: ", "Available input: ")+name;stopProbe();return;}
   hint.textContent=uiTextChat("Скажите несколько слов: ", "Say a few words: ")+name+uiTextChat(". Звук не записывается и никуда не отправляется.", ". Audio is not recorded or transmitted.");
   const Audio=window.AudioContext||window.webkitAudioContext;
   if(!Audio){stopProbe();hint.textContent=uiTextChat("Устройство открылось: ", "Device opened: ")+name+uiTextChat(". Индикатор уровня недоступен.", ". The level indicator is unavailable.");return;}
   ctx=new Audio();const source=ctx.createMediaStreamSource(stream),analyser=ctx.createAnalyser();analyser.fftSize=256;source.connect(analyser);ctx.resume().catch(()=>{});
   const data=new Uint8Array(analyser.fftSize);let peak=0;meter.hidden=false;
   const sample=()=>{if(!safe()||id!==attempt)return;analyser.getByteTimeDomainData(data);let sum=0;for(const byte of data)sum+=((byte-128)/128)**2;const rms=Math.sqrt(sum/data.length);peak=Math.max(peak,rms);meter.value=Math.min(1,rms*3);frame=requestAnimationFrame(sample);};sample();
   timer=setTimeout(()=>{if(id!==attempt)return;stopProbe();hint.textContent=peak>0.004?uiTextChat("Сигнал получен: ", "Signal detected: ")+name+uiTextChat(". Проверка окончена.", ". Test complete."):(hostPlatform==="windows"?uiTextChat("Микрофон открылся, но сигнал очень тихий. Проверьте выключатель и уровень ввода в Windows.", "The microphone opened but the signal is very quiet. Check the mute switch and input level in Windows."):uiTextChat("Микрофон открылся, но сигнал очень тихий. Проверьте выключатель и уровень ввода.", "The microphone opened but the signal is very quiet. Check the mute switch and input level."));},3000);
  }catch(e){if(id===attempt){stopProbe();hint.textContent=micProblem(e);}}
 }
 opt(devices,"",(hostPlatform==="windows"?uiTextChat("Системный микрофон Windows", "Windows default microphone"):uiTextChat("Системный микрофон", "System default microphone")));if(chosenMic()){opt(devices,chosenMic(),uiTextChat("Сохранённый микрофон", "Saved microphone"));devices.value=chosenMic();}
 const [l1,url]=inputField(uiTextChat("Адрес сервиса распознавания", "Speech service URL"),stt.url||""),[l2,model]=inputField(uiTextChat("Модель распознавания", "Speech recognition model"),stt.model||""),[l3,key]=inputField(uiTextChat("Новый ключ (не показываем сохранённый)", "New key (the saved key is not displayed)"),"","password");url.placeholder="http://127.0.0.1:8000/v1/audio/transcriptions";model.placeholder=uiTextChat("Имя модели на вашем сервере", "Model name on your server");key.placeholder=stt.has_api_key?uiTextChat("Ключ уже задан; оставьте пустым", "Key already set; leave blank"):uiTextChat("Если требуется сервисом", "If required by the service");
 const clearLabel=el("label",uiTextChat(" Удалить сохранённый ключ", " Delete saved key")),clear=el("input");clear.type="checkbox";clearLabel.prepend(clear);
 const clearDelivery=btn(uiTextChat("Сбросить запомненный выбор передачи голоса", "Reset saved voice transmission choice"),()=>{forgetDelivery();clearDelivery.textContent=uiTextChat("Выбор сброшен. При следующей диктовке спросим снова.", "Choice reset. You will be asked next time you dictate.");clearDelivery.disabled=true;});
 const extra=el("details"),validation=el("p");extra.append(el("summary",uiTextChat("Ключ доступа (если нужен)", "Access key (if required)")),l3,clearLabel);validation.setAttribute("role","alert");
 const service=el("div");service.append(l1,l2,extra,validation);setup.append(devLabel,refresh,test,meter,hint,el("p",uiTextChat("Проверка ненадолго включает микрофон, но не сохраняет и не передаёт звук. Для диктовки нужна модель распознавания речи, не обычная текстовая модель.", "The test briefly activates the microphone without saving or transmitting audio. Dictation requires a speech recognition model, not an ordinary text model.")),service);
 function valid(){
  validation.textContent="";if(select.value!=="api")return true;
  const candidate=url.value.trim();let u;try{u=new URL(candidate);}catch(_){}
  if(!u||!candidate.endsWith("/audio/transcriptions")||/[@?#\r\n]/.test(candidate)||!(u.protocol==="https:"||u.protocol==="http:"&&["127.0.0.1","localhost","[::1]"].includes(u.hostname))){
   validation.textContent=uiTextChat("Укажите полный HTTPS-адрес, заканчивающийся на /audio/transcriptions. Для сервера на этом ПК подойдёт HTTP на 127.0.0.1 или localhost.", "Enter a full HTTPS URL ending in /audio/transcriptions. For a service on this computer, HTTP on 127.0.0.1 or localhost is supported.");url.focus();return false;
  }
  if(!model.value.trim()){validation.textContent=uiTextChat("Введите имя модели, которую использует ваш сервис распознавания.", "Enter the name of the model used by your recognition service.");model.focus();return false;}return true;
 }
 function switchMode(){tiny.on(select.value==="tinyasr");stopProbe();osHelp.hidden=select.value!=="windows";webHelp.hidden=select.value!=="web";setup.hidden=!["api","tinyasr"].includes(select.value);service.hidden=select.value!=="api";if(!setup.hidden)list(devices.value);}
 select.onchange=switchMode;devices.onchange=stopProbe;d.append(el("p",uiTextChat("Выберите способ один раз. Нажмите микрофон, говорите и нажмите ещё раз для остановки. Локальный сервис добавляет текст по фразам с небольшой задержкой. Для внешнего сервиса вы выбираете, когда передавать звук.", "Choose a method once. Click the microphone, speak, then click again to stop. A local service adds phrases after a short delay. For an external service, you choose when to send audio.")),modeLabel,tiny.root,osHelp,webHelp,prefSection,setup,clearDelivery);switchMode();
 const leave=()=>{ended=true;stopProbe();tiny.close();};window.addEventListener("pagehide",leave);document.addEventListener("pv-chat-hidden",stopProbe);
 try{if(await confirmUi(uiTextChat("Диктовка и микрофон", "Dictation and microphone"),d,uiTextChat("Сохранить", "Save"),valid)){
   ended=true;stopProbe();const mode=select.value,p={mode,url:mode==="api"?url.value.trim():stt.url,model:mode==="api"?model.value.trim():stt.model};if(mode==="api"&&(clear.checked||key.value))p.api_key=clear.checked?"":key.value;
   const lastScope=speechScope(stt);stt=await api("chat_stt_set",p);if(speechScope(stt)!==lastScope||p.api_key!==undefined)forgetDelivery();if(micPref&&remember.checked!==micPref.remember)await api("mic_permission_set",{remember:remember.checked});if(mode==="tinyasr")tiny.save();if(mode==="api"||mode==="tinyasr")rememberMic(devices.value);msg(uiTextChat("Настройки диктовки сохранены", "Dictation settings saved"));updateButtons();
  }}catch(e){err(e);}finally{leave();window.removeEventListener("pagehide",leave);document.removeEventListener("pv-chat-hidden",stopProbe);key.value="";}
}
// Only the selected receiving endpoint + model (or the explicit system Web Speech
// service) can reuse an opted-in speech choice on this installation.
const speechChoiceKey="pv.chat.voice-delivery.v1";
function speechScope(c){return JSON.stringify(c.mode==="web"?["web"]:[c.mode,c.url,c.model]);}
function savedDelivery(c){try{const p=JSON.parse(localStorage.getItem(speechChoiceKey));return p?.scope===speechScope(c)&&["live","batch"].includes(p.choice)?p.choice:"";}catch(_){return "";}}
function forgetDelivery(){try{localStorage.removeItem(speechChoiceKey);}catch(_){}}
function saveDelivery(c,choice){try{localStorage.setItem(speechChoiceKey,JSON.stringify({scope:speechScope(c),choice}));}catch(_){}}
function loopbackSpeech(c){try{const u=new URL(c.url);return u.hostname==="localhost"||u.hostname==="[::1]"||/^127\.\d+\.\d+\.\d+$/.test(u.hostname)&&u.hostname.split(".").every(n=>+n<=255);}catch(_){return false;}}
async function chooseDelivery(c){
 if(c.mode==="tinyasr")return "batch";
 if(c.mode==="api"&&loopbackSpeech(c))return "live";
 const previous=savedDelivery(c);if(previous)return previous;
 const body=el("div"),remember=el("input"),label=el("label",uiTextChat(" Запомнить мой выбор на этом компьютере", " Remember my choice on this computer"));remember.type="checkbox";remember.id="rememberSpeechChoice";label.prepend(remember);
 const web=c.mode==="web",choice=el("select");choice.id="speechDelivery";
 if(web)body.append(el("p",uiTextChat("Web Speech может сразу отправлять речь службе браузера. Промежуточный текст появится в черновике. Приложение не управляет тем, где система распознаёт речь.", "Web Speech may send speech to the browser service immediately. Interim text appears in your draft. The app does not control where the system recognizes speech.")));
 else{
  body.append(el("p",uiTextChat("Внешний сервис: ", "External service: ")+c.url),el("p",uiTextChat("Модель: ", "Model: ")+c.model),el("p",uiTextChat("В режиме живой диктовки короткие записи отправляются по мере речи, до остановки микрофона. Уже переданный звук отозвать нельзя.", "Live dictation sends short clips as you speak, before the microphone stops. Audio already sent cannot be recalled.")));
  const selectLabel=el("label",uiTextChat("Когда отправлять звук", "When to send audio"),"form-field");opt(choice,"live",uiTextChat("Во время речи, по фрагментам", "While speaking, in short clips"));opt(choice,"batch",uiTextChat("Только после остановки и отдельного подтверждения", "Only after stopping and explicitly confirming"));selectLabel.append(choice);body.append(selectLabel);
 }
 body.append(label,el("p",uiTextChat("Выбор можно сбросить в настройках диктовки. Отмена не включает микрофон.", "Reset this choice in dictation settings. Canceling does not turn on the microphone.")));
 if(!await confirmUi(web?uiTextChat("Передача голоса", "Voice transmission"):uiTextChat("Как распознавать запись?", "How should the recording be transcribed?"),body,web?uiTextChat("Разрешить запись", "Allow recording"):uiTextChat("Начать в выбранном режиме", "Start in selected mode")))return "";
 const chosen=web?"live":choice.value;if(remember.checked)saveDelivery(c,chosen);return chosen;
}
function resetVoiceButton(){$("mic").classList.remove("recording");$("mic").textContent=uiTextChat("🎙 Микрофон", "🎙 Microphone");}
function voiceActive(r){return record===r&&!r.cancel&&r.rev===voiceRev&&thread?.id===r.tid;}
function finishVoice(r,status){
 if(record!==r)return;
 clearTimeout(r.timer);r.writer.close(!!r.speech&&!r.cancel);r.queue.length=0;record=null;voiceProcessing=false;resetVoiceButton();if(status)msg(status);updateButtons();
}
function endVoice(cancel){
 const r=record;if(!r){if(cancel)voiceRev++;return;}
 if(cancel){
  ++voiceRev;if(r.config.mode==="tinyasr"&&r.job)api("tinyasr_cancel_recording",{job:r.job}).catch(()=>{});r.cancel=true;r.queue.length=0;r.capture?.stop(true);try{r.speech?.abort();}catch(_){}
  finishVoice(r,uiTextChat("Диктовка отменена. Распознанные фразы и ваши правки остались в черновике.", "Dictation canceled. Recognized phrases and your edits remain in the draft."));return;
 }
 if(r.stopping)return;
 r.stopping=true;voiceProcessing=true;clearTimeout(r.timer);$("mic").classList.remove("recording");$("mic").textContent=uiTextChat("× Отменить распознавание", "× Cancel recognition");
 msg(uiTextChat("Микрофон выключен. Распознаём окончание…", "Microphone off. Transcribing the final part…"));
 try{if(r.capture)r.capture.stop();else if(r.speech)r.speech.stop();else endVoice(true);}catch(e){endVoice(true);err(micProblem(e));}
}
// Serialize IPC even across a cancelled recording and an immediately opened new one.
let speechRequestTail=Promise.resolve();
async function consumeClips(r){
 if(r.draining||!voiceActive(r))return;
 r.draining=true;
 try{
  while(r.queue.length&&voiceActive(r)){
   const blob=r.queue.shift();
   if(!r.live&&!r.local&&!r.authorized){
    if($("modal").open){finishVoice(r,uiTextChat("Запись удалена без отправки: сначала закройте открытое окно.", "Recording discarded without sending: close the open dialog first."));return;}
    r.authorized=await askText(uiTextChat("Передать запись на распознавание?", "Send recording for transcription?"),uiTextChat("Микрофон уже выключен. Отправить эту запись на ", "The microphone is off. Send this recording to ")+r.config.url+" · "+r.config.model+uiTextChat("? При отмене запись будет удалена без отправки.", "? Canceling discards the recording without sending it."),uiTextChat("Отправить запись", "Send recording"));
    if(!voiceActive(r))return;
    if(!r.authorized){finishVoice(r,uiTextChat("Запись удалена без отправки", "Recording discarded without sending"));return;}
   }
   if(!r.stopping)msg(uiTextChat("Идёт запись. Распознаём фрагмент… Текст появится в черновике.", "Recording. Transcribing a clip… Text will appear in the draft."));
   const request=speechRequestTail.then(async()=>{
    if(!voiceActive(r))return;
    if(r.config.mode==="tinyasr"){
     const pcm=await ChatTinyAsr.pcm(blob);if(!voiceActive(r))return;
     return JSON.parse(await TAURI.core.invoke("chat_transcribe",pcm,{headers:{"x-chat-generation":String(window.__PV_CHAT_SESSION),"x-chat-capture":String(r.epoch),"x-asr-job":String(r.job),"x-stt-mode":"tinyasr","x-stt-language":r.language,"x-stt-mime":"audio/pcm;rate=16000"}}));
    }
    const data=new Uint8Array(await blob.arrayBuffer());if(!voiceActive(r))return;
    return JSON.parse(await TAURI.core.invoke("chat_transcribe",data,{headers:{"x-chat-generation":String(window.__PV_CHAT_SESSION),"x-chat-capture":String(r.epoch),"x-stt-url":r.config.url,"x-stt-model":r.config.model,"x-stt-mime":blob.type,"x-stt-consent":r.authorized?"yes":"no"}}));
   });
   speechRequestTail=request.then(()=>{},()=>{});const result=await request;
   if(!voiceActive(r))return;
   if(result?.text?.trim()){r.writer.insert(result.text);r.count++;}
   if(!r.stopping)msg(uiTextChat("Идёт запись. ", "Recording. ")+(r.count?uiTextChat("Текст добавляется по фразам.", "Text is added phrase by phrase."):uiTextChat("Ждём следующую фразу.", "Waiting for the next phrase."))+uiTextChat(" Esc — отменить.", " Esc to cancel."));
  }
 }catch(e){if(voiceActive(r)){endVoice(true);err(uiTextChat("Ошибка распознавания: ", "Recognition error: ")+(r.config.mode==="tinyasr"?ChatTinyAsr.problem(e):(e.message||e))+uiTextChat(". Уже распознанный текст сохранён в поле.", ". Text already recognized stays in the message field."));}return;}
 finally{r.draining=false;}
 if(voiceActive(r)&&r.finished)finishVoice(r,r.limit?uiTextChat("Запись остановлена: сервис не успевал за диктовкой. Все принятые фрагменты обработаны.", "Recording stopped: the service could not keep up. All accepted clips were processed."):r.count?uiTextChat("Расшифровка готова", "Transcription ready"):uiTextChat("Речь не распознана. Проверьте микрофон и повторите.", "No speech recognized. Check the microphone and try again."));
}
async function mic(event){
 // Sample the real, specific user control synchronously. An awaited IPC /
 // consent dialog can legitimately lose transient browser user activation.
 const action=event?.isTrusted&&(event.type==="click"&&event.currentTarget===$("mic")?"record-button":event.type==="keydown"&&event.ctrlKey&&event.code==="KeyM"&&event.currentTarget===document?"record-shortcut":"");
 if(!action)return;
 if(!thread||thread.archived||thread.detached||run||busy||$("modal").open)return;
 if(record){endVoice(record.stopping||!(record.capture||record.speech));return;}
 if(!TAURI){msg(uiTextChat("Диктовка доступна в установленном приложении", "Dictation is available in the installed app"));return;}
 if(speechMode(stt)==="setup"){await configureStt();return;}
 if(speechMode(stt)==="windows"){
  const ok=await askText(uiTextChat("Голосовой ввод Windows", "Windows voice typing"),uiTextChat("Сейчас приложение не записывает звук. Нажмите «Перейти к вводу», затем Win+H и говорите в микрофон, выбранный в Windows. Система распознаёт речь и может использовать сервис Microsoft. Полученный текст останется в черновике до вашей отправки.", "The app is not recording audio. Click Start typing, then press Win+H and speak into the microphone selected in Windows. Recognition runs in the system and may use Microsoft’s service. Text stays in your draft until you send it."),uiTextChat("Перейти к вводу", "Start typing"));
  if(ok){ui.focus();msg(uiTextChat("Нажмите Win+H для диктовки. Остановить — микрофоном на панели Windows.", "Press Win+H to dictate. Stop using the microphone on the Windows toolbar."));}return;
 }
 if(micState!==1){msg((hostPlatform==="windows"?uiTextChat("Защищённый доступ WebView2 не активен. Можно выбрать голосовой ввод Windows (Win+H).", "Protected WebView2 access is inactive. You can use Windows voice typing (Win+H)."):uiTextChat("Защищённый доступ к микрофону недоступен. Можно вводить текст.", "Protected microphone access is unavailable. You can still type.")));return;}
 const tid=thread.id,config={...stt};
 if(config.mode==="web"&&!(window.SpeechRecognition||window.webkitSpeechRecognition)){msg((hostPlatform==="windows"?uiTextChat("Web Speech недоступен в этом окне. В «Диктовке» выберите сервис распознавания или Win+H.", "Web Speech is unavailable in this window. Choose a recognition service or Win+H under Dictation."):uiTextChat("Web Speech недоступен в этом окне. В «Диктовке» выберите сервис распознавания.", "Web Speech is unavailable in this window. Choose a recognition service in Dictation.")));return;}
 if(config.mode==="tinyasr"){
  try{const state=await api("tinyasr_status");if(thread?.id!==tid||record||run||busy||thread.archived||thread.detached)return;
   if(!state.ready||state.busy){await configureStt();return;}
  }catch(e){err(ChatTinyAsr.problem(e));return;}
 }
 const delivery=await chooseDelivery(config);
 if(!delivery||record||thread?.id!==tid||run||busy||thread.archived||thread.detached)return;
 const local=config.mode==="tinyasr"||config.mode==="api"&&loopbackSpeech(config);
 const r={tid,config,language:config.mode==="tinyasr"?ChatTinyAsr.language():"",rev:++voiceRev,live:delivery==="live",authorized:!local&&delivery==="live",local,queue:[],count:0,writer:ChatDictation.editor(ui,()=>ui.oninput())};
 record=r;$("mic").classList.add("recording");$("mic").textContent=uiTextChat("■ Завершить", "■ Finish");msg(uiTextChat("Запрос микрофона…", "Requesting microphone…"));
 try{
  const arm=await api("mic_arm",{action});if(!voiceActive(r))return;r.epoch=arm.capture_epoch;r.job=arm.asr_job;
  if(config.mode==="web"){
   const Speech=window.SpeechRecognition||window.webkitSpeechRecognition,sr=r.speech=new Speech();
   sr.lang=typeof PVI18n==="undefined"?"ru-RU":PVI18n.locale();sr.continuous=true;sr.interimResults=true;
   sr.onaudiostart=()=>{if(voiceActive(r))acknowledgeMic(arm);};
   sr.onresult=e=>{if(voiceActive(r))r.writer.speech(e);};
   sr.onerror=e=>{if(voiceActive(r)){endVoice(true);err(uiTextChat("Web Speech недоступен: ", "Web Speech is unavailable: ")+e.error+(hostPlatform==="windows"?uiTextChat(". Попробуйте Win+H или сервис распознавания.", ". Try Win+H or a recognition service."):uiTextChat(". Выберите сервис распознавания в настройках диктовки.", ". Choose a recognition service in dictation settings.")));}};
   sr.onend=()=>{if(voiceActive(r))finishVoice(r,uiTextChat("Диктовка завершена. Распознанный текст остаётся в черновике.", "Dictation finished. Recognized text stays in your draft."));};sr.start();
  }else{
   if(!navigator.mediaDevices?.getUserMedia||!window.MediaRecorder)throw Error(uiTextChat("Микрофон недоступен в этом WebView", "Microphone unavailable in this WebView"));
   const stream=await openMicInput(chosenMic());if(!voiceActive(r)){releaseTracks(stream);return;}
   const mime=["audio/webm;codecs=opus","audio/ogg;codecs=opus","audio/mp4"].find(m=>MediaRecorder.isTypeSupported(m));
   if(!mime){releaseTracks(stream);throw Error(uiTextChat("Нет поддерживаемого аудиокодека", "No supported audio codec"));}
   for(const track of stream.getAudioTracks())track.addEventListener("ended",()=>{
    if(voiceActive(r)&&!r.stopping){endVoice(true);msg(uiTextChat("Микрофон отключён во время записи. Новых отправок не будет. Уже распознанный текст остаётся в черновике.", "Microphone disconnected during recording. Nothing else will be sent. Recognized text stays in your draft."));}
   },{once:true});
   r.capture=ChatDictation.capture(stream,mime,r.live,{
    enqueue(blob){if(voiceActive(r)){r.queue.push(blob);consumeClips(r);}},
    hasRoom(){return r.queue.length<3;},
    full(){r.limit=true;r.stopping=true;voiceProcessing=true;$("mic").classList.remove("recording");$("mic").textContent=uiTextChat("× Отменить распознавание", "× Cancel recognition");msg(uiTextChat("Сервис не успевает: микрофон выключен, заканчиваем оставшиеся фрагменты.", "The service cannot keep up. The microphone is off while remaining clips finish."));},
    done(){r.finished=true;consumeClips(r);},
    error(message){if(voiceActive(r)){endVoice(true);err(message);}}
   });
   acknowledgeMic(arm);
  }
  r.timer=setTimeout(()=>{if(voiceActive(r))endVoice(false);},ChatDictation.maxMs);
  msg(r.config.mode==="tinyasr"?uiTextChat("Идёт запись на этом компьютере. Нажмите ещё раз для распознавания. Esc отменяет запись.","Recording on this computer. Click again to transcribe. Esc cancels recording."):r.live?uiTextChat("Идёт запись. Текст появится по мере распознавания. Esc — отменить.", "Recording. Text will appear as it is recognized. Esc to cancel."):uiTextChat("Идёт запись. Звук не будет отправлен до остановки и подтверждения.", "Recording. Audio will not be sent until you stop and confirm."));
 }catch(e){if(voiceActive(r)){endVoice(true);err(micProblem(e));}}
}
async function closeChat(){ReviewVoice.cancel();if(chatLayout==="docked")return backToApp();endVoice(true);if(run)try{await api("chat_cancel",{run_id:run});}catch(_){}if(TAURI)await api("close");else window.close();}
ui.oninput=()=>{keepDraft();updateButtons();if(!run)$("tokens").textContent="≈ "+Math.ceil(ui.value.length/3)+uiTextChat(" токенов в тексте (без источников)", " tokens in the text (excluding sources)");};ui.addEventListener("keydown",e=>{if(e.key==="@"&&!e.isComposing){e.preventDefault();openMentions();}});
$("send").onclick=send;$("stop").onclick=()=>{if(run)api("chat_cancel",{run_id:run}).then(()=>msg(uiTextChat("Останавливаем…", "Stopping…"))).catch(err);};
$("forkArchive").onclick=async()=>{if(!thread||(!thread.archived&&!thread.detached)||run||busy)return;const d=el("div");const checkbox=el("input");checkbox.type="checkbox";const lab=el("label",uiTextChat(" Скопировать только тексты прежних сообщений", " Copy only previous message text"));lab.prepend(checkbox);d.append(el("p",uiTextChat("Будет открыт новый свободный диалог. Источники и вложения не наследуются. Добавьте их вручную через @.", "A new general chat will open. It will not inherit sources or attachments. Add them manually using @.")),lab);if(!await confirmUi(uiTextChat("Продолжить архивный диалог", "Continue archived chat"),d,uiTextChat("Создать новый", "Create new")))return;try{const t=await api("chat_history_fork",{thread_id:thread.id,mode:"global",refs:[],copy_messages:checkbox.checked,confirmed:true});await selectThread(t.id||t.thread?.id);msg(uiTextChat("Новый диалог создан; выберите источники при необходимости.", "New chat created. Select sources if needed."));}catch(e){err(e);}};
$("newChat").onclick=()=>newThread().catch(err);$("historyToggle").onclick=()=>{$("history").hidden=!$("history").hidden;$("historyToggle").setAttribute("aria-expanded",String(!$("history").hidden));historyList().catch(err);};$("historyClose").onclick=()=>{$("history").hidden=true;$("historyToggle").setAttribute("aria-expanded","false");};
$("historyQuery").oninput=()=>historyList().catch(err);$("presetsToggle").onclick=()=>{$("presets").hidden=!$("presets").hidden;};
$("clearHistory").onclick=async()=>{if(run||busy)return;if(await askText(uiTextChat("Очистить историю?", "Clear history?"),uiTextChat("Все сохранённые диалоги будут удалены.", "All saved chats will be deleted."),uiTextChat("Очистить", "Clear"))){await api("chat_history_clear",{confirmed:true});draftMap.clear();await newThread();}};
$("resetSendReview").onclick=async()=>{try{await api("chat_send_trust_reset");msg(uiTextChat("Теперь состав запроса показывается перед каждой отправкой.", "Requests will now be shown before each send."));$("resetSendStatus").textContent=uiTextChat("Проверка включена для всех отправок.", "Review enabled for all messages.");}catch(e){err(e);}};
$("retention").onchange=()=>api("chat_prefs_set",{retention_days:+$("retention").value}).catch(err);$("exportChat").onclick=async()=>{if(!TAURI){msg(uiTextChat("Экспорт доступен в программе", "Export is available in the installed app"));return;}const format=$("exportFormat").value,d=el("div"),check=el("input");check.type="checkbox";const lab=el("label",uiTextChat(" Включить оригиналы прикреплённых файлов", " Include original attached files"));lab.prepend(check);d.append(el("p",uiTextChat("История может содержать персональные данные.", "Chat history may contain personal data.")));if(format==="json")d.append(lab);if(!await confirmUi(uiTextChat("Экспорт диалога", "Export chat"),d,uiTextChat("Выбрать файл", "Choose file")))return;try{const r=await api("pick_export",{thread_id:thread.id,format,include_files:check.checked});if(r&&Object.keys(r).length)msg(uiTextChat("Экспорт завершён", "Export complete"));}catch(e){err(e);}};
$("importChat").onclick=async()=>{if(run||busy||!TAURI)return;try{const p=await api("pick_import");if(!p.preview_token)return;const d=el("div");d.append(el("p",uiTextChat("Диалогов в архиве: ", "Chats in archive: ")+p.count));const mode=el("select");for(const [v,t] of [["merge",uiTextChat("Добавить к истории", "Add to history")],["replace",uiTextChat("Заменить всю историю", "Replace all history")]]){const o=el("option",t);o.value=v;mode.append(o);}d.append(mode);if(await confirmUi(uiTextChat("Импорт истории", "Import history"),d,uiTextChat("Импортировать", "Import"))){if(mode.value==="replace"&&!await askText(uiTextChat("Заменить всю историю?", "Replace all history?"),uiTextChat("Существующие диалоги будут удалены.", "Existing chats will be deleted."),uiTextChat("Заменить", "Replace")))return;const r=await api("confirm_import",{preview_token:p.preview_token,mode:mode.value,confirmed:true});await historyList();await newThread();msg(uiTextChat("Импортировано: ", "Imported: ")+r.imported);}}catch(e){err(e);}};
$("attach").onclick=pick;$("mentionButton").onclick=openMentions;$("entityQuery").oninput=entities;$("sttSettings").onclick=configureStt;$("mic").onclick=mic;
document.addEventListener("keydown",e=>{if(ReviewVoice.active()||e.isComposing||e.repeat)return;if((e.ctrlKey||e.metaKey)&&e.key==="Enter"&&!$("modal").open){e.preventDefault();send();}else if((e.ctrlKey||e.metaKey)&&e.code==="KeyM"&&!$("modal").open){e.preventDefault();mic(e);}else if(e.key==="Escape"&&!$("modal").open){e.preventDefault();if(record)endVoice(true);else if(voiceProcessing){++voiceRev;voiceProcessing=false;msg(uiTextChat("Результат распознавания будет отброшен", "Recognition result will be discarded"));}else if(!$("mentions").hidden)$("mentions").hidden=true;else if(!$("history").hidden)$("history").hidden=true;else closeChat();}});
if(TAURI)Object.defineProperty(window,"PvChatHost",{value:Object.freeze({
 close:()=>closeChat().catch(err),cancelReviewVoice:ticket=>ReviewVoice.cancel(ticket),hidden:()=>{ReviewVoice.cancel();endVoice(true);document.dispatchEvent(new Event("pv-chat-hidden"));}
})});
window.addEventListener("pv-languagechange",()=>{
 // Repaint authored labels without replacing the composer, replaying a message or interrupting capture.
 formattedMessages=new WeakMap();
 if(chatLayout)setLayout(chatLayout,true);
 if(thread){showContext();if(!run&&!busy&&!$("modal").open)drawMessages();}
});
window.addEventListener("pagehide",()=>{ReviewVoice.cancel();endVoice(true);});
(async()=>{try{
 const p=await api("chat_prefs_get");
 if(TAURI)stt={...stt,...await api("chat_stt_get")};
 $("retention").value=String(p.retention_days??90);
 const saved=previewOwner()?.PreviewChat?.boot(window);
 if(saved){draftMap=new Map(saved.drafts);await selectThread(saved.id);$("historyQuery").value=saved.query;$("presets").hidden=!saved.presets;
  $("history").hidden=!saved.history;$("historyToggle").setAttribute("aria-expanded",String(saved.history));if(saved.history)await historyList();
  $("messages").scrollTop=saved.scroll;ui.setSelectionRange(saved.start,saved.end);
 }else{
  const list=await api("chat_history_list");const globalThread=list.threads?.find(t=>t.mode==="global");if(globalThread)await selectThread(globalThread.id);
  if(!TAURI){const c=new URLSearchParams(location.search).get("context");if(c)await openContext(JSON.parse(c));}
 }
 await shellTick();if(!thread&&!reviewVoiceOpened)await newThread();if(!$("modal").open&&$("history").hidden)ui.focus();setInterval(shellTick,650);
}catch(e){err(e);}})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextChat(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
