// A small, deliberately model-free first session. The sample never enters the workspace.
async function openManualQuickStart() {
  const t = (ru, en) => PVI18n.t(ru, en);
  let busy = false, finished = false, picked = null, resolveClosed;
  const closed = new Promise(resolve => { resolveClosed = resolve; });
  const demo = t("Задание: объясните, зачем нужны первичные ключи в базе данных.", "Assignment: Explain why primary keys are needed in a database.");
  const answer = t("Первичный ключ однозначно определяет запись. Например, у каждого студента свой номер, даже если фамилии одинаковые.", "A primary key uniquely identifies a record. For example, each student has a distinct ID even if their last names match.");
  const m = document.createElement("div");
  m.className = "modal-veil";
  m.innerHTML = `<div class="modal mq-modal" role="dialog" aria-modal="true" style="width:min(640px,100%)">
    <div class="modal-head"><h2>${esc(t("Проверить первую работу", "Review your first submission"))}</h2><button class="btn ghost sm" id="mqClose" aria-label="${esc(t("Закрыть","Close"))}">${ICON.x}</button></div>
    <div class="modal-body">
      <p>${esc(t("Начните вручную, без модели ИИ и без настройки журнала. Оценку решаете вы.", "Start manually, without an AI model or gradebook setup. You decide the grade."))}</p>
      <section class="card" style="padding:16px;margin-bottom:12px">
        <h3 style="margin-top:0">${esc(t("Своя работа","Your submission"))}</h3>
        <p class="small muted">${esc(t("Добавим только выбранный файл. Вы сможете прочитать его, поставить оценку и сохранить комментарий штатными средствами.", "Only the selected file is imported. You can read it, enter a grade and save a comment using the regular review tools."))}</p>
        <button class="btn primary" id="mqOwn">${esc(t("Выбрать файл и проверить","Choose a file and review"))}</button>
      </section>
      <section class="card" style="padding:16px">
        <h3 style="margin-top:0">${esc(t("Учебный пример","Practice example"))}</h3>
        <p class="small muted">${esc(t("Можно попробовать выставить оценку. Пример не сохранится в работах или журнале.", "Try entering a grade. The example is not saved to submissions or the gradebook."))}</p>
        <p><b>${esc(demo)}</b></p><p style="white-space:pre-wrap">${esc(answer)}</p>
        <label class="field"><span>${esc(t("Ваша оценка","Your grade"))}</span>
          <select class="input select" id="mqGrade"><option value="">${esc(t("Выберите оценку","Choose a grade"))}</option><option>2</option><option>3</option><option>4</option><option>5</option></select></label>
        <button class="btn sm" id="mqDemo" disabled>${esc(t("Проверить пример","Review example"))}</button>
        <p id="mqDemoResult" class="small" role="status" aria-live="polite"></p>
      </section>
      <p id="mqStatus" class="small muted" role="status" aria-live="polite"></p>
      ${settings().onboarded ? "" : `<label class="small"><input type="checkbox" id="mqSkip"> ${esc(t("Больше не показывать мастер при запуске","Do not show the setup wizard again"))}</label>`}
    </div><div class="modal-foot"><button class="btn" id="mqDone">${esc(t("Готово","Done"))}</button></div></div>`;
  const q = sel => m.querySelector(sel);
  const close = mountKeyboardDialog(m, {initial:"#mqOwn", onEscape:()=>finish(),canEscape:()=>!busy});
  const active=()=>m.isConnected && !S.state?.vault_locked && !finished;
  // Vault lock removes open dialogs. Resolve the wizard safely and remove
  // keyboard handlers even if that happens while the file picker is open.
  const detached=new MutationObserver(()=>{
    if(!m.isConnected && !finished){
      finished=true; detached.disconnect();close();resolveClosed();
    }
  });
  detached.observe(document.body,{childList:true});
  let previousFocus;
  function disable(on) {
    if(on) previousFocus=document.activeElement;
    busy=on;
    for(const b of m.querySelectorAll("button,input,select")) b.disabled=on;
    if(on) q('[role="dialog"]').focus({preventScroll:true});
    else {
      q("#mqDemo").disabled=!q("#mqGrade").value;q("#mqOwn").disabled=!!picked;
      if(previousFocus?.isConnected && !previousFocus.disabled) previousFocus.focus({preventScroll:true});
      else q("#mqDone").focus({preventScroll:true});
    }
  }
  async function finish() {
    if(busy || !active()) return;
    if(q("#mqSkip")?.checked) {
      disable(true);
      const ok=await saveSettings({onboarded:true},true,false);
      if(!active()) return;
      disable(false);
      if(!ok) return;
    }
    finished=true; detached.disconnect(); close();
    try { if(picked && !S.state?.vault_locked) await openWork(picked,[picked]); } finally { resolveClosed(); }
  }
  q("#mqGrade").onchange=()=>{q("#mqDemo").disabled=!q("#mqGrade").value;q("#mqDemoResult").textContent="";};
  q("#mqDemo").onclick=()=>{q("#mqDemoResult").textContent=t("Оценка в примере: ","Practice grade: ")+q("#mqGrade").value+t(". В настоящей работе оценка сохраняется, здесь — только демонстрация.",". A real submission saves your grade; this is only a demo.");};
  q("#mqClose").onclick=()=>finish(); q("#mqDone").onclick=()=>finish();
  q("#mqOwn").onclick=async()=>{
    if(busy || !active()) return;
    if(S.run.running || S.state?.vault_locked){q("#mqStatus").textContent=t("Завершите проверку или разблокируйте профиль перед добавлением.","Finish grading or unlock the profile before importing.");return;}
    disable(true);
    try {
      const paths=await pickFiles({multiple:false,title:t("Выберите одну работу","Choose one submission")});
      if(!active() || !paths.length)return;
      if(paths.length!==1)throw new Error(t("Выберите только один файл.","Choose just one file."));
      q("#mqStatus").textContent=t("Читаю работу…","Reading submission…");
      const st=await api("add_paths",{kind:"works",paths,free_check:true,single_file:true});
      if(!active() || st.vault_locked) return;
      S.state=st; updateRail();
      if(st.errors?.length) throw new Error(t("Не удалось прочитать файл. Проверьте формат и права доступа.","Could not read the file. Check its format and access permissions."));
      if(st.added_ids?.length!==1) throw new Error(t("Новая работа не добавлена. Возможно, этот файл уже есть в списке.","No new submission was added. This file may already be in the list."));
      picked=st.added_ids[0]; batchScope("",st.added_ids); await extractPdfs([picked]); if(active())rerender();
    } catch(e) { if(active()){const msg=e instanceof Error?e.message:String(e);q("#mqStatus").textContent=PVFriendlyErrors.message(msg)||checkDisplayError(msg);} }
    finally {if(active())disable(false);}
    if(picked && active()) await finish();
  };
  return closed;
}
