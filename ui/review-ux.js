// State is confined to the open submission. Durable drafts go through the
// backend vault, never Web Storage or a published grade.
var ReviewUX = (()=>{
 const t=(ru,en)=>PVI18n.t(ru,en);
 let active=null, focusMode=false;
 const tails=new Map();
 function editable(el){return !!el?.closest("input,textarea,select,[contenteditable=true],[contenteditable=''],[role=textbox]");}
 function panelPresent(){return !!document.querySelector(".modal-veil.on,.modal-veil[data-opening],.dv-veil");}
 function close(){
   const a=active;if(!a)return;active=null;a.close();
 }
 function mount(work,opts){
   close();
   const drawer=$("#drawer"),main=$("#app"),details=$(".wk-details",drawer),nav=$(".wk-nav",drawer);
   if(!details||!nav)return null;
   const beforeFocus=document.activeElement,wasInert=main.inert;
   let current=true,loaded=false,busy=false,dirty=false,version="",scope="",storedScope="",saved="",tail=Promise.resolve(),failed=false;
   const initial=opts.snapshot(),anonymous=BlindReview.active();
   let last=JSON.stringify(initial);
   drawer.classList.add("review-interactive");
   drawer.setAttribute("role","dialog");drawer.setAttribute("aria-modal","true");
   drawer.setAttribute("aria-label",t("Проверка одной работы","Review one submission"));
   main.inert=true;
   const focusBtn=document.createElement("button");
   focusBtn.type="button";focusBtn.id="reviewFocus";focusBtn.className="btn ghost sm lock-ok";nav.append(focusBtn);
   const title=$("h2",details);title?.classList.add("review-focus-kept");
   const grade=$("#wkGrade",details);
   for(let el=grade;el&&el!==$("#oralBox",details)?.previousElementSibling;el=el.nextElementSibling)el.classList.add("review-focus-kept");
   const tools=document.createElement("div");tools.className="review-draft-tools review-focus-kept";
   tools.innerHTML=`<p class="small review-shortcuts">${esc(t("2–5 — выбрать оценку · Ctrl+Enter — сохранить и далее · Alt+N — пропустить · Esc — выход","2–5 — choose a grade · Ctrl+Enter — save and next · Alt+N — skip · Esc — exit"))}</p>
   <div role="status" id="reviewDraftStatus" aria-live="polite" class="small muted">${esc(t("Загружаю черновик…","Loading draft…"))}</div>
   <div class="section-actions">${opts.previous?`<button type="button" class="btn sm lock-ok" id="reviewPrevious" title="${esc(t("Перейти назад, сохранив черновик без подтверждения оценки","Go back, retaining the draft without confirming the grade"))}">${esc(t("← Предыдущая","← Previous"))}</button>`:""}<button type="button" class="btn sm lock-ok" id="reviewDiscard" hidden>${esc(t("Удалить черновик","Discard draft"))}</button><button type="button" class="btn sm lock-ok" id="reviewSkip">${esc(opts.next?t("Пропустить и далее","Skip and next"):t("Пропустить и закрыть","Skip and close"))}</button></div>`;
   grade.before(tools);
   const status=$("#reviewDraftStatus",tools),discard=$("#reviewDiscard",tools),skip=$("#reviewSkip",tools),previous=$("#reviewPrevious",tools);
   const comment=$("#ovrComment",details);
   comment.setAttribute("aria-label",t("Комментарий в ведомость","Grade report comment"));
   const voice=document.createElement("button");
   voice.type="button";voice.className="btn ghost sm lock-ok";voice.id="reviewVoice";voice.textContent=t("Голосовой комментарий","Voice comment");
   $("#ovrRemarks",details).before(voice);voice.hidden=anonymous;
   // New source edits are always local text; no draft submission by this action.
   let ticket="";
   const cancelVoice=()=>{if(ticket&&TAURI)void TAURI.core.invoke("chat_review_voice_cancel",{ticket}).catch(()=>{});ticket="";};
   voice.onclick=async()=>{
      if(!current||busy||anonymous||comment.readOnly||S.state?.vault_locked)return;
      if(!TAURI){status.textContent=t("Запись с микрофона доступна в установленном приложении. Черновик можно набрать вручную.","Voice recording is available in the installed application. You can type the draft here.");return;}
      try{
        ticket=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,"0")).join("");
        await flushChatTheme();
        await TAURI.core.invoke("chat_open",{context:JSON.stringify({mode:"global",refs:[],section:"review_voice",ticket})});
      }catch(e){ticket="";toast(String(e),"err");}
   };
   const receiveVoice=event=>{
     if(!current||!ticket||event?.ticket!==ticket||S.state?.vault_locked)return;
     ticket="";
     const text=typeof event.text==="string"?event.text.trim():"";
     if(!text)return;
     const at=comment.selectionEnd??comment.value.length, join=at>0&&!/\s/.test(comment.value[at-1])?" ":"";
     comment.setRangeText(join+text+(at<comment.value.length&&!/\s/.test(comment.value[at])?" ":""),at,at,"end");
     comment.focus();comment.dispatchEvent(new Event("input",{bubbles:true}));
   };
   const updateMode=(on,move=true)=>{
      focusMode=on;drawer.classList.toggle("review-focus",on);focusBtn.setAttribute("aria-pressed",String(on));
      focusBtn.textContent=on?t("Выйти из фокуса","Exit focus"):t("Режим фокус","Focus mode");
      if(move){details.scrollTop=0;focusBtn.focus({preventScroll:true});}
   };
   focusBtn.onclick=()=>updateMode(!focusMode);
   updateMode(focusMode,false);
   function note(s){if(current)status.textContent=s;}
   let queued=null, writing=false;
   function store(snapshot){
      if(!scope)return;
      const encoded=JSON.stringify(snapshot);
      if(encoded===saved&&!failed&&!writing)return;
      queued=snapshot;dirty=true;
      note(t("Сохраняю черновик…","Saving draft…"));
      if(writing)return;
      writing=true;
      // Coalesce rapid keystrokes while one atomic write is pending, but never
      // postpone the first write or lose the newest queued edit on close.
      const operation=tail.catch(()=>{}).then(async()=>{
         while(queued){
           const data=queued;queued=null;
           const text=JSON.stringify(data);
           if(text===saved&&!failed)continue;
           const r=await api("review_draft_set",{id:work.id,scope,version,draft:data});
           version=r.version;storedScope=scope;saved=text;failed=false;
         }
         if(current){discard.hidden=false;note(t("Черновик сохранён локально. Оценка ещё не подтверждена.","Draft saved locally. The grade is not confirmed."));}
         return true;
      }).catch(e=>{failed=true;queued=null;note(t("Черновик не сохранён. Проверьте доступ к профилю и повторите изменение.","Draft not saved. Check access to your profile and try editing again."));if(!current&&!S.state?.vault_locked)toast(t("Не удалось сохранить черновик.","Could not save your draft."),"err");return false;}).finally(()=>{writing=false;});
      tail=operation;tails.set(work.id,tail);void tail.finally(()=>{if(tails.get(work.id)===operation)tails.delete(work.id);});
   }
   function changed(){
      if(!current||busy||anonymous)return;
      const data=opts.snapshot(),encoded=JSON.stringify(data);
      if(encoded===last)return;
      last=encoded;dirty=true;
      if(loaded)store(data);
   }
   const onGradeClick=e=>{if(e.target.closest("#ovr [data-g],#ovrViol [data-v]"))changed();};
   details.addEventListener("click",onGradeClick);
   comment.addEventListener("input",changed);$("#ovrAny",details).addEventListener("input",changed);
   const loadButtons=[$("#ovrSave",details),$("#ovrNext",details),skip,previous].filter(b=>b&&!b.disabled);
   loadButtons.forEach(b=>b.disabled=true);
   const inProgress=tails.get(work.id)||Promise.resolve();
   const ready=inProgress.catch(()=>{}).then(async()=>{
      if(anonymous){note(t("В режиме без имён личные черновики скрыты. Верните имена, чтобы восстановить или сохранить черновик.","Personal drafts are hidden in anonymous review. Restore names to access and save drafts."));return;}
      if(!current&&!dirty)return;
      const r=await api("review_draft_get",{id:work.id,review_token:work.review_token});
      version=r.version||"";scope=r.scope||"";storedScope=r.stored_scope||scope;
      saved=r.draft?JSON.stringify(r.draft):JSON.stringify(initial);loaded=true;
      if(r.draft&&!dirty&&current){opts.restore(r.draft);last=JSON.stringify(opts.snapshot());discard.hidden=false;note(t("Восстановлен черновик. Оценка ещё не подтверждена.","Draft restored. The grade is not confirmed."));}
      else if(dirty)store(opts.snapshot());
      else if(r.stale&&current){discard.hidden=false;note(t("Найден черновик прежней версии работы. Он не применён.","A draft belongs to an older review revision. It was not applied."));}
      else note(t("Изменения сохраняются в черновик. Оценка попадёт в результаты только после «Сохранить».","Edits are saved as a draft. The grade is recorded only when you choose Save."));
   }).catch(()=>{failed=true;note(t("Черновик недоступен. Вы можете сохранить оценку вручную.","Draft unavailable. You can still save the grade manually."));}).finally(()=>{if(current)loadButtons.forEach(b=>b.disabled=false);});
   tails.set(work.id,ready);void ready.finally(()=>{if(tails.get(work.id)===ready)tails.delete(work.id);});
   async function flush(){
      await ready;
      if(anonymous)return true;
      if(!loaded)return !dirty;
      if(failed&&dirty)store(opts.snapshot());
      const pending=tail;await pending;
      if(tail!==pending)await tail;
      return !failed;
   }
   discard.onclick=async()=>{
     if(busy||!current||!await askConfirm(t("Удалить несохранённый черновик этой работы? Подтверждённая оценка не изменится.","Discard this review draft? The confirmed grade will not change.")))return;
     if(!current)return;
     busy=true;
     try{
       await flush();
       await api("review_draft_clear",{id:work.id,scope:storedScope,version});
       version="";saved=last=JSON.stringify(initial);dirty=failed=false;opts.restore(initial);discard.hidden=true;
       note(t("Черновик удалён. Подтверждённая оценка не изменена.","Draft discarded. The confirmed grade is unchanged."));
     }catch(e){toast(String(e),"err");}finally{busy=false;}
   };
   const navigate=async action=>{
     if(!current||busy)return;
     busy=true;skip.disabled=true;if(previous)previous.disabled=true;
     try{if(await flush()&&current)await action();}finally{busy=false;if(current){skip.disabled=false;if(previous)previous.disabled=false;}}
   };
   skip.onclick=()=>navigate(opts.skip);
   if(previous)previous.onclick=()=>navigate(opts.previous);
   function keys(e){
      if(!current||panelPresent()||!drawer.classList.contains("on")||e.defaultPrevented||e.isComposing||e.repeat)return;
      if(e.key==="Escape"&&focusMode){e.preventDefault();e.stopImmediatePropagation();updateMode(false);return;}
      if(e.key==="Tab"&&!e.ctrlKey&&!e.metaKey&&!e.altKey){
         const items=[...drawer.querySelectorAll("button,input,textarea,select,a[href],summary,[tabindex]")].filter(x=>x.tabIndex>=0&&!x.matches(":disabled")&&!x.closest("[inert],[hidden]")&&x.getClientRects().length&&getComputedStyle(x).visibility==="visible");
         const i=items.indexOf(document.activeElement);
         if(!items.length||i<0||(e.shiftKey?i===0:i===items.length-1)){e.preventDefault();(items[e.shiftKey?items.length-1:0]||focusBtn).focus();}
         return;
      }
      if(!drawer.contains(document.activeElement)||editable(e.target)||e.shiftKey)return;
      if((e.ctrlKey||e.metaKey)&&!e.altKey&&e.key==="Enter"){e.preventDefault();e.stopImmediatePropagation();$("#ovrNext",details).click();}
      else if(e.altKey&&!e.ctrlKey&&!e.metaKey&&e.code==="KeyN"){e.preventDefault();e.stopImmediatePropagation();skip.click();}
      else if(!e.altKey&&!e.ctrlKey&&!e.metaKey&&/^[2-5]$/.test(e.key)){
         const button=$('#ovr [data-g="'+e.key+'"]',details);if(button&&!button.disabled){e.preventDefault();e.stopImmediatePropagation();button.click();}
      }
   }
   document.addEventListener("keydown",keys,true);
   const controller={
      receiveVoice,
      async beforeCommit(){
        busy=true;
        for(const node of details.querySelectorAll("#ovr [data-g],#ovrAny,#ovrComment,#ovrViol [data-v],#reviewVoice,#reviewDiscard,#reviewSkip,#reviewPrevious")){
          if(!node.disabled){node.disabled=true;node.dataset.draftCommitDisabled="";}
        }
        await flush();
      },
      afterFailure(){
        busy=false;
        for(const node of details.querySelectorAll("[data-draft-commit-disabled]")){delete node.dataset.draftCommitDisabled;node.disabled=false;}
      },
      async afterCommit(){
          if(!version)return;
          try{await api("review_draft_clear",{id:work.id,scope:storedScope,version});version="";}
          catch(e){toast(t("Оценка сохранена, но старый черновик не удалён.","Grade saved, but the old draft could not be removed."),"err");}
      },
      close(){
         current=false;cancelVoice();
         details.removeEventListener("click",onGradeClick);comment.removeEventListener("input",changed);
         document.removeEventListener("keydown",keys,true);
         main.inert=wasInert;drawer.classList.remove("review-interactive","review-focus");
         drawer.removeAttribute("role");drawer.removeAttribute("aria-modal");drawer.removeAttribute("aria-label");
         if(beforeFocus?.isConnected&&!beforeFocus.closest("[inert]")&&!S.state?.vault_locked)beforeFocus.focus({preventScroll:true});
      },
   };
   active=controller;
   focusBtn.focus({preventScroll:true});
   return controller;
 }
 return {mount,close,receiveVoice:event=>active?.receiveVoice(event),active:()=>!!active};
})();
