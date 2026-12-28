"use strict";
const CoursePack=(()=>{
  const t=(ru,en)=>PVI18n.t(ru,en);
  function open(getId,presets){
    const id=getId();if(!id){toast(t("Сначала выберите локальное задание.","Choose a local assignment first."),"err");return;}
    const options=sets();const label=s=>[s.code,s.scope,s.semester].filter(Boolean).join(" · ")||s.id;
    const m=simpleModal(t("Пакет дисциплины","Course pack"),`
    <p>${t("Пакет содержит инструкцию, рубрику и правила выбранного задания. Методички можно добавить отдельно. Журнал, имена студентов и ключи из профиля не копируются. Проверьте свой текст на личные данные.","Includes the selected assignment’s instructions, rubric and formatting rules. Course readings are optional. No gradebook, roster or credentials are copied from the profile. Check your own text for personal information.")}</p>
    <label class="field">${t("Название набора","Pack title")}<input class="input" data-title maxlength="100"></label>
    <details><summary>${t("Добавить другие задания этой дисциплины","Include other assignments from this discipline")}</summary><p>${t("Текущее задание включено. Отметьте только нужные дополнительные задания.","The current assignment is included. Select only other units you want to share.")}</p>${options.filter(s=>s.id!==id).map(s=>`<label class="field"><span><input type="checkbox" data-unit value="${esc(s.id)}"> ${esc(label(s))}</span></label>`).join("")}</details>
    <label><input type="checkbox" data-material> ${t("Включить тексты методичек выбранного задания","Include the texts of this assignment’s reading materials")}</label>
    <p><button class="btn" data-generate>${t("Посмотреть перед сохранением","Preview export")}</button> <button class="btn" data-save disabled>${t("Сохранить новый файл…","Save a new file…")}</button></p><hr>
    <label class="field">${t("Открыть файл .evalcourse.json","Open .evalcourse.json file")}<input class="input" type="file" accept=".json,application/json" data-file></label>
    <div data-targets></div><p><button class="btn" data-import disabled>${t("Добавить из предпросмотра","Import previewed items")}</button></p>
    <p role="status" data-status></p><details data-details><summary>${t("Полное содержимое","Full contents")}</summary><pre data-preview style="white-space:pre-wrap;overflow-wrap:anywhere;max-height:18rem;overflow:auto"></pre></details>
    <hr><label class="field">${t("Импортированные наборы правил оформления","Imported formatting rules")}<select class="select input" data-rules></select></label>
    <button class="btn" data-use>${t("Применить правила к этому заданию…","Apply these rules to this assignment…")}</button>`,{width:700,foot:`<button class="btn primary" data-done>${t("Закрыть","Close")}</button>`});
    const q=s=>m.el.querySelector('[data-'+s+']'),msg=s=>q('status').textContent=s;
    let exportData=null,importData=null,busy=false;
    function errText(e){const raw=String(e).replace(/^Error: /,"");const issues=[
      [/Unknown|Invalid|Unexpected token|not valid JSON/,"Некорректный формат или неизвестные поля. Откройте пакет, созданный в Evalvium.","Invalid format or unknown fields. Open a course pack created in Evalvium."],
      [/Confirm the unchanged/,"Содержимое изменилось. Откройте предпросмотр заново.","Contents changed; reopen the preview."],
      [/new filename|outside the profile|new .evalcourse.json/,"Выберите новое имя с окончанием .evalcourse.json вне папки профиля.","Choose a new .evalcourse.json filename outside the profile."],
      [/too large|full|size limit|exceeds/,"Превышен размер пакета или библиотеки. Уменьшите набор материалов.","Pack or library exceeds its limit. Use fewer materials."],
      [/Text required|Text is empty/,"Укажите короткое название пакета.","Enter a short pack title."]
    ];const v=issues.find(x=>x[0].test(raw));return v?t(v[1],v[2]):raw;}
    const run=fn=>async()=>{if(busy)return;busy=true;msg(t("Подготавливаю…","Preparing…"));try{await fn();}catch(e){msg(errText(e));}finally{busy=false;}};
    const choose=()=>{const r=q('rules');r.replaceChildren(new Option(t("Выберите…","Choose…"),""));presets.forEach((v,i)=>r.add(new Option(v.title,String(i))));};
    const outgoing=()=>{const fields={scope:id,title:q('title').value.trim(),materials:q('material').checked};const scopes=[id,...[...m.el.querySelectorAll("[data-unit]:checked")].map(b=>b.value)];if(scopes.length>1)fields.units=scopes.map(scope=>({scope,title:label(options.find(s=>s.id===scope))}));return fields;};
    function reset(){exportData=importData=null;q('save').disabled=q('import').disabled=true;q('preview').textContent="";q('targets').replaceChildren();}
    function show(data,exp){
      q('preview').textContent=JSON.stringify(data.pack,null,2);q('details').open=true;const units=data.pack.units||[data.pack];
      msg((data.pack.title||units[0].template.title)+' · '+t("Заданий: ","Assignments: ")+units.length+' · '+t("Материалов: ","Materials: ")+units.reduce((n,x)=>n+x.materials.length,0));
      if(!exp && units.length>1){q('targets').replaceChildren();for(const unit of units){const l=document.createElement("label"),a=document.createElement("select");l.className="field";l.textContent=unit.template.title+" → ";a.setAttribute("data-target","");a.className="select input";a.add(new Option(t("Выберите локальное задание…","Choose local assignment…"),""));for(const s of options)a.add(new Option(label(s),s.id));l.append(a);q('targets').append(l);}}
      q(exp?'save':'import').disabled=false;
    }
    q('generate').onclick=run(async()=>{reset();exportData=await api("course_assist_pack_export_preview",outgoing());show(exportData,true);});
    q('title').oninput=q('material').onchange=reset;for(const b of m.el.querySelectorAll('[data-unit]'))b.onchange=reset;
    q('save').onclick=run(async()=>{const d=exportData;if(!d||!await askConfirm(t("Сохранить показанный текст и методички в незашифрованный файл?","Save the previewed text and materials in an unencrypted file?")) || !m.el.isConnected)return;
      const path=await pickSave("course.evalcourse.json","json");if(!path||!m.el.isConnected)return;
      await api("course_assist_pack_save",{...outgoing(),path,digest:d.digest,confirmed:true});msg(t("Файл сохранён.","Course pack saved."));});
    q('file').onchange=run(async()=>{reset();const f=q('file').files[0];if(!f)return;if(f.size>6*1024*1024)throw Error(t("Лимит 6 МБ","6 MiB limit"));
      importData=await api("course_assist_pack_inspect",{pack:JSON.parse(await f.text())});show(importData,false);});
    q('import').onclick=run(async()=>{const d=importData;const targets=[...m.el.querySelectorAll('[data-target]')].map(a=>a.value);
      if(targets.some(id=>!id)||new Set(targets).size!==targets.length)throw Error(t("Сопоставьте каждое задание с отдельным местным заданием.","Map each unit to a distinct local assignment."));
      if(!d||!await askConfirm(t("Добавить в библиотеку шаблон и правила, связать методички с выбранным заданием? Активная рубрика не изменится; материалы не отправляются модели.","Add template and rules to the library and attach readings to this assignment? The active rubric is not replaced; no readings are sent to a model."))||!m.el.isConnected)return;
      const res=await api("course_assist_pack_import",{scope:id,targets,pack:d.pack,digest:d.digest,confirmed:true});q('import').disabled=true;presets=(await api("course_assist_state")).rule_presets||[];choose();msg(t("Добавлено записей: ","Items added: ")+res.added);});
    q('use').onclick=run(async()=>{const r=q('rules').value!==""?presets[+q('rules').value]:null;if(!r)return;
      if(!await askConfirm(t("Заменить только правила оформления выбранного задания?","Replace only this assignment’s formatting rules?")+'\n'+JSON.stringify(r.rules,null,2))||!m.el.isConnected)return;
      const cfg=settings().document_review||{};const rows=(cfg.profiles||[]).filter(v=>v.assignment_id!==id);
      if(await saveSettings({document_review:{...cfg,profiles:[...rows,{...r.rules,assignment_id:id}]}}))msg(t("Правила применены.","Rules applied."));});
    q('done').onclick=()=>m.close();choose();
  }return {open};
})();
