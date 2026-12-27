"use strict";
// Independent gradebook restore; no submission session or app settings are replaced.
const JournalVersions=(()=>{
  const t=(ru,en)=>PVI18n.t(ru,en);
  const label=code=>({
    import:t("Перед импортом","Before import"),export:t("Перед экспортом","Before export"),
    migration:t("Перед сменой формата","Before storage migration"),restore:t("Перед восстановлением","Before restore"),
    manual:t("Ручной снимок","Manual snapshot"),daily:t("Ежедневная копия","Daily backup"),bulk:t("Перед массовой правкой","Before bulk change")
  })[code]||t("Версия журнала","Gradebook version");
  function when(v){return v.at?new Date(v.at*1000).toLocaleString(PVI18n.getLanguage()==="en"?"en-US":"ru-RU"):v.id;}
  async function open(){
    const m=simpleModal(t("История версий журнала","Gradebook version history"),`
      <p class="small muted">${esc(t("Перед массовыми изменениями, импортом, экспортом и переходом JSON/SQLite сохраняется отдельная версия журнала. Здесь до 60 версий и ежедневные копии. Восстанавливается только журнал: работы и настройки не заменяются.", "An independent gradebook snapshot is saved before bulk changes, imports, exports and JSON/SQLite migration. Up to 60 versions plus daily backups are shown. Only the gradebook is restored; submissions and settings are not replaced."))}</p>
      <p id="jvStatus" role="status" class="small muted">${esc(t("Загружаю версии…","Loading versions…"))}</p>
      <div id="jvRows" class="bk-list"></div>`,{width:750,foot:`<button id="jvManual" class="btn">${esc(t("Создать снимок","Create snapshot"))}</button><button id="jvRefresh" class="btn">${esc(t("Обновить","Refresh"))}</button><button id="jvClose" class="btn primary">${esc(t("Закрыть","Close"))}</button>`});
    m.el.querySelector(".modal").classList.add("journal-versions-modal");
    const q=s=>m.el.querySelector(s);let busy=false;
    function setBusy(on){busy=on;for(const b of m.el.querySelectorAll("button:not(#jvClose):not([data-close])"))b.disabled=on;}
    function msg(s){if(m.el.isConnected)q("#jvStatus").textContent=s;}
    async function render(){
      const r=await api("version_history_list");
      if(!m.el.isConnected)return;
      q("#jvRows").innerHTML=(r.list||[]).map(v=>`<div class="card" style="padding:12px;margin:6px 0">
        <b>${esc(when(v))}</b> <span class="small muted">${esc(label(v.reason))}</span>
        ${v.error?`<p class="small">${esc(t("Копия не прошла проверку целостности.","This backup failed its integrity check."))}</p>`:
        `<p class="small muted">${esc(t("Записей: ","Records: "))}${Number(v.grades)} · ${esc(t("Групп: ","Groups: "))}${Number(v.groups)} · ${esc(t("Студентов: ","Students: "))}${Number(v.students)}</p>
        <button class="btn sm" data-jv="${esc(v.id)}">${esc(t("Предпросмотр и восстановление","Preview and restore"))}</button>`}</div>`).join("")||`<p class="small muted">${esc(t("Версий пока нет.","No snapshots yet."))}</p>`;
      msg("");
      q("#jvRows").querySelectorAll("[data-jv]").forEach(b=>b.onclick=()=>restore(b.dataset.jv));
    }
    async function restore(id){
      if(busy||S.run?.running||S.state?.vault_locked){msg(t("Завершите проверку и разблокируйте профиль перед восстановлением.","Finish grading and unlock the profile before restoring."));return;}
      setBusy(true);try{
        msg(t("Проверяю копию…","Verifying snapshot…"));
        const v=await api("version_history_preview",{id});
        if(!m.el.isConnected||S.state?.vault_locked)return;
        const summary=`${t("Восстановить только журнал?","Restore the gradebook only?")}\n${when(v)} · ${label(v.reason)}\n${t("Записей: ","Records: ")}${v.grades}; ${t("групп: ","groups: ")}${v.groups}; ${t("студентов: ","students: ")}${v.students}.\n`+
        (v.damaged?t("Рабочий журнал повреждён. Исходные байты будут сохранены отдельно перед восстановлением.","The live gradebook is damaged. Original bytes will be preserved separately before recovery."):t("Текущая версия будет сохранена отдельно. Работы и настройки не изменятся.","The current version will be saved separately. Submissions and settings will not change."));
        if(!(await askConfirm(summary,{ok:t("Восстановить","Restore")}))) {msg(t("Восстановление отменено.","Restore cancelled."));return;}
        if(!m.el.isConnected||S.state?.vault_locked)return;
        msg(t("Восстанавливаю журнал…","Restoring gradebook…"));
        const st=await api("version_history_restore",{id,confirmed:true,digest:v.digest,current_token:v.current_token});
        if(!m.el.isConnected||S.state?.vault_locked)return;
        S.state=st;S.journal=null;updateRail();m.close();closeDrawer();go("journal");
        toast(t("Версия журнала восстановлена","Gradebook version restored"));
      }catch(e){msg(PVBackendMessages.translate(String(e)));}finally{if(m.el.isConnected)setBusy(false);}
    }
    q("#jvRefresh").onclick=async()=>{if(busy)return;setBusy(true);try{await render();}catch(e){msg(PVBackendMessages.translate(String(e)));}finally{setBusy(false);}};
    q("#jvManual").onclick=async()=>{if(busy)return;setBusy(true);try{msg(t("Создаю снимок…","Creating snapshot…"));await api("version_history_create");await render();msg(t("Снимок сохранён.","Snapshot saved."));}catch(e){msg(PVBackendMessages.translate(String(e)));}finally{setBusy(false);}};
    q("#jvClose").onclick=m.close;setBusy(true);try{await render();}catch(e){msg(PVBackendMessages.translate(String(e)));}finally{setBusy(false);}
  }
  return {open};
})();
