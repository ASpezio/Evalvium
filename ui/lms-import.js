"use strict";
// Local downloads only. Never open a link from an archive or start checking on import.
const LMSArchive = (() => {
  const t=(ru,en)=>globalThis.PVI18n?.t(ru,en)??ru;
  const labels=()=>({
    auto:t("Определить по именам (Moodle, Canvas или папки студентов)","Detect from names (Moodle, Canvas or student folders)"),
    moodle:"Moodle",
    canvas:"Canvas",
    classroom:"Google Classroom / Google Drive",
    generic:t("Обычный архив или папка","Other archive or folder"),
    source_project:t("Архив исходников одной работы","Source archive for one submission")
  });
  const errors=()=>({
    LMS_LIMIT:t("В одной партии допускается до 1500 записей, 256 МБ суммарно и 64 МБ на файл. Разделите архив или папку.","Maximum per batch: 1,500 entries, 256 MB total and 64 MB per file. Split the archive or folder."),
    LMS_SOURCE:t("Выберите обычный ZIP или папку с работами, а не ярлык или ссылку.","Choose a regular ZIP file or folder containing submissions, not a shortcut or link."),
    LMS_GROUP:t("Укажите группу перед разбором.","Choose a group before reviewing the files."),
    LMS_DUPLICATE:t("Эта версия файла уже импортирована для выбранной группы и задания.","This version of the file has already been imported for this group and assignment."),
    LMS_EMPTY:t("Нет файлов для импорта.","No files to import."),
    LMS_ID_CONFLICT:t("Одинаковое имя у разных записей LMS. Выберите студента вручную.","Multiple LMS records use this name. Choose the student manually."),
    LMS_CONFIRM_AUTHOR:t("Автор не подтверждён: выберите ФИО или пропустите файл.","Author not confirmed: choose a name or skip the file."),
    LMS_SEPARATE:t("Несколько файлов одного формата. Оставлены отдельными; при необходимости свяжите их.","Multiple files of the same type. Kept separate; link them if they belong together.")
  });
  function localizePlan(plan) {
    const dict=errors();
    for(const row of plan.rows)row.warnings=row.warnings.map(x=>x.startsWith("LMS_AMBIGUOUS: ")
      ? t("Несколько возможных авторов: ","Several possible authors: ")+x.slice(15)
      : x.startsWith("LMS_SUGGEST: ")
        ? t("Похожее написание (только подсказка): ","Similar spelling (suggestion only): ")+x.slice("LMS_SUGGEST: ".length)
        : dict[x]||x);
    plan.skipped=plan.skipped.map(x=>x.endsWith(" · LMS_DUPLICATE")
      ? x.slice(0,-" · LMS_DUPLICATE".length)+t(" · уже добавлен"," · already imported") : x);
  }
  function addEntry(legacy) {
    const btn=document.createElement("button");btn.type="button";btn.className="btn";btn.id="lmsArchiveBtn";
    btn.textContent=t("Архивы LMS и исходники…","LMS and source archives…");
    btn.onclick=()=>open();legacy.before(btn);
  }
  function offerDropped(path) {
    const line=document.getElementById("mdDropped");if(!line)return;
    const btn=document.createElement("button");btn.type="button";btn.className="btn sm";btn.id="mdLmsOther";
    btn.textContent=t("Разобрать по авторам: Canvas, Classroom, Moodle или другой архив…","Review authors: Canvas, Classroom, Moodle or another archive…");
    btn.onclick=()=>open(path);line.after(btn);
  }
  function open(dropped="") {
    if(window.BlindReview?.active()){toast(t("Перед разбором авторов выйдите из слепого режима.","Leave blind review before matching student names."),"err");return;}
    if(S.run.running){toast(t("Завершите текущую проверку перед импортом партии.","Finish the current check before importing a batch."),"err");return;}
    const names=groupsList().map(g=>g.name),scope=Object.hasOwn(S,"workSemester")?S.workSemester:"";
    openDrawer(`<h2>${t("Пакетная загрузка работ","Bulk submission import")}</h2>
      <p class="small muted">${t("Выберите скачанный ZIP или папку одного задания. Имена сверяются с локальным списком группы. Перед добавлением можно изменить автора, связать файлы одной сдачи или исключить лишнее.","Choose a downloaded ZIP or folder for one assignment. Names are matched against the local roster. Review authors, link files from the same submission, or exclude files before importing.")}</p>
      <label class="field"><span>${t("Источник","Source")}</span><select id="lmsMode" class="select input">${Object.entries(labels()).map(([k,v])=>`<option value="${k}">${esc(v)}</option>`).join("")}</select></label>
      <p class="small muted" id="lmsHelp"></p>
      <label class="field"><span>${t("Группа","Group")}</span><input id="lmsGrp" class="input" list="lmsGroups" maxlength="160" value="${esc(names.includes(S.addGroup)?S.addGroup:names.includes(S.filters?.wGroup)?S.filters.wGroup:"")}"><datalist id="lmsGroups">${names.map(n=>`<option value="${esc(n)}"></option>`).join("")}</datalist></label>
      <div class="grid2"><label class="field"><span>${t("Семестр","Semester")}</span><select id="lmsSem" class="select input">${termOptions(scope)}</select></label>
      <label class="field"><span>${t("Задание","Assignment")}</span><select id="lmsTask" class="select input">${assignmentOptions(scope)}</select></label></div>
      ${dropped?`<p class="small">${t("Архив:","Archive:")} ${esc(dropped.split(/[\\/]/).pop())}</p>`:""}
      <div class="section-actions"><button class="btn primary" id="lmsZip">${dropped?t("Разобрать этот ZIP","Review this ZIP"):t("Выбрать ZIP…","Choose ZIP…")}</button>
      ${dropped?"":`<button class="btn" id="lmsDir">${t("Выбрать папку…","Choose folder…")}</button>`}</div>
      <div id="lmsResult" role="status" aria-live="polite"></div>`);
    const mode=$("#lmsMode"),group=$("#lmsGrp"),sem=$("#lmsSem"),task=$("#lmsTask"),msg=$("#lmsResult"),zip=$("#lmsZip"),dir=$("#lmsDir");
    const help={
      auto:t("Формат без явных признаков LMS разбирается как обычная папка. Неоднозначные имена и анонимные сдачи назначаются вручную.","Unrecognized layouts are treated as ordinary folders. Ambiguous names and anonymous submissions need manual assignment."),
      moodle:t("В задании Moodle скачайте «Все ответы». Можно выбрать ZIP или распакованную папку.","In the Moodle assignment, download all submissions. Choose the ZIP or the extracted folder."),
      canvas:t("В Canvas выберите Download Submissions для одного задания. Canvas выгружает последнюю попытку. Анонимные и групповые сдачи проверьте вручную; числовой ID не заменяет ФИО.","In Canvas, use Download Submissions for one assignment. Canvas exports the latest attempt. Confirm anonymous and group work manually; numeric IDs do not identify a roster member."),
      classroom:t("Скачайте папку задания из Google Диска класса. Если имя отсутствует или совпало у нескольких студентов, укажите автора в предпросмотре. Подключать аккаунт не нужно.","Download the assignment folder from the class Google Drive. Missing or ambiguous names must be assigned in the preview. No account connection is required."),
      generic:t("Используйте имена студентов в папках или названиях файлов. Вложения можно объединить вручную в одну сдачу.","Use student names in folder or file names. You can group attachments for one submission manually."),
      source_project:t("Разрешённые исходники из архива составят одну работу. Укажите автора в предпросмотре. Код не исполняется, зависимости не устанавливаются.","Supported source files are grouped as one submission. Select the author in the preview. Code is not executed and dependencies are not installed.")
    };
    mode.onchange=()=>{$("#lmsHelp").textContent=help[mode.value]};mode.onchange();
    sem.onchange=()=>{task.innerHTML=assignmentOptions(sem.value,task.value==="__free"?"__free":"");};
    const run=async directory=>{
      if(zip.disabled)return;
      const name=group.value.trim();
      if(!name){msg.textContent=errors().LMS_GROUP;group.focus();return;}
      if(!task.value){msg.textContent=t("Выберите задание или «Без задания».","Choose an assignment or select no assignment.");task.focus();return;}
      const files=dropped?[dropped]:await pickFiles({directory,multiple:false,title:directory?t("Папка работ","Submissions folder"):t("Архив работ","Submissions archive"),only:[{name:"ZIP",extensions:["zip"]}]});
      if(!files?.length||!msg.isConnected||zip.disabled)return;
      [zip,dir,group,sem,task,mode].filter(Boolean).forEach(n=>n.disabled=true);
      const params={paths:[files[0]],lms_mode:mode.value,group:name,semester:sem.value,...workAssignment(task.value),free_note:S.addFreeNote||""};
      msg.textContent=t("Разбираю архив и сверяю имена…","Reading submissions and matching names…");
      try{
        const st=await Batch.intake(params); if(!st){if(msg.isConnected)msg.textContent=t("Импорт отменён.","Import cancelled.");return;}
        S.state=st;batchScope(params.semester,st.added_ids);updateRail();SND.play("add");
        if(msg.isConnected)msg.textContent=t("Работы добавлены. Подготавливаю PDF и изображения…","Submissions added. Preparing PDFs and images…");
        await extractPdfs();
        if(S.view==="works"){VIEWS.works($("#view"));applyLock();}
        if(!msg.isConnected)return;
        msg.textContent=t("Добавлено работ: ","Submissions added: ")+st.added_ids.length+t(". Проверка ещё не запущена.",". Grading has not started.");
        const check=document.createElement("button");check.className="btn primary";check.type="button";check.id="lmsCheckBatch";
        check.textContent=t("Проверить эту партию","Grade this batch");
        const ids=[...st.added_ids];
        check.onclick=()=>{if(!ids.length)return;closeDrawer();startCheck(ids);};
        msg.append(document.createElement("br"),check);
      }catch(e){if(msg.isConnected)msg.textContent=errors()[String(e).replace(/^Error: /,"")]||globalThis.PVBackendMessages?.translate(String(e))||String(e);}
      finally{[zip,dir,group,sem,task,mode].filter(Boolean).forEach(n=>n.disabled=false);}
    };
    zip.onclick=()=>run(false);if(dir)dir.onclick=()=>run(true);
  }
  return {addEntry,offerDropped,localizePlan};
})();
