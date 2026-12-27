// Local, observational checks. This dialog does not save a grade.
export function lateProposal({due,submitted,base,grace_hours=0,mode="max",max=3,per_day=.5,half=true,enabled}){
  if(!enabled || !Number.isFinite(base) || !due || !submitted)return null;
  const seconds=Math.max(0,submitted-due-Math.max(0,Number(grace_hours)||0)*3600);
  if(!seconds)return null;
  const days=Math.ceil(seconds/86400);
  const penalty=mode==="per_day"?days*Math.min(3,Math.max(.5,Number(per_day)||.5)):0;
  let proposed=mode==="per_day"?base-penalty:Math.min(base,Math.min(5,Math.max(2,Number(max)||3)));
  proposed=Math.max(2,Math.min(base,Math.round(proposed*(half?2:1))/(half?2:1)));
  return {seconds,days,penalty,proposed};
}
const el=(tag,text,cls)=>{const n=document.createElement(tag);if(text!=null)n.textContent=String(text);if(cls)n.className=cls;return n;};
const maxFiles=30;
async function pdfFacts(api,path){
  const m=await api("doc_view",{path});
  if(m.kind!=="pdf" || !m.b64)throw Error("PDF");
  const lib=await import("../../vendor/pdf.min.js");
  lib.GlobalWorkerOptions.workerSrc=new URL("../../vendor/pdf.worker.min.js",import.meta.url).href;
  const bytes=Uint8Array.from(atob(m.b64),c=>c.charCodeAt(0));
  const loading=lib.getDocument({data:bytes,isEvalSupported:false});
  try{
    const doc=await loading.promise, n=Math.min(35,doc.numPages);
    let textPages=0,drawnSizes=new Map();
    for(let i=1;i<=n;i++){
      const p=await doc.getPage(i);
      const tc=await p.getTextContent();
      const items=tc.items.filter(it=>it.str?.trim() && it.transform);
      if(items.length)textPages++;
      for(const it of items){
        const scale=Math.hypot(it.transform[2],it.transform[3]);
        if(Number.isFinite(scale)&&scale>0&&scale<=300){
          const pt=(Math.round(scale*10)/10);
          drawnSizes.set(pt,(drawnSizes.get(pt)||0)+it.str.length);
        }
      }
      p.cleanup();
    }
    return {pages:doc.numPages,sampled:n,textPages,sizes:[...drawnSizes.entries()].sort((a,b)=>b[1]-a[1]).slice(0,6)};
  }finally{await loading.destroy().catch(()=>{});}
}
function field(name,type,value){
  const label=el("label",null,"field"),title=el("span",name),input=el(type==="textarea"?"textarea":"input");
  input.className="input";if(type!=="textarea")input.type=type;if(value!=null)input.value=String(value);
  label.append(title,input);return [label,input];
}
function dialog(title,mount,t){
  const veil=el("div",null,"modal-veil");
  const modal=el("div",null,"modal");
  Object.assign(modal.style,{width:"min(780px,100%)",maxHeight:"90vh"});
  modal.setAttribute("role","dialog");modal.setAttribute("aria-modal","true");modal.setAttribute("aria-label",title);
  const head=el("div",null,"modal-head"),closeBtn=el("button",t("Закрыть","Close"),"btn ghost sm");closeBtn.type="button";
  head.append(el("h2",title),closeBtn);
  const body=el("div",null,"modal-body");Object.assign(body.style,{maxHeight:"74vh",overflow:"auto",minWidth:"0",overflowWrap:"anywhere"});
  modal.append(head,body);veil.append(modal);
  let live=true;
  const close=mount(veil,{initial:"button",onEscape:()=>finish()});
  const finish=()=>{live=false;close();};closeBtn.onclick=finish;
  veil.addEventListener("click",e=>{if(e.target===veil)finish();});
  return {body,finish,live:()=>live};
}

export async function openDocumentReview({id,w,api,t,mount,settings,saveSettings,prepareManualGrade,showQuote,locked}){
  const d=dialog(t("Проверка оформления и полноты","Document and completeness checks"),mount,t),body=d.body;
  body.append(el("p",t("Локальная сверка исходных файлов, без обращения к модели. Отсутствие найденного признака не доказывает нарушение. Оценки меняются только через карточку преподавателя.","Local inspection of original files without sending anything to a model. An undetected feature is not proof of a violation. Grades only change through the instructor’s grade card."),"small muted"));
  const status=el("p",t("Читаю исходные данные…","Reading source files…"),"small muted");status.setAttribute("role","status");body.append(status);
  let data;
  try {data=await api("document_review",{id});}catch(e){if(d.live())status.textContent=String(e);return;}
  if(!d.live())return;status.remove();
  const cfg=data.config||{},st=settings().document_review||{},late=st.late||{};
  const form=el("details");form.open=true;form.append(el("summary",t("Настроить чек-лист задания","Configure the assignment checklist")));
  const layout=el("div",null,"card pad");Object.assign(layout.style,{margin:"8px 0",display:"grid",gap:"10px"});
  const [sections,s]=field(t("Обязательные заголовки: один пункт на строку, варианты через |","Required headings: one item per line, alternatives separated by |"),"textarea",(cfg.sections||[]).join("\n"));
  s.rows=5;s.maxLength=5000;s.placeholder=t("Введение|Introduction\nХод работы\nВывод|Заключение|Conclusion","Introduction\nMethods\nConclusion");
  const [font,f]=field(t("Ожидаемый шрифт (необязательно)","Expected font (optional)"),"text",cfg.font||"");f.maxLength=80;
  const [size,z]=field(t("Ожидаемый размер, пт (необязательно)","Expected size, pt (optional)"),"number",cfg.size||"");
  z.min="1";z.max="100";z.step=".5";
  const [margin,m]=field(t("Минимальные поля Word, мм (необязательно)","Minimum Word margins, mm (optional)"),"number",cfg.margin||"");
  m.min="0";m.max="100";m.step=".5";
  const [minWords,mw]=field(t("Минимум извлечённых слов (необязательно)","Minimum extracted words (optional)"),"number",cfg.min_words||"");
  mw.min="1";mw.max="1000000";
  const [minPages,mp]=field(t("Минимум страниц PDF (необязательно)","Minimum PDF pages (optional)"),"number",cfg.min_pages||"");mp.min="1";mp.max="10000";
  const save=el("button",t("Сохранить чек-лист и обновить","Save checklist and refresh"),"btn primary sm");
  layout.append(sections,font,size,margin,minWords,minPages,save);
  form.append(layout);body.append(form);
  if(locked()){save.disabled=true;}
  save.onclick=async()=>{
    if(![z,m,mw,mp].every(x=>x.reportValidity()))return;
    const profiles=(settings().document_review?.profiles||[]).filter(x=>x.assignment_id!==cfg.assignment_id);
    profiles.push({assignment_id:cfg.assignment_id,sections:s.value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean).slice(0,40),font:f.value.trim().slice(0,80),size:+z.value||0,margin:+m.value||0,min_words:+mw.value||0,min_pages:+mp.value||0});
    save.disabled=true;
    if(await saveSettings({document_review:{profiles}})){d.finish();openDocumentReview({id,w,api,t,mount,settings,saveSettings,prepareManualGrade,showQuote,locked});}
    else save.disabled=false;
  };
  const observations=el("section");
  observations.append(el("h3",t("Наблюдения","Observations")));
  const row=(name,value,note)=>{
    const card=el("div",null,"card pad");card.style.margin="8px 0";card.append(el("b",name),el("div",value));if(note)card.append(el("small",note,"muted"));observations.append(card);return card;
  };
  row(t("Объём извлечённого текста","Extracted text length"),data.words+" "+t("слов","words")+" · "+data.lines+" "+t("непустых строк","nonempty lines"),
    data.limited?t("Есть изображения, дополнительные материалы или ограничения извлечения. Реальный объём может отличаться.","Images, additional material or extraction limits are present. Actual length may differ."):cfg.min_words&&data.words<cfg.min_words?t("Меньше заданного порога: сверить содержание.","Below the configured minimum: review the content."):t("Это число слов извлечённого текста, не доля выполненных пунктов.","This is a count of extracted words, not the share of tasks completed."));
  row(t("Титульный лист / начало работы","Title page / opening"),data.title_markers?.length?data.title_markers.join(", "):t("Явные слова в начале не найдены","No explicit marker words found in the opening"),data.title_only_candidate?t("Текст похож на короткую титульную страницу. Проверьте, есть ли содержание дальше.","The short extracted text resembles a title page. Check whether there is subsequent content."):t("Наличие и правильность титульного листа нужно сверить в оригинале.","Verify the presence and correctness of a title page against the original."));
  if(data.visual)row(t("Изображения / сканы","Images / scans"),t("Есть визуальные материалы или распознавание","Visual material or transcription is present"),t("Скан и работа со скриншотами не являются пустыми; текст может быть неполным.","Scans and screenshot-based work are not treated as empty; extracted text may be incomplete."));
  else if(data.words===0)row(t("Пустота","Empty content"),t("Текстовое содержимое не извлечено","No text content extracted"),t("Проверьте доступность и содержимое исходного файла.","Review the original file and its accessibility."));
  const checks=el("ul");
  for(const item of data.checklist||[]){
    const li=el("li",item.name+" — "+(item.found?t("найден заголовок","heading found"):t("не найден точный заголовок; нужна сверка","exact heading not located; review needed")));
    if(item.quote&&item.quote.length>=6){const b=el("button",t("Показать","Locate"),"btn ghost sm");b.onclick=()=>{d.finish();showQuote(item.quote);};li.append(" ",b);}checks.append(li);
  }
  if(checks.children.length)observations.append(el("h3",t("Обязательные разделы","Required sections")),checks);
  const hints=el("ul");
  for(const x of data.repeats||[]){
    const li=el("li",t("Повтор строки (","Repeated line (")+x.count+"): "+x.quote);hints.append(li);
  }
  for(const x of data.placeholders||[]){hints.append(el("li",x.quote||x.note));}
  if(hints.children.length){observations.append(el("h3",t("Заглушки и повторы — проверить вручную","Placeholders and repetition — review manually")),hints,el("p",t("Это наблюдаемые фрагменты, не доказательство происхождения текста, «водности» или ошибки факта.","These are observable excerpts, not proof of authorship, filler or factual error."),"small muted"));}
  body.append(observations);
  const paths=[...new Set([w.path,...(w.source_paths||[])].filter(Boolean))].slice(0,maxFiles);
  for(const file of data.files||[]){
    if(!d.live())return;
    const card=row(file.name,file.kind,t("Неизвестный параметр не считается несоответствием.","Unknown attributes are never counted as violations."));
    if(file.kind==="docx"){
      const list=el("ul");
      const fonts=(file.fonts||[]).map(x=>x.name+" ("+x.chars+")").join(", ");
      const sizes=(file.sizes||[]).map(x=>x.pt+" pt ("+x.chars+")").join(", ");
      list.append(el("li",t("Явно записанные шрифты (символы): ","Explicit font declarations (characters): ")+(fonts||"—")),
        el("li",t("Явно записанные размеры: ","Explicit text sizes: ")+(sizes||"—")),
        el("li",t("Шрифт/размер не разрешены напрямую для символов: ","Characters without direct font/size declarations: ")+file.unknown_font_chars+" / "+file.unknown_size_chars),
        el("li",t("Общие значения по умолчанию в XML: ","XML document defaults: ")+(file.default_font||"—")+" / "+(file.default_size||"—")),
        el("li",t("Число абзацев XML: ","XML paragraph count: ")+file.paragraphs+" · "+t("реальное число страниц Word неизвестно","actual Word page count unknown")));
      for(const [i,mar] of (file.sections||[]).entries()){
        const edge=[mar.left,mar.right,mar.top,mar.bottom];
        list.append(el("li",t("Раздел ","Section ")+(i+1)+" · "+t("слева/справа/сверху/снизу, мм: ","left/right/top/bottom, mm: ")+edge.map(v=>v??"—").join(" / ")));
        if(cfg.margin&&edge.some(v=>v!=null&&v<cfg.margin))list.append(el("li",t("Есть явно заданное поле меньше порога — сверить оформление.","A declared margin is below the configured minimum — review the layout."),"review"));
      }
      if(cfg.font&&(file.fonts||[]).some(a=>a.name.toLowerCase()!==cfg.font.toLowerCase()))list.append(el("li",t("Есть другие явные шрифты. Заголовки и стили могут быть допустимы.","Other explicit fonts appear; heading styles may be legitimate."),"review"));
      if(cfg.size&&(file.sizes||[]).some(a=>Math.abs(a.pt-cfg.size)>.1))list.append(el("li",t("Есть отличающиеся явные размеры. Сверить роль соответствующего текста.","Other explicit sizes appear. Review the role of the relevant text."),"review"));
      card.append(list,el("p",t("Наследование стилей, подстановка шрифтов, переносы строк и напечатанные страницы не вычисляются.","Style inheritance, font substitution, line breaking and printed pagination are not calculated."),"small muted"));
    }else if(file.kind==="pdf"){
      const note=el("p",t("Читаю страницы PDF…","Reading PDF pages…"),"small muted");note.setAttribute("role","status");card.append(note);
      // Only a registered path supplied by the work card; no network or new file.
      try{const facts=await pdfFacts(api,paths[file.index]);if(!d.live())return;
        note.textContent=t("Страниц: ","Pages: ")+facts.pages+" · "+t("страниц с извлекаемым текстом: ","pages with extractable text: ")+facts.textPages+"/"+facts.sampled;
        if(cfg.min_pages&&facts.pages<cfg.min_pages)card.append(el("p",t("Число страниц меньше заданного порога — сверить задание.","Page count below the configured minimum — review the assignment."),"review"));
        if(facts.sizes.length)card.append(el("p",t("Наблюдаемые масштабы текста в PDF (не размер стиля Word): ","Observed PDF text scales (not Word font sizes): ")+facts.sizes.map(([size,count])=>size+" ("+count+")").join(", "),"small"));
        card.append(el("p",t("Точные исходные шрифты и поля в PDF не установлены; геометрия изображений и сканов не доказывает их отсутствие.","Exact original fonts and author-set margins are unknown in PDF; image geometry or scans cannot establish their absence."),"small muted"));
      }catch{if(d.live())note.textContent=t("Параметры PDF недоступны.","PDF details are unavailable.");}
    }
  }
  if(!d.live())return;
  const deadline=el("section",null,"card pad");deadline.style.marginTop="12px";body.append(deadline);
  deadline.append(el("h3",t("Срок сдачи: только ручное решение","Deadline: manual decision only")));
  const dd=data.deadline||{};
  const dateValue=n=>n?new Date(n*1000-new Date(n*1000).getTimezoneOffset()*60000).toISOString().slice(0,16):"";
  const [when,at]=field(t("Фактическое время сдачи (подтвердите или исправьте)","Actual submission time (confirm or correct)"),"datetime-local",dateValue(dd.recorded));
  const flag=el("input");flag.type="checkbox";flag.checked=late.enabled===true;
  const flagLabel=el("label",null,"choice");flagLabel.append(flag,el("span",t("Включить предложение штрафа за просрочку","Enable a suggested late penalty")));
  const confirm=el("input");confirm.type="checkbox";
  const confirmLabel=el("label",null,"choice");confirmLabel.append(confirm,el("span",t("Подтверждаю фактическое время сдачи","I confirm the actual submission time")));
  const [grace,gr]=field(t("Льготный период, ч","Grace period, hours"),"number",late.grace_hours||0);gr.min="0";gr.max="720";
  const mode=el("select");mode.className="input";mode.add(new Option(t("Ограничить максимумом","Cap at a maximum"),"max"));mode.add(new Option(t("Вычитать за каждый начатый день","Subtract per started day"),"per_day"));mode.value=late.mode||"max";
  const [cap,cp]=field(t("Максимум оценки","Maximum grade"),"number",late.max??3);cp.min="2";cp.max="5";cp.step=".5";
  const [subtract,su]=field(t("Вычитать за день","Subtract per day"),"number",late.per_day??.5);su.min=".5";su.max="3";su.step=".5";
  const calc=el("p",null,"small");calc.setAttribute("role","status");
  const saveLate=el("button",t("Сохранить правило срока","Save deadline rule"),"btn sm");
  const transfer=el("button",t("Перенести предложение в оценку (не сохранять)","Copy proposal to grade field (do not save)"),"btn primary sm");
  deadline.append(el("p",t("Срок: ","Due: ")+(dd.due?new Date(dd.due*1000).toLocaleString(globalThis.PVI18n?.locale?.()):t("не назначен","not set"))+" · "+t("Оценка до срока: ","Base grade: ")+(dd.base??"—")),
    el("p",dd.source==="lms"?t("Записанное время поступило из LMS; проверьте его.","Recorded time came from the LMS; verify it."):t("Записанное время может быть временем изменения файла, а не сдачи.","Recorded time may be the file modification time rather than the submission time."),"small muted"),
    flagLabel,when,confirmLabel,grace,mode,cap,subtract,calc,saveLate,transfer);
  const readLate=()=>({enabled:flag.checked,mode:mode.value,grace_hours:+gr.value,max:+cp.value,per_day:+su.value});
  function recompute(){
    cp.disabled=mode.value!=="max";su.disabled=mode.value!=="per_day";
    const raw=readLate();
    const submitted=Date.parse(at.value)/1000;
    const p=lateProposal({...raw,due:dd.due,base:dd.base,submitted,half:settings().half_grades!==false});
    calc.textContent=p?dd.base+" → "+p.proposed+" · "+t("Просрочка после льготы: ","Late after grace: ")+(p.seconds/3600).toFixed(2)+" "+t("ч; начатых дней: ","h; started days: ")+p.days+(raw.mode==="per_day"?" · −"+p.penalty:" · "+t("максимум ","cap ")+raw.max):t("Предложения нет. Нужен срок, включённое правило, исходная оценка и просрочка.","No proposal. A deadline, enabled rule, base grade and lateness are required.");
    transfer.disabled=!confirm.checked||!p||locked()||!gr.checkValidity()||!cp.checkValidity()||!su.checkValidity();
    saveLate.disabled=locked()||!gr.checkValidity()||!cp.checkValidity()||!su.checkValidity();
    return p;
  }
  deadline.oninput=()=>{recompute();};
  saveLate.onclick=async()=>{if(await saveSettings({document_review:{late:readLate()}}))saveLate.textContent=t("Правило сохранено","Rule saved");};
  transfer.onclick=()=>{const p=recompute();if(!p||transfer.disabled)return;
    const note=t("Срок подтверждён преподавателем: ","Deadline verified by instructor: ")+at.value+" · "+calc.textContent;
    d.finish();prepareManualGrade(p.proposed,note);
  };
  at.addEventListener("input",()=>{confirm.checked=false;recompute();});recompute();
}

const marked=(parent,segments)=>{
  for(const [s,k] of segments||[])parent.append(k===1?el("mark",s,"m-same"):el("span",s));
};
export async function openMaterialCompare({id,api,t,mount,compare}){
  const d=dialog(t("Сравнение материалов","Compare materials"),mount,t),body=d.body;
  body.append(el("p",t("Сравнение локальное. Доля общих уникальных шестисловных фрагментов не является вероятностью плагиата. Оценки не изменяются.","Local comparison. A share of unique six-word fragments is not the probability of plagiarism. Grades are unchanged."),"small muted"));
  const status=el("p",t("Подбираю материалы…","Looking for materials…"));status.setAttribute("role","status");body.append(status);
  let plan;try{plan=await api("comparison_plan",{id});}catch(e){status.textContent=String(e);return;}
  if(!d.live())return;status.remove();
  const output=el("div");
  const instructor=el("button",t("С исходным условием задания","Compare with the assignment text"),"btn");instructor.disabled=!plan.has_task;
  const peers=el("select");peers.className="input";peers.setAttribute("aria-label",t("Работы этого задания или подтверждённого автора","Submission from this assignment or confirmed author"));
  for(const x of plan.peers||[])peers.add(new Option([x.author,x.group,x.semester,x.assignment,x.name].filter(Boolean).join(" · ")+(x.same_cohort?"":" · "+t("другое задание/семестр, тот же автор","other assignment/semester, same author")),x.id));
  const peer=el("button",t("С выбранной работой рядом","Compare selected submission side by side"),"btn");peer.disabled=!peers.options.length;
  peer.onclick=()=>{const selected=peers.value;d.finish();compare(id,selected);};
  instructor.onclick=async()=>{
    output.replaceChildren(el("p",t("Сверяю тексты…","Comparing texts…")));
    try{const r=await api("compare_assignment_text",{id});if(!d.live())return;
      output.replaceChildren(el("p",t("Общих фрагментов: ","Shared fragments: ")+r.common+" · "+t("в работе / условии: ","in submission / assignment: ")+r.work_fragments+" / "+r.task_fragments));
      const grid=el("div");Object.assign(grid.style,{display:"grid",gridTemplateColumns:"repeat(auto-fit,minmax(min(240px,100%),1fr))",gap:"12px"});
      for(const [key,title] of [["work",t("Работа","Submission")],["task",t("Условие (без ключа)","Assignment (without answer key)")]]){const col=el("div");const tx=el("div",null,"work-text");Object.assign(tx.style,{maxHeight:"40vh",overflow:"auto",whiteSpace:"pre-wrap"});marked(tx,r[key]);col.append(el("b",title),tx);grid.append(col);}
      output.append(grid);
    }catch(e){if(d.live())output.textContent=String(e);}
  };
  const referenceChoice=el("select");referenceChoice.className="input";referenceChoice.setAttribute("aria-label",t("Загруженный образец преподавателя этого задания","Instructor-uploaded example for this assignment"));
  referenceChoice.add(new Option(t("Выберите образец…","Choose a worked example…"),""));
  for(const sample of plan.references||[])referenceChoice.add(new Option(sample.name+" · "+sample.format,sample.id));
  const referenceBtn=el("button",t("Сравнить группу с выбранным образцом","Compare the group with the selected example"),"btn");
  referenceBtn.disabled=true;referenceChoice.onchange=()=>{referenceBtn.disabled=!referenceChoice.value;};
  let referenceRun=0;
  async function loadReference(sample,offset=0,detailId=""){
    const run=++referenceRun;
    output.replaceChildren(el("p",t("Сопоставляю с выбранным образцом…","Comparing against the selected example…")));
    try{
      const data=await api("compare_group_reference",{id,reference_id:sample,offset,...(detailId?{detail_id:detailId}:{})});
      if(!d.live()||run!==referenceRun)return;
      const ref=data.reference;
      output.replaceChildren(el("h3",t("Сравнение группы с образцом","Group comparison with example")),
        el("p",[data.group,data.assignment,data.semester||t("семестр не задан","semester not set"),ref.name].join(" · ")),
        el("p",t("Общие фрагменты не доказывают правильность ответа, а разные формулировки могут быть корректны. Сравнивается извлечённый текст, исключая точные фрагменты условия. Оценки не меняются.","Shared fragments do not establish correctness; different wording can be correct. The comparison uses extracted text and excludes exact assignment fragments. Grades do not change."),"small muted"));
      if(ref.snapshot)output.append(el("p",t("Используется сохранённый текстовый слой PDF на момент импорта. Если образец изменён, импортируйте его заново.","Using the PDF text layer saved at import time. Reimport the example if it has changed."),"review"));
      if(ref.partial)output.append(el("p",t("Образец может быть прочитан не полностью: изображения и форматирование не сопоставляются.","The example may have been read only partially; images and formatting are not compared."),"small muted"));
      if(ref.too_short)output.append(el("p",t("В образце слишком мало уникальных фрагментов для сравнения.","The example has too few unique fragments for comparison."),"review"));
      const statusText={format:t("Формат/комплект не сопоставляется как текст.","Format or bundle is not compared as text."),unprepared:t("Текст не готов или получен распознаванием.","Text not ready or obtained through transcription."),size:t("Размер свыше ограничения.","File exceeds the size limit."),unavailable:t("Файл изменился или недоступен.","File changed or unavailable."),reference_short:t("Мало текста в образце.","Too little reference text."),work_short:t("Мало текста в работе.","Too little submission text.")};
      if(detailId){const back=el("button",t("К списку группы","Back to group list"),"btn ghost sm");back.onclick=()=>loadReference(sample,offset);output.append(back);}
      for(const row of data.rows||[]){
        const card=el("div",null,"card pad");Object.assign(card.style,{margin:"8px 0",overflowWrap:"anywhere"});
        card.append(el("b",[row.author,row.name].filter(Boolean).join(" · ")));
        if(row.status!=="ok")card.append(el("p",statusText[row.status]||t("Сравнение недоступно","Comparison unavailable"),"small muted"));
        else{
          card.append(el("p",t("Общих фрагментов: ","Shared fragments: ")+row.common+" · "+t("только в работе: ","only in submission: ")+row.work_only+" · "+t("только в образце: ","only in example: ")+row.reference_only));
          if(row.partial)card.append(el("small",t("Доступный текст может быть неполным.","Available text may be incomplete."),"muted"));
          if(detailId){
            const grid=el("div");Object.assign(grid.style,{display:"grid",gridTemplateColumns:"repeat(auto-fit,minmax(min(240px,100%),1fr))",gap:"12px"});
            for(const [key,title] of [["work",t("Работа студента","Submission")],["reference",t("Выбранный образец","Selected example")]]){
              const col=el("div"),tx=el("div",null,"work-text");Object.assign(tx.style,{maxHeight:"45vh",overflow:"auto",whiteSpace:"pre-wrap"});
              for(const [s,k] of row[key]||[])tx.append(k===1?el("mark",s,"m-same"):el("span",s,k===2?"m-task":""));
              col.append(el("b",title),tx);grid.append(col);
            }
            card.append(el("small",t("Выделено: точные общие фрагменты; бледный текст — исключённое условие. Невыделенные слова не являются ошибками.","Highlighted: exact shared fragments; faded text indicates excluded assignment text. Unhighlighted words are not errors."),"muted"),grid);
          }else{
            const more=el("button",t("Сверить фрагменты рядом","Review fragments side by side"),"btn ghost sm");more.onclick=()=>loadReference(sample,offset,row.id);card.append(more);
          }
        }
        output.append(card);
      }
      if(!detailId){
        const nav=el("div",null,"section-actions"),prev=el("button",t("Назад","Previous"),"btn sm"),next=el("button",t("Далее","Next"),"btn sm");
        prev.disabled=data.offset===0;next.disabled=data.offset+data.limit>=data.total;
        prev.onclick=()=>loadReference(sample,Math.max(0,data.offset-data.limit));next.onclick=()=>loadReference(sample,data.offset+data.limit);
        nav.append(prev,el("span",t("Работ: ","Submissions: ")+Math.min(data.offset+1,data.total)+"–"+Math.min(data.total,data.offset+data.limit)+"/"+data.total),next);output.append(nav);
      }
    }catch(e){if(d.live()&&run===referenceRun)output.textContent=String(e);}
  }
  referenceBtn.onclick=()=>{if(referenceChoice.value)loadReference(referenceChoice.value);};
  const referenceHelp=el("small",(plan.references||[]).length?t("Сравнивается только текущая группа, задание и семестр; остальные группы исключены.","Only the current group, assignment and semester are compared; others are excluded."):t("Загрузите файл TXT, DOCX или PDF с текстовым слоем в разделе «Задания» как «Образец выполнения» именно этого задания. Он появится здесь.","Upload a TXT, DOCX or PDF with a text layer under Assignments as a worked example for this assignment. It will appear here."),"muted");
  const label=el("label"),cross=el("input");cross.type="checkbox";label.append(cross,el("span",t("Явно включить другие группы и прошлые семестры в архиве","Explicitly include other groups and previous semesters in the archive")));
  const labelAll=el("label"),all=el("input");all.type="checkbox";all.disabled=true;labelAll.append(all,el("span",t("Включить все задания архива, в том числе старые записи без области","Include all archived assignments, including legacy records with unknown scope")));
  cross.onchange=()=>{all.disabled=!cross.checked;if(!cross.checked)all.checked=false;};
  const archive=el("button",t("Сравнить с архивом отпечатков","Compare archived fingerprints"),"btn");
  archive.onclick=async()=>{
    output.replaceChildren(el("p",t("Читаю архив этого профиля…","Reading this profile’s archive…")));
    try{const r=await api("compare_archive_text",{id,cross_cohort:cross.checked,all_assignments:all.checked});if(!d.live())return;
      output.replaceChildren(el("p",t("Архив содержит только отпечатки, а не исходные файлы. Цитаты из архивной работы недоступны.","The archive contains fingerprints, not source documents. Quotations from archived work are unavailable.")));
      const list=el("ol");
      for(const x of r.rows||[])list.append(el("li",[x.label,x.assignment,x.semester||t("семестр не указан","semester unknown"),x.common+"/"+x.denominator+" ("+x.score+"%)",x.same_cohort?t("та же область","same scope"):t("иная или неизвестная область","other or unknown scope")].join(" · ")));
      output.append(list);if(!list.children.length)output.append(el("p",t("Совпадений в выбранной области нет или мало признаков для сравнения.","No matches in the selected scope, or too little material to compare.")));
    }catch(e){if(d.live())output.textContent=String(e);}
  };
  const actions=el("div",null,"card pad");Object.assign(actions.style,{display:"grid",gap:"10px"});actions.append(instructor,peers,peer,referenceChoice,referenceBtn,referenceHelp,label,labelAll,archive);body.append(actions,output);
}
