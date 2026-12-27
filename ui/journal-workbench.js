"use strict";
// Локальный интерфейс журнала. Имя и номер зачётной книжки не передаются модели.
const JournalWorkbench=(()=>{
  const t=(ru,en)=>globalThis.PVI18n?.t(ru,en)??ru;
  const errors=()=>({
    JW_STALE:t("Данные изменились. Откройте предпросмотр заново.","Data changed. Open the preview again."),
    JW_CONFLICT:t("Совпадение имени или номера зачётки. Исправьте или исключите конфликтующую строку.","Conflicting name or record-book number. Correct or exclude the conflicting row."),
    JW_INVALID:t("Проверьте выбранные группу, семестр, предмет и поля.","Check the selected group, semester, subject and fields."),
    JW_LIMIT:t("Достигнут предел размера или числа записей. Существующие данные не изменены.","Size or record limit reached. Existing data was not changed."),
    JW_HEADER:t("Не найдена шапка ФИО / Full name. Добавьте её и, при необходимости, столбцы Группа и Номер зачётки.","No Full name header found. Add it and optional Group and Student ID headers.")
  });
  const msg=e=>errors()[String(e).replace(/^Error: /,"")]||globalThis.PVBackendMessages?.translate(String(e))||String(e);
  const when=sec=>new Date(sec*1000).toLocaleString(PVI18n.locale());
  const scope=()=>({group:S.jGroup||"",semester:S.jFilter?.semester||"",subject:S.jFilter?.subject||""});
  const blocked=()=>{if(S.run.running){toast(t("Доступно после остановки проверки.","Available after grading has finished."),"err");return true;}return false;};
  const goJournal=async group=>{
    S.state=await api("state");S.journal=null;S.repGroups=null;
    if(group)S.jGroup=group;updateRail();closeDrawer();go("journal");
  };
  async function busy(box,label,action){
    if(box.dataset.jwBusy)return;
    const buttons=[...box.querySelectorAll("button")].filter(b=>!b.disabled);
    box.dataset.jwBusy="1";box.setAttribute("aria-busy","true");buttons.forEach(b=>b.disabled=true);
    const status=box.querySelector("[data-jw-status]");
    if(status)status.textContent=label;
    try{return await action();}
    catch(e){if(status&&status.isConnected)status.textContent=msg(e);else toast(msg(e),"err");}
    finally{delete box.dataset.jwBusy;box.removeAttribute("aria-busy");buttons.forEach(b=>b.disabled=false);}
  }
  async function openRoster(group=""){
    if(blocked())return;
    const picked=await pickFiles({multiple:false,title:t("Список студентов","Student roster"),only:[{name:"CSV / Excel",extensions:["csv","xlsx","xlsm"]}]});if(!picked.length)return;
    const input={path:picked[0],group:group||$("#rgName")?.value||$("#egName")?.value||""};
    let plan;
    try{plan=await withPendingAction(Symbol(),t("Читаю список и сверяю студентов…","Reading and matching the student roster…"),()=>api("journal_workbench_roster_preview",input));}
    catch(e){toast(msg(e),"err");return;}
    const rows=plan.rows.map(r=>({...r,include:r.status==="ok"}));
    const md=simpleModal(t("Сверка списка студентов","Review student roster"),`
      <p class="small muted">${t("Проверьте ФИО, группу и номер зачётки. Добавляются только выбранные строки; существующие оценки не изменяются. Жёлтые строки требуют исправления или явного выбора. Храните номера в Excel как текст, чтобы сохранить ведущие нули.","Check names, groups and student IDs. Only selected rows are added; existing grades stay unchanged. Yellow rows need correction or explicit selection. Store IDs as text in Excel to retain leading zeroes.")}</p>
      <div class="section-actions"><input class="input" id="jwDefaultGroup" placeholder="${t("Название группы для пустых строк","Group for blank rows")}" value="${esc(input.group)}"><button class="btn" id="jwFillGroup">${t("Заполнить пустые группы","Fill empty groups")}</button><span id="jwRosterCount"></span></div>
      <div class="jw-table"><table class="jt"><thead><tr><th>✓</th><th>${t("Строка","Row")}</th><th>${t("ФИО","Full name")}</th><th>${t("Группа","Group")}</th><th>${t("Номер зачётки","Student ID")}</th><th>${t("Сверка","Review")}</th></tr></thead><tbody id="jwRosterRows"></tbody></table></div>
      <p class="small" role="status" data-jw-status></p>`,{width:1050,foot:`<button class="btn ghost" data-jw-cancel>${t("Отмена","Cancel")}</button><button class="btn primary" id="jwRosterApply">${t("Добавить выбранных","Add selected")}</button>`});
    const q=s=>$(s,md.el);
    const count=()=>{q("#jwRosterCount").textContent=rows.filter(r=>r.include).length+" / "+rows.length;q("#jwRosterApply").disabled=!rows.some(r=>r.include)||rows.some(r=>r.include&&(!r.name.trim()||!r.group.trim()));};
    const draw=()=>{q("#jwRosterRows").innerHTML=rows.map((r,i)=>`<tr data-row="${i}" class="${r.status==="ok"?"":"jw-conflict"}"><td><input data-jw-f="include" type="checkbox" aria-label="${t("Включить строку","Include row")}" ${r.include?"checked":""}></td><td title="${esc(r.sheet)}">${r.line}</td><td><input class="input sm" aria-label="${t("ФИО","Full name")}" data-jw-f="name" maxlength="240" value="${esc(r.name)}"></td><td><input class="input sm" aria-label="${t("Группа","Group")}" data-jw-f="group" maxlength="160" value="${esc(r.group)}"></td><td><input class="input sm" aria-label="${t("Номер зачётки","Student ID")}" data-jw-f="book" maxlength="120" value="${esc(r.book)}"></td><td>${r.status==="ok"?t("Норма","OK"):r.status==="conflict"?t("Совпадение","Conflict"):t("Нужно проверить","Review")}</td></tr>`).join("");count();};
    draw();
    q("#jwRosterRows").oninput=e=>{const key=e.target.dataset.jwF;if(!key)return;const r=rows[+e.target.closest("[data-row]").dataset.row];r[key]=key==="include"?e.target.checked:e.target.value;count();};
    q("#jwFillGroup").onclick=()=>{for(const r of rows)if(!r.group.trim()){r.group=q("#jwDefaultGroup").value;}draw();};
    q("[data-jw-cancel]").onclick=()=>md.close();
    q("#jwRosterApply").onclick=()=>busy(md.el,t("Сохраняю список…","Saving roster…"),async()=>{
      const selected=rows.filter(r=>r.include);
      const result=await api("journal_workbench_roster_apply",{...input,revision:plan.revision,rows:selected});
      md.close();toast(t("Новых студентов: ","New students: ")+result.added);await goJournal(selected[0]?.group);
    });
  }
  async function books(group){
    if(!group)return;
    const data=await api("journal_workbench_books",{group});
    const g=S.journal?.groups.find(g=>g.name===group);const names=g?.roster||[];
    const md=simpleModal(t("Номера зачётных книжек","Student IDs"),`<p class="small muted">${t("Номера хранятся в журнале и используются только преподавателем. Ведущие нули сохраняются.","IDs stay in the gradebook and are for the teacher only. Leading zeroes are preserved.")}</p>
      <div class="jw-table"><table class="jt"><tbody>${names.map((n,i)=>`<tr><td>${esc(n)}</td><td><input class="input" data-book-input="${i}" value="${esc(data.books[n]||"")}" maxlength="120" aria-label="${esc(n)}"></td><td><button class="btn sm" data-book-save="${i}">${t("Сохранить","Save")}</button></td></tr>`).join("")}</tbody></table></div><p data-jw-status role="status"></p>`,{width:700});
    $$("[data-book-save]",md.el).forEach(b=>b.onclick=async()=>{
      if(blocked())return;
      const i=+b.dataset.bookSave,n=names[i],book=$(`[data-book-input="${i}"]`,md.el).value.trim(),before=data.books[n]||"";
      if(book===before)return;
      if(before&&!await askConfirm(t("Подтвердите изменение номера зачётки.","Confirm changing this student ID.")))return;
      await busy(md.el,t("Сохраняю…","Saving…"),async()=>{await api("journal_workbench_books_set",{group,student:n,book,before,confirmed:true});data.books[n]=book;toast(t("Сохранено","Saved"));});
    });
  }
  let query="",kind="name",mode="all";
  function filters(g,body){
    const table=$(".journal-wrap table.jt:not(.att)",body);if(!table||!g.students.length)return;
    const el=document.createElement("section");el.className="section-actions jw-filters";
    const marks=new Map(g.students.map(s=>[s.name,IntegrityLabels.journalStudent(s,g.topics)]));
    const ai=g.students.filter(s=>marks.get(s.name).some(m=>m.kind==="ai")).length,copy=g.students.filter(s=>marks.get(s.name).some(m=>m.kind==="copy")).length,mixed=g.students.filter(s=>marks.get(s.name).some(m=>m.kind==="mixed")).length;
    el.innerHTML=`<label class="sr-only" for="jwQuery">${t("Поиск по журналу","Search gradebook")}</label><input id="jwQuery" type="search" class="input" placeholder="${t("Найти…","Search…")}" value="${esc(query)}">
      <select class="select input" id="jwSearchBy" aria-label="${t("Искать по","Search by")}">
        <option value="name">${t("ФИО","Full name")}</option><option value="grade">${t("Оценке","Grade")}</option><option value="comment">${t("Комментарию","Comment")}</option>
      </select>
      <select class="select input" id="jwFilter" aria-label="${t("Отобрать студентов","Filter students")}">
        <option value="all">${t("Все студенты","All students")}</option><option value="debt">${t("Должники","Outstanding work")}</option>
        <option value="excellent">${t("Отличники (≥ 4,5, без долгов)","High achievers (≥ 4.5, no debts)")}</option>
        <option value="missing">${t("Без оценки по выданному заданию","Missing grade for issued work")}</option>
        <option value="integrity-ai">${t("ИИ: отметки и упоминания","AI: flags and mentions")} (${ai})</option>
        <option value="integrity-copy">${t("Списывание: отметки и упоминания","Copying: flags and mentions")} (${copy})</option>
        <option value="integrity-mixed">${t("Неуточнённые отметки ИИ/списывания","Unspecified AI/copying flags")} (${mixed})</option>
      </select><span id="jwVisible" class="small muted" role="status"></span>`;
    table.parentElement.before(el);
    const q=s=>$(s,el),norm=x=>String(x??"").toLocaleLowerCase(PVI18n.locale()).replace(/ё/g,"е");
    q("#jwSearchBy").value=kind;q("#jwFilter").value=mode;
    const map=new Map(g.students.map(s=>[s.name,s]));
    const draw=()=>{
      query=q("#jwQuery").value;kind=q("#jwSearchBy").value;mode=q("#jwFilter").value;
      let shown=0;const term=norm(query).trim(),num=Number(term.replace(",","."));
      for(const row of table.tBodies[0].rows){
        const s=map.get(row.querySelector("[data-stud]")?.dataset.stud);
        if(!s)continue;
        const cells=Object.values(s.cells||{});
        const textOK=!term||(kind==="name"?norm(s.name).includes(term):kind==="comment"?cells.some(c=>norm(c.comment).includes(term)):Number.isFinite(num)&&cells.some(c=>c.grade!=null&&Number(c.grade)===num));
        const flag=mode==="all"||mode==="debt"&&s.missing>0||mode==="excellent"&&s.avg!=null&&s.avg>=4.5&&!s.missing||
           mode==="missing"&&(g.topics||[]).some(t=>t.kind!=="custom"&&(t.due||t.issued&&t.issued<=new Date().toISOString().slice(0,10))&&s.cells?.[t.code]?.grade==null)||mode.startsWith("integrity-")&&marks.get(s.name).some(m=>m.kind===mode.slice(10));
        const visible=textOK&&flag;row.style.display=visible?"":"none";if(visible)shown++;
      }
      q("#jwVisible").textContent=shown+" / "+g.students.length;
    };
    q("#jwQuery").oninput=draw;q("#jwSearchBy").onchange=draw;q("#jwFilter").onchange=draw;draw();
  }
  function snapshotTable(doc,compare){
    const old=doc.students||[],fresh=compare?.students||[],topics=doc.topics||[];
    const same=new Map(fresh.map(s=>[s.name,s]));
    const otherTopic=topic=>{
      const matches=(compare?.topics||[]).filter(x=>x.subject===topic.subject && (x.code_label||x.code)===(topic.code_label||topic.code));
      return matches.length===1?matches[0]:null;
    };
    const result=x=>x==null?"—":fmtNum(x);
    const title=topics.map(t=>`<th title="${esc([t.subject,t.title].filter(Boolean).join(" · "))}">${esc(t.code_label||t.code)}<br><small>${esc(t.subject||"")}</small></th>`).join("");
    const lessons=doc.lessons||[],mark=m=>m==="н"?t("н","A"):m==="у"?t("у","E"):m||"—";
    const attendance=lessons.length?`<details class="section"><summary>${t("Посещаемость по датам","Attendance by date")}</summary><div class="jw-table"><table class="jt"><thead><tr><th>${t("Студент","Student")}</th>${lessons.map(l=>`<th title="${esc(l.note||"")}">${esc(l.date)}</th>`).join("")}</tr></thead><tbody>${old.map(s=>`<tr><td>${esc(s.name)}</td>${lessons.map(l=>`<td>${esc(mark(s.att?.[l.date]))}</td>`).join("")}</tr>`).join("")}</tbody></table></div></details>`:"";
    return `<div class="jw-table"><table class="jt"><thead><tr><th>${t("Студент","Student")}</th>${title}<th>${t("Средний","Average")}</th><th>${t("Долги","Debts")}</th><th>${t("Посещаемость, %","Attendance, %")}</th>${compare?`<th>${t("Текущий средний","Current average")}</th><th>${t("Изменение среднего","Average change")}</th>`:""}</tr></thead><tbody>
      ${old.map(s=>{const n=same.get(s.name),delta=n?.avg!=null&&s.avg!=null?n.avg-s.avg:null;return `<tr><td>${esc(s.name)}</td>${topics.map(t=>{const c=s.cells?.[t.code];const match=otherTopic(t),current=match&&n?n.cells?.[match.code]:null;
      return `<td title="${esc([c?.comment,current?.comment].filter(Boolean).join(" → "))}">${result(c?.grade)}${compare&&match&&n?`<small class="jw-current"> → ${result(current?.grade)}</small>`:""}</td>`;}).join("")}<td>${result(s.avg)}</td><td>${s.missing??0}</td><td>${result(s.att_pct)}</td>${compare?`<td>${n?result(n.avg):t("Нет точного ФИО","No exact name")}</td><td>${result(delta)}</td>`:""}</tr>`;}).join("")}</tbody></table></div>
      ${compare&&fresh.some(s=>!old.some(o=>o.name===s.name))?`<p class="small muted">${t("Только в текущей выборке: ","Only in current selection: ")}${esc(fresh.filter(s=>!old.some(o=>o.name===s.name)).map(s=>s.name).join(", "))}</p>`:""}${attendance}`;
  }
  function showArchive(doc){
    simpleModal(t("Сохранённый журнал семестра","Archived semester gradebook"),`
       <p><b>${esc(doc.group)} · ${esc(doc.semester)}</b><br><span class="small muted">${esc(when(doc.at))}. ${t("Архив только для чтения. Текущие оценки не заменяются.","Read-only archive. Current grades are not replaced.")}</span></p>
       <div class="section-actions"><button class="btn" id="jwCompare">${t("Сравнить с текущим журналом","Compare with current gradebook")}</button></div><div id="jwArchivedTable">${snapshotTable(doc)}</div><p data-jw-status role="status"></p>`,{width:1200});
    const root=$("#jwArchivedTable").closest(".modal-veil");$("#jwCompare",root).onclick=()=>busy(root,t("Сравниваю…","Comparing…"),async()=>{
      const currentScope=scope();const sem=currentScope.semester||doc.semester;
      if(!await askConfirm(t("Сравнить сохранённые значения с текущим журналом этой же группы за выбранный семестр: ","Compare archived and current values of this group for semester: ")+sem+"?"))return;
      const current=await api("journal_workbench_current",{group:doc.group,semester:sem});
      $("#jwArchivedTable",root).innerHTML=`<p class="small">${esc(doc.semester)} → ${esc(sem)} · ${t("Студенты сопоставлены по точному ФИО, темы — по названию и предмету.","Students matched by exact name only; topics by exact label and subject.")}</p>`+snapshotTable(doc,current);
    });
  }
  function archives(list,box){
    $("[data-jw-archives]",box).innerHTML=list.map((r,i)=>`<div class="group-row"><div><b>${esc(r.group)} · ${esc(r.semester)}</b><br><span class="small muted">${esc(when(r.at))} · ${r.students} / ${r.topics}</span></div><button class="btn sm" data-archive-open="${i}">${t("Открыть","Open")}</button></div>`).join("")||`<p class="muted small">${t("Архивов пока нет.","No archives yet.")}</p>`;
    $$("[data-archive-open]",box).forEach(b=>b.onclick=()=>busy(box,t("Открываю архив…","Opening archive…"),async()=>showArchive(await api("journal_workbench_archive_open",{id:list[+b.dataset.archiveOpen].id}))));
  }
  async function openTools(){
    const list=await api("journal_workbench_list"),p=scope(),history=await api("journal_workbench_history");
    openDrawer(`<h2>${t("Архив, шаблоны и история","Archives, templates and history")}</h2>
      <p class="small muted">${t("Текущая выборка: ","Current selection: ")}${esc([p.group,p.semester,p.subject].filter(Boolean).join(" • "))}</p>
      <div class="section-actions"><button class="btn" id="jwUndo" ${history.undo&&!S.run.running?"":"disabled"}>${t("Отменить правку журнала","Undo journal edit")}</button><button class="btn" id="jwRedo" ${history.redo&&!S.run.running?"":"disabled"}>${t("Повторить","Redo")}</button></div>
      <p class="small muted">${t("Одна последняя независимая правка; при изменении журнала другим действием отмена и повтор блокируются. Массовые операции остаются в своей истории.","One independent journal edit. Later changes prevent undo or redo; bulk operations keep their own history.")}</p>
      <h3 class="sec">${t("Архивы семестров","Semester archives")}</h3>
      <p class="small muted">${t("Снимок выбранного семестра группы (все предметы). Оценки, комментарии и посещаемость остаются доступными для чтения и сравнения. Старые данные не удаляются.","Capture the selected group's semester (all subjects). Grades, comments and attendance remain available for reading and comparison. Old records are not deleted.")}</p>
      <button class="btn primary" id="jwCapture" ${p.group&&p.semester?"":"disabled"}>${t("Сохранить снимок семестра","Archive semester snapshot")}</button><div class="group-list" data-jw-archives></div>
      <h3 class="sec">${t("Шаблоны дисциплин","Discipline templates")}</h3>
      <p class="small muted">${t("Выберите конкретные группу, семестр и предмет. Создаются только недостающие темы; оценки, даты и чужие настройки не копируются.","Select a specific group, semester and subject. Only missing topics are created; grades, dates and unrelated settings are not copied.")}</p>
      <label class="field"><span>${t("Шаблон","Template")}</span><select class="select input" id="jwTemplate">
        <option value="typical_practical">${t("Практикум: 8 работ, 2 теста и итог","Practical course: 8 assignments, 2 tests and final")}</option><option value="typical_lectures">${t("Лекционный: 3 теста и итог","Lecture course: 3 tests and final")}</option><option value="typical_mixed">${t("Смешанный: 4 работы, 2 теста и итог","Mixed course: 4 assignments, 2 tests and final")}</option>
        ${list.templates.map(x=>`<option value="${esc(x.id)}">${esc(x.name)} (${x.count})</option>`).join("")}</select></label>
      <div class="section-actions"><button class="btn primary" id="jwTemplatePreview" ${p.group&&p.semester&&p.subject&&!S.run.running?"":"disabled"}>${t("Предпросмотр","Preview")}</button>
      <button class="btn" id="jwTemplateSave" ${p.group&&p.semester&&p.subject?"":"disabled"}>${t("Сохранить структуру предмета","Save subject structure")}</button></div>
      <div role="status" data-jw-status></div>`);
    const box=$("#drawer"),refresh=async()=>{await goJournal(p.group);};
    archives(list.archives,box);
    for(const [id,method] of [["#jwUndo","undo"],["#jwRedo","redo"]])$(id,box).onclick=()=>busy(box,t("Восстанавливаю журнал…","Restoring gradebook…"),async()=>{await api("journal_workbench_"+method);await refresh();});
    $("#jwCapture",box).onclick=()=>busy(box,t("Сохраняю снимок…","Saving snapshot…"),async()=>{if(!await askConfirm(t("Сохранить архивную копию выбранного семестра группы?","Save a read-only copy of this group's selected semester?")))return;await api("journal_workbench_archive_save",p);toast(t("Архив сохранён","Archive saved"));await openTools();});
    $("#jwTemplateSave",box).onclick=async()=>{const name=await askText(t("Название нового шаблона","New template name"),"");if(!name)return;await busy(box,t("Сохраняю шаблон…","Saving template…"),async()=>{await api("journal_workbench_template_save",{...p,name});toast(t("Шаблон сохранён","Template saved"));await openTools();});};
    $("#jwTemplatePreview",box).onclick=()=>busy(box,t("Проверяю структуру…","Reviewing structure…"),async()=>{
      const input={...p,template:$("#jwTemplate",box).value,lang:PVI18n.getLanguage()};const preview=await api("journal_workbench_template_preview",input);
      const add=preview.rows.filter(r=>!r.exists).length;
      const md=simpleModal(t("Предпросмотр шаблона","Template preview"),`<p>${t("Добавятся темы: ","Topics to add: ")}${add} · ${t("Существующие будут сохранены: ","Existing topics to keep: ")}${preview.rows.length-add}</p><ul>${preview.rows.map(r=>`<li>${esc(r.label)} · ${r.exists?t("Сохранится","Keep existing"):t("Добавится","Add")}</li>`).join("")}</ul><p data-jw-status role="status"></p>`,{foot:`<button class="btn primary" id="jwApplyTemplate" ${add?"":"disabled"}>${t("Добавить темы","Add topics")}</button>`});
      $("#jwApplyTemplate",md.el).onclick=()=>busy(md.el,t("Добавляю темы…","Adding topics…"),async()=>{await api("journal_workbench_template_apply",{...input,revision:preview.revision});md.close();toast(t("Шаблон применён","Template applied"));await refresh();});
    });
  }
  function addTools(anchor){
    const btn=document.createElement("button");btn.type="button";btn.id="jwTools";btn.className="btn";btn.textContent=t("Архивы и шаблоны","Archives and templates");btn.onclick=()=>openTools().catch(e=>toast(msg(e),"err"));anchor.after(btn);
  }
  function attachRoster(anchor,group){
    const btn=document.createElement("button");btn.type="button";btn.id="jwImportRoster";btn.className="btn sm";btn.textContent=t("Список CSV/Excel с зачётками…","CSV/Excel roster with student IDs…");btn.onclick=()=>openRoster(group).catch(e=>toast(msg(e),"err"));anchor.after(btn);
    if(group){const b=document.createElement("button");b.type="button";b.className="btn sm";b.id="jwBooks";b.textContent=t("Номера зачёток","Student IDs");b.onclick=()=>books(group).catch(e=>toast(msg(e),"err"));btn.after(b);}
  }
  return {addTools,attachRoster,filters,openRoster};
})();
