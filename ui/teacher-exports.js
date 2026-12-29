// Local export centre; the engine validates the selected snapshot again before writing.
"use strict";
window.TeacherExports=(()=>{
 const T=(ru,en)=>PVI18n.t(ru,en);
 const fields=()=>[["student",T("Студент","Student")],["record_book",T("Номер зачётки","Record book number")],["group",T("Группа","Group")],["assignment",T("Шифр задания","Assignment code")],["title",T("Название задания","Assignment title")],["semester",T("Семестр","Semester")],["subject",T("Предмет","Subject")],["grade",T("Оценка","Grade")],["status",T("Статус","Status")],["issued",T("Дата выдачи","Issue date")],["deadline",T("Срок","Due date")]];
 const kind=k=>({фактическая:T("Фактическая","Factual"),логическая:T("Логическая","Logical"),вычислительная:T("Вычислительная","Calculation"),оформление:T("Оформление","Formatting"),"неполный ответ":T("Неполный ответ","Incomplete answer"),"неточный термин":T("Неточный термин","Terminology issue"),"ошибка в расчётах":T("Ошибка в расчётах","Calculation error"),"нарушение требований":T("Нарушение требований","Requirement mismatch")})[k]||k;
 const fmt=v=>v==null?"—":typeof v==="number"?v.toLocaleString(PVI18n.locale(),{maximumFractionDigits:2}):v;
 const labels=()=>({map:T("Ведомость для деканата / 1С","Gradebook for administration"),group:T("Отчёт по группе","Group report"),brief:T("Методическая сводка для кафедры","Department teaching brief"),comments:T("Комментарии модели для LMS","Model comments for LMS"),individual:T("Индивидуальные отчёты (ZIP)","Individual reports (ZIP)"),formative:T("Формирующая обратная связь без оценок (ZIP)","Formative feedback without grades (ZIP)")});
 const formats=m=>m==="map"?["csv","xlsx"]:m==="comments"?["json","csv","md"]:m==="individual"||m==="formative"?["zip"]:["pdf","md","html"];
 function option(select,list,value){select.replaceChildren(...list.map(([k,label])=>new Option(label,k)));if(list.some(([k])=>k===value))select.value=value;}
 function open(source,visible=[]){
  if(window.BlindReview?.active())return toast(T("Сначала верните имена студентов.","Restore student names first."),"err");
  const journal=source==="journal",modes=journal?["map","group","brief"]:["group","brief","comments","individual","formative"],method=journal?"journal_teacher_export":"review_teacher_export";
  const selected=visible.filter(r=>S.sel.has(r.id)),scoped=S.sel.size?selected:visible;
  if(!journal&&!scoped.length)return toast(T("В выборке нет работ.","No submissions in the selection."),"err");
  const fieldsList=(k,label)=>'<label>'+label+'<select class="select input" data-te="'+k+'"></select></label>';
  const labelsMap=labels();
  const scopeNote=journal?"":(S.sel.size?T("Только отмеченные видимые работы: ","Selected visible submissions only: "):T("Все видимые работы: ","All visible submissions: "))+scoped.length+". ";
  const md=simpleModal(T("Экспорт и анализ","Exports and analysis"),'<div class="te"><p class="muted small">'+T("Ничего не отправляется. Выберите состав, просмотрите данные и сохраните новый локальный файл.","Nothing is sent. Choose the scope, inspect the data and save a new local file.")+' '+scopeNote+'</p><div class="te-fields">'+fieldsList("mode",T("Отчёт","Report"))+fieldsList("format",T("Формат","Format"))+fieldsList("group",T("Группа","Group"))+fieldsList("semester",T("Семестр","Semester"))+(journal?fieldsList("subject",T("Предмет","Subject")):"")+'</div><p data-te="desc" class="small muted"></p><div data-te="mapping"></div><div class="section-actions"><button type="button" class="btn" data-te="refresh">'+T("Обновить предпросмотр","Refresh preview")+'</button></div><div data-te="preview" aria-live="polite"></div><div class="te-foot"><label><input class="cbx" type="checkbox" data-te="verified" disabled> '+T("Состав, данные и получатели проверены","I checked the scope, data and recipients")+'</label><button class="btn primary" type="button" data-te="save" disabled>'+T("Сохранить новый файл…","Save a new file…")+'</button><button class="btn" type="button" data-te="template" hidden disabled>'+T("Пустой шаблон","Empty template")+'</button></div></div>',{width:1020});
  md.el.classList.add("te-veil");const e=k=>md.el.querySelector('[data-te="'+k+'"]'),open=()=>md.el.isConnected;
  let groups=[],current=null,revs=0,busy=false,groupSignals=true,groupDetails=true;
  let columns=fields().filter(([key])=>["student","group","assignment","title","semester","subject","grade"].includes(key)).map(([key,header])=>({key,header})),includeEmpty=true,separator=";";
  function invalid(){current=null;revs++;e("verified").checked=false;e("verified").disabled=true;e("save").disabled=true;e("template").disabled=true;}
  function configureMode(){
   const mode=e("mode").value;option(e("format"),formats(mode).map(x=>[x,x.toUpperCase()]),e("format").value);
   e("desc").textContent=mode==="map"?T("Одна строка на студента × задание. Выберите поля, порядок и заголовки. Это универсальная раскладка; совместимость с конкретной системой вуза проверяется по её образцу импорта. CSV: UTF‑8 с BOM, формульные строки обезвреживаются.","One row per student × assignment. Choose fields, order and headers. This is a generic interchange layout; institutional compatibility must be checked against its import template. CSV uses UTF-8 BOM and neutralises formulas."):mode==="brief"?T("Без ФИО, цитат и отдельных работ. PDF на одной странице, доли с числителем и знаменателем; подсказки не выводы об освоении.","No student names, quotations or individual records. One-page PDF, ratios with numerators and denominators; suggestions are not mastery conclusions."):mode==="comments"?T("Только комментарии модели с найденной точной цитатой (сама цитата не включается). Сверьте выводы и получателей; никакой загрузки в LMS.","Only model comments with a located exact quotation (quotation itself omitted). Verify findings and recipients; nothing is uploaded to an LMS."):mode==="individual"?T("Отдельный HTML-файл в ZIP на каждого студента группы: свёренная оценка, сохранённый отзыв и замечания с точными цитатами. Указатель в ZIP связывает номера файлов с получателями. Архив содержит персональные данные; не выдавайте его всей группе.","Separate local HTML file per student within their group in a ZIP: recorded grade, saved feedback and comments with located quotations. The ZIP index maps file numbers to recipients. The archive contains personal data; do not distribute it to the whole group."):mode==="formative"?T("Индивидуальные рекомендации по сохранённым сигналам, без отметок и текста модели. Один HTML-файл на студента в ZIP с указателем получателей. Сигналы требуют сверки.","Individual suggestions based on stored signals, without grades or model prose. One HTML file per student in a ZIP with a recipient index. Signals require review."):T("Обзор выбранной группы, распределение фактических оценок и частоты сохранённых сигналов. Нет данных ≠ ноль.","Selected group overview, distribution of recorded grades and stored signal frequencies. No data ≠ zero.");
   e("template").hidden=mode!=="map";renderMapping();invalid();e("preview").textContent=T("Нажмите «Обновить предпросмотр».","Click Refresh preview.");
  }
  function renderMapping(){
   const host=e("mapping");
   if(e("mode").value==="group"){
     host.innerHTML='<fieldset><legend>'+T("Состав отчёта","Report sections")+'</legend><label><input type="checkbox" data-gdetails '+(groupDetails?'checked':'')+'>'+T("Именные строки студентов","Named student records")+'</label> <label><input type="checkbox" data-gsignals '+(groupSignals?'checked':'')+'>'+T("Сводка и замечания по сигналам","Signal summary and notes")+'</label></fieldset>';
     host.querySelector("[data-gdetails]").onchange=ev=>{groupDetails=ev.target.checked;invalid();};
     host.querySelector("[data-gsignals]").onchange=ev=>{groupSignals=ev.target.checked;invalid();};return;
   }
   if(e("mode").value!=="map"){host.replaceChildren();return;}
   const available=fields().filter(([k])=>!columns.some(c=>c.key===k));
   host.innerHTML='<h3>'+T("Столбцы файла (сверху вниз)","Export columns (in order)")+'</h3><div class="te-cols">'+columns.map((c,i)=>'<div><b>'+esc(fields().find(([k])=>k===c.key)[1])+'</b><input class="input" type="text" data-header="'+i+'" maxlength="80" aria-label="'+esc(T("Название столбца","Column heading"))+'" value="'+esc(c.header)+'"><button class="btn sm" data-move="'+i+'" data-step="-1" '+(i===0?"disabled":"")+' aria-label="'+T("Вверх","Move up")+'">↑</button><button class="btn sm" data-move="'+i+'" data-step="1" '+(i===columns.length-1?"disabled":"")+' aria-label="'+T("Вниз","Move down")+'">↓</button><button class="btn sm" data-remove="'+i+'" aria-label="'+T("Убрать","Remove")+'">×</button></div>').join("")+'</div><div class="te-fields"><select class="select input" data-add-field>'+available.map(([k,l])=>'<option value="'+k+'">'+esc(l)+'</option>').join("")+'</select><button class="btn sm" data-add '+(available.length?"":"disabled")+'>'+T("Добавить поле","Add field")+'</button><label><input class="cbx" type="checkbox" data-empty '+(includeEmpty?"checked":"")+'> '+T("Пустые оценки тоже выгружать","Include missing grades")+'</label><label>CSV <select class="select input" data-sep><option value=";">;</option><option value=",">,</option></select></label></div>';
   host.querySelector("[data-sep]").value=separator;host.querySelector("[data-sep]").onchange=ev=>{separator=ev.target.value;invalid();};
   host.querySelector("[data-empty]").onchange=ev=>{includeEmpty=ev.target.checked;invalid();};
   host.querySelectorAll("[data-header]").forEach(b=>b.oninput=()=>{columns[+b.dataset.header].header=b.value;invalid();});
   host.querySelectorAll("[data-move]").forEach(b=>b.onclick=()=>{const i=+b.dataset.move,j=i+(+b.dataset.step);[columns[i],columns[j]]=[columns[j],columns[i]];renderMapping();invalid();});
   host.querySelectorAll("[data-remove]").forEach(b=>b.onclick=()=>{columns.splice(+b.dataset.remove,1);renderMapping();invalid();});
   host.querySelector("[data-add]").onclick=()=>{const field=available.find(([k])=>k===host.querySelector("[data-add-field]").value);if(!field)return;columns.push({key:field[0],header:field[1]});renderMapping();invalid();};
  }
  function subtype(reset=false){
    const choices=groups.find(g=>g.name===e("group").value)?.topics||[];
    const uniq=(list,key)=>[...new Set(list.map(t=>t[key]||"").filter(Boolean))].sort();
    const pairs=vs=>[["",T("Все","All")],...vs.map(v=>[v,v])];
    const terms=uniq(choices,"semester");
    // Сохраняем точный ключ периода в запросе. Год нужен в подписи только
    // тогда, когда иначе два разных периода невозможно различить.
    const termPairs=terms.map(v=>[v,semesterChoiceLabel(v,terms,T)]);
    option(e("semester"),[["",T("Все","All")],...termPairs],reset?"":e("semester").value);
    if(journal)option(e("subject"),pairs(uniq(choices.filter(t=>!e("semester").value||t.semester===e("semester").value),"subject")),reset?"":e("subject").value);
  }
  function args(sample=false){
    const scope={mode:e("mode").value,format:e("format").value,group:e("group").value,semester:e("semester").value,subject:e("subject")?.value||"",columns:columns.map(c=>({...c})),empty:includeEmpty,separator,sample,group_signals:groupSignals,group_details:groupDetails};
    if(!journal)scope.ids=scoped.filter(r=>r.group===scope.group&&(!scope.semester||(r.semester||works().find(w=>w.id===r.id)?.semester)===scope.semester)).map(r=>r.id);
    return scope;
  }
  const stateHelp=k=>({returned:T("На доработку","Returned"),excluded:T("Исключена","Excluded"),stale:T("Устаревшая","Stale"),outstanding:T("Долг","Outstanding"),graded:T("Есть оценка","Graded"),missing:T("Нет оценки","No grade")})[k]||k;
  function tbl(heads,rows){return '<div class="te-scroll"><table class="tp-table"><thead><tr>'+heads.map(h=>'<th>'+esc(String(h))+'</th>').join("")+'</tr></thead><tbody>'+rows.map(r=>'<tr>'+r.map(v=>'<td>'+esc(String(fmt(v)))+'</td>').join("")+'</tr>').join("")+'</tbody></table></div>'}
  function show(data){
    const out=e("preview");const mode=data.mode;out.replaceChildren();
    if(mode==="map"){
      const table=data.table;
      out.innerHTML='<h3>'+esc(data.title)+'</h3><p>'+T("Строк в файле: ","Export rows: ")+table.rows.length+'</p>'+tbl(table.headers,table.rows.slice(0,20))+(table.rows.length>20?'<p class="muted small">'+T("В предпросмотре первые 20 строк, в файл войдут все выбранные.","The preview shows the first 20 rows; the file contains the entire selection.")+'</p>':"");return;
    }
    const stats=data.stats;
    if(mode==="brief"||mode==="group"){
      out.innerHTML='<h3>'+esc(data.title)+'</h3><ul class="te-notes">'+data.lines.slice(0,mode==="brief"?30:12).map(l=>'<li>'+esc(l)+'</li>').join("")+'</ul>';
      if(mode==="brief"||!data.rows.length)return;
      const people=[...new Set(data.rows.map(r=>r.student))].sort();
      const names=people.map((p,i)=>[String(i),p]);
      const pane=document.createElement("section");pane.innerHTML='<h3>'+T("Карта прогресса и повторяемость сигналов","Progress map and recurring signals")+'</h3><label>'+T("Студент","Student")+' <select class="select input" data-person></select></label><div data-progress></div>';out.append(pane);
      const select=pane.querySelector("[data-person]");option(select,names,"0");
      const draw=()=>{const name=people[Number(select.value)],records=data.rows.filter(r=>r.student===name).sort((a,b)=>(a.recorded||0)-(b.recorded||0)||(a.issued||"").localeCompare(b.issued||""));
       const signals=data.repeats.filter(r=>r.student===name);
       pane.querySelector("[data-progress]").innerHTML='<p class="small muted">'+T("Повтор считается по разным заданиям. Наличие или исчезновение сигнала не доказывает уровень освоения.","Recurrence is counted across distinct assignments. Appearance or disappearance of a signal is not proof of mastery.")+'</p>'+tbl([T("Задание","Assignment"),T("Семестр","Semester"),T("Дата/выдача","Date/issue"),T("Оценка","Grade"),T("Сигналы анализа","Analysis signals")],records.map(r=>[[r.assignment,r.title].filter(Boolean).join(" · "),r.semester,r.recorded?new Date(r.recorded*1000).toLocaleDateString(PVI18n.locale()):r.issued,r.grade,r.analyzed?(r.issues.map(kind).join(", ")||T("Нет сохранённых сигналов","No stored signals")):T("Нет данных","No data")]))+
        '<h4>'+T("Повторяемые сигналы (2+ разных заданий)","Recurring signals (2+ assignments)")+'</h4>'+ (signals.length?tbl([T("Тип","Type"),T("Предмет","Subject"),T("Заданий","Assignments")],signals.map(r=>[kind(r.kind),r.subject,r.count])):'<p>'+T("Нет повторов в доступных данных.","No recurrence in available data.")+'</p>');
      };select.onchange=draw;if(people.length)draw();return;
    }
    const info=document.createElement("div");info.innerHTML='<h3>'+esc(data.title)+'</h3><p>'+T("Записей: ","Records: ")+data.count+'</p>';out.append(info);
    for(const row of data.rows){
      const detail=document.createElement("details");detail.className="te-person";const h=document.createElement("summary");h.textContent=[row.student,row.group,row.assignment,row.title,mode==="individual"?fmt(row.grade):""].filter(Boolean).join(" · ")+(!row.known?" · "+T("Сверьте автора","Verify author"):"");detail.append(h);
      const content=document.createElement("div");const lines=mode==="formative"?[row.issues?.length?T("Проверьте возможные проблемы: ","Check possible issues: ")+row.issues.map(kind).join(", "):T("Нет сохранённых сигналов.","No stored signals.")]:[...(mode==="individual"&&row.feedback?[T("Сохранённый отзыв: ","Saved feedback: ")+row.feedback]:[]),...(row.model_comments||[]),...(mode==="individual"?(row.quotes||[]).map(q=>T("Цитата: ","Quotation: ")+q):[])];
      for(const line of lines){const p=document.createElement("p");p.textContent=line;content.append(p);}if(!lines.length)content.textContent=T("Нет сохранённых комментариев с подтверждёнными цитатами.","No stored comments with located quotations.");detail.append(content);out.append(detail);
    }
  }
  async function preview(sample=false){
    invalid();const revision=revs,scope=args(sample);e("preview").textContent=T("Собираю данные…","Preparing report…");
    try{const data=await api(method,{...scope,action:"preview"});if(!open()||revision!==revs)return;current={scope,data};show(data);e("verified").disabled=false;e("template").disabled=false;return current;}catch(err){if(open()&&revision===revs)e("preview").textContent=typeof PVBackendMessages!=="undefined"?PVBackendMessages.translate(String(err)):String(err);}
  }
  // Только разрешённые поля именно того предпросмотра, который подтвердил преподаватель.
  // Особенно важно не загружать работы, если нужен лишь обезличенный итог.
  function pdfOverview(data,scope){
    const brief=data.mode==="brief",details=!brief&&scope.group_details&&data.mode==="group";
    const signals=(brief||scope.group_signals)&&Array.isArray(data.stats.frequency);
    const allFreq=signals?data.stats.frequency:[],frequency=allFreq.slice(0,brief?5:64);
    const notes=details?data.lines.slice(0,-(data.rows.length+1)):data.lines;
    const prefix=T("Предложение для занятия — ","Next-lesson suggestion — ");
    const columns=[T("Студент","Student"),T("Задание","Assignment"),T("Балл","Grade"),T("Статус","Status")];
    if(signals)columns.push(T("Сигналы анализа","Analysis signals"));
    const records=details?data.rows.map(r=>{
      const task=[r.assignment,r.title!==r.assignment?r.title:"",r.semester!==scope.semester?r.semester:""].filter(Boolean).join(" · ");
      const cells=[r.student,task||"—",fmt(r.grade),stateHelp(r.status)];
      if(signals)cells.push(r.analyzed?((r.issues||[]).map(kind).join(", ")||T("Не отмечены","None recorded")):T("Нет данных","No data"));
      return cells;
    }):[];
    const scopeCaption=[T("Группа: ","Group: ")+(scope.group||T("без группы","unassigned")),scope.semester?T("Семестр: ","Semester: ")+scope.semester:"",scope.subject].filter(Boolean).join("     ·     ");
    return {heading:brief?T("Методическая сводка","Teaching brief"):T("Отчёт по группе","Group report"),
      scopeCaption,journal,singlePage:brief,stats:data.stats,signals,columns,records,
      frequency:frequency.map(a=>({label:kind(a.kind),count:a.count,students:a.students})),
      limited:frequency.length<allFreq.length,
      suggestions:signals?notes.filter(n=>n.startsWith(prefix)||n.startsWith(T("Недостаточно сохранённых сигналов","Not enough stored signals"))).map(n=>n.startsWith(prefix)?n.slice(prefix.length):n):[]};
  }
  async function save(sample=false){
    if(!current||busy||!e("verified").checked)return;
    const expected=current;busy=true;e("save").disabled=true;e("template").disabled=true;
    try{
       const scope={...expected.scope,sample};let data=expected.data;
       if(sample)data=await api(method,{...scope,action:"preview"});
       if(!open()||current!==expected||!e("verified").checked)return;
       const path=await pickSave((sample?T("Шаблон","Template"):labelsMap[scope.mode]).replace(/[\\/:*?"<>|]/g,"_")+"."+scope.format,scope.format);
       if(!path||!open()||current!==expected||!e("verified").checked)return;
       await withProgress(T("Сохраняю отчёт","Saving report"),async()=>{
         const pdf=scope.format==="pdf"?await JournalInsights.renderPdf(null,pdfOverview(data,scope)):undefined;
         return api(method,{...scope,action:"write",token:data.token,confirmed:true,path,pdf});
       },path);
    }catch(err){toast(String(err),"err");}finally{busy=false;if(open()){e("verified").checked=false;e("save").disabled=true;e("template").disabled=true;}}
  }
  option(e("mode"),modes.map(k=>[k,labelsMap[k]]),modes[0]);e("mode").onchange=configureMode;e("format").onchange=()=>{invalid();};
  e("group").onchange=()=>{subtype(true);invalid();};e("semester").onchange=()=>{subtype();invalid();};if(journal)e("subject").onchange=invalid;
  e("refresh").onclick=()=>preview();e("verified").onchange=()=>{e("save").disabled=!current||!e("verified").checked;e("template").disabled=e("save").disabled;};
  e("save").onclick=()=>save();e("template").onclick=()=>save(true);
  configureMode();
  (journal?api("journal",{}).then(d=>d.groups):Promise.resolve([...new Set(scoped.map(r=>r.group))].map(name=>({name,topics:scoped.filter(r=>r.group===name).map(r=>({semester:r.semester||works().find(w=>w.id===r.id)?.semester||""}))}))))
    .then(gs=>{if(!open())return;groups=gs;option(e("group"),gs.map(g=>[g.name,g.name||T("Без группы","No group")]),S.jGroup||gs[0]?.name);subtype();if(journal&&S.jFilter?.semester&&[...e("semester").options].some(o=>o.value===S.jFilter.semester)){e("semester").value=S.jFilter.semester;subtype();}if(journal&&S.jFilter?.subject&&[...e("subject").options].some(o=>o.value===S.jFilter.subject))e("subject").value=S.jFilter.subject;return preview();})
    .catch(err=>{if(open())e("preview").textContent=String(err)});
 }
 return {open};
})();
