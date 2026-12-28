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
        <button class="btn sm" data-read="${esc(v.id)}">${esc(t("Открыть только для чтения","Open read-only"))}</button> <button class="btn sm" data-jv="${esc(v.id)}">${esc(t("Предпросмотр и восстановление","Preview and restore"))}</button>`}</div>`).join("")||`<p class="small muted">${esc(t("Версий пока нет.","No snapshots yet."))}</p>`;
      msg("");
      q("#jvRows").querySelectorAll("[data-read]").forEach(b=>b.onclick=()=>read(b.dataset.read));
      q("#jvRows").querySelectorAll("[data-jv]").forEach(b=>b.onclick=()=>restore(b.dataset.jv));
    }
    async function read(id){
      let offset=0,digest="";
      const r=simpleModal(t("Копия журнала · только чтение","Gradebook snapshot · read-only"),'<p class="small muted" role="status"></p><div class="table-wrap" data-rows></div>',{width:850,foot:`<button class="btn" data-prev>${t("Назад","Previous")}</button><button class="btn" data-next>${t("Далее","Next")}</button><button class="btn" data-export>${t("Сохранить копию CSV…","Save a CSV copy…")}</button><button class="btn primary" data-done>${t("Закрыть","Close")}</button>`});
      const el=r.el, $r=k=>el.querySelector(k), status=$r('[role=status]');let loading=false;
      async function page(n){
        if(loading)return;loading=true;status.textContent=t("Читаю проверенную копию…","Reading the verified snapshot…");
        try{
          const data=await api("version_history_read",{id,offset:n,...(digest?{digest}:{})});
          if(!el.isConnected)return;digest=data.digest;offset=n;
          $r("[data-rows]").innerHTML='<table class="grid"><thead><tr>'+[t("Группа","Group"),t("Студент","Student"),t("Задание","Assignment"),t("Оценка","Grade"),t("Комментарий","Comment")].map(x=>'<th>'+esc(x)+'</th>').join("")+'</tr></thead><tbody>'+data.rows.map(x=>'<tr>'+[x.group,x.student,x.code,x.grade??"",x.comment].map(v=>'<td>'+esc(String(v))+'</td>').join("")+'</tr>').join("")+'</tbody></table>';
          $r("[data-prev]").disabled=offset===0;$r("[data-next]").disabled=offset+data.rows.length>=data.grades;
          status.textContent=`${t("Записей в копии","Snapshot records")}: ${data.grades}. ${t("Рабочий журнал не меняется.","The live gradebook is unchanged.")}`;
        }catch(e){status.textContent=PVBackendMessages.translate(String(e));}finally{loading=false;}
      }
      $r("[data-prev]").onclick=()=>page(Math.max(0,offset-100));$r("[data-next]").onclick=()=>page(offset+100);$r("[data-done]").onclick=r.close;
      $r("[data-export]").onclick=async()=>{
        if(loading||!digest)return;
        loading=true;
        try{
          const ok=await askConfirm(t("Сохранить открытые оценки, ФИО и отзывы в отдельный незашифрованный CSV? Не передавайте его посторонним.","Save names, grades and comments in a separate unencrypted CSV? Do not share it with unauthorized recipients."));
          if(!ok||!el.isConnected)return;
          const path=await pickSave("Evalvium-gradebook-copy.csv","csv");
          if(!path||!el.isConnected)return;
          const x=await api("version_history_export",{id,digest,confirmed:true,path});if(el.isConnected)status.textContent=t("Сохранено: ","Saved: ")+x.path;
        }catch(e){status.textContent=PVBackendMessages.translate(String(e));}finally{loading=false;}
      };await page(0);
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
