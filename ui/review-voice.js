/* A protected chat WebView owns microphone access. This separate tool does not
   create a thread, append chat text, start a model, or write raw audio to disk. */
var ReviewVoice=(()=>{
 const t=(ru,en)=>PVI18n.t(ru,en);
 let running=null;
 function node(tag,text){const n=document.createElement(tag);if(text)n.textContent=text;return n;}
 async function open(ticket,deps){
   if(running||!deps.native)return;
   let aborted=false;
   const pending={ticket,cancel:()=>{aborted=true;void deps.api("review_voice_cancel",{ticket}).catch(()=>{});}};
   running=pending;
   let config;
   try{config=await deps.api("review_voice_begin",{ticket});}
   catch(_){if(running===pending)running=null;return;}
   if(aborted||running!==pending){if(running===pending)running=null;return;}
   const d=node("dialog");d.id="reviewVoiceDialog";d.setAttribute("aria-label",t("Голосовой комментарий","Voice comment"));
   const title=node("h2",t("Голосовой комментарий","Voice comment")),info=node("p",
      t("Запись не сохраняется и не отправляется модели проверки. Звук передаётся только выбранному локальному сервису распознавания после остановки и вашего нажатия.","The recording is not stored or sent to the grading model. Audio is sent only to the selected local speech service, after recording stops and you choose to transcribe."));
   const backend=node("p",config.configured?config.url+" · "+config.model:t("Настройте запущенный на этом ПК Whisper/совместимый сервис. Поддерживается локальный HTTP /audio/transcriptions и имя модели. Облачные сервисы недоступны для комментариев.","Configure a running Whisper-compatible speech service on this computer with a local HTTP /audio/transcriptions endpoint and model name. Cloud speech services cannot be used for review comments."));
   const audio=node("audio");audio.controls=true;audio.hidden=true;audio.setAttribute("aria-label",t("Прослушать запись","Play the recording"));
   const label=node("label",t("Распознанный текст — отредактируйте перед вставкой","Transcribed text — edit before inserting"));
   label.className="form-field";
   const text=node("textarea");text.id="reviewVoiceText";text.rows=5;text.maxLength=20000;text.className="input";label.append(text);
   const actions=node("div");actions.className="review-voice-actions";
   function button(id,ru,en){const b=node("button",t(ru,en));b.id=id;b.type="button";b.className="btn sm";actions.append(b);return b;}
   const start=button("reviewVoiceStart","Записать","Record"),stop=button("reviewVoiceStop","Остановить","Stop"),transcribe=button("reviewVoiceRecognize","Распознать локально","Transcribe locally"),
     setup=button("reviewVoiceSetup","Настроить сервис","Set up local service"),insert=button("reviewVoiceInsert","Вставить в черновик","Insert into draft"),cancel=button("reviewVoiceCancel","Отмена","Cancel");
   const status=node("p");status.setAttribute("role","status");status.setAttribute("aria-live","polite");status.id="reviewVoiceStatus";
   d.append(title,info,backend,actions,audio,label,status);document.body.append(d);
   let closed=false,busy=false,recording=false,blob=null,url="",stream=null,capture=null,timer=null,epoch=0,resolve,serial=0;
   const done=new Promise(r=>resolve=r);
   function update(){
     start.disabled=!config.configured||busy||recording;
     stop.disabled=!recording;
     transcribe.disabled=!config.configured||!blob||busy||recording;
     setup.hidden=config.configured;setup.disabled=busy||recording;
     insert.disabled=!config.configured||!text.value.trim()||recording||busy;
     text.disabled=recording||busy;
   }
   function release(discard=false){
     clearTimeout(timer);capture?.stop(discard);capture=null;deps.releaseTracks(stream);stream=null;recording=false;
   }
   function dropAudio(){if(url)URL.revokeObjectURL(url);url="";blob=null;audio.pause();audio.removeAttribute("src");audio.hidden=true;}
   async function finish(accepted=false,configure=false){
     if(closed)return;closed=true;serial++;release(true);dropAudio();
     try{if(!accepted)await deps.api("review_voice_cancel",{ticket,keep_chat:configure});}catch(_){}
     text.value="";if(d.open)d.close();d.remove();running=null;resolve();
     if(configure)await deps.configureStt();
   }
   running={cancel:()=>void finish(),ticket};d.addEventListener("cancel",e=>{e.preventDefault();void finish();});
   cancel.onclick=()=>finish();setup.onclick=()=>finish(false,true);
   text.oninput=update;
   start.onclick=async(e)=>{
     if(!e.isTrusted||start.disabled||closed)return;
     busy=true;update();const generation=++serial;
     status.textContent=t("Ожидаю разрешение на микрофон…","Requesting microphone permission…");
     try{
       const arm=await deps.api("mic_arm",{action:"record-button"});if(closed||generation!==serial)return;
       const input=await deps.openInput();if(closed||generation!==serial){deps.releaseTracks(input);return;}
       stream=input;epoch=arm.capture_epoch;
       await deps.acknowledgeMic(arm);if(closed||generation!==serial){release(true);return;}
       const mime=["audio/webm;codecs=opus","audio/ogg;codecs=opus","audio/mp4","audio/webm","audio/wav"].find(type=>globalThis.MediaRecorder?.isTypeSupported(type));
       if(!mime)throw Error(t("Формат записи микрофона не поддерживается.","No supported microphone recording format."));
       dropAudio();busy=false;recording=true;
       capture=ChatDictation.capture(stream,mime,false,{
         enqueue(part){if(!closed&&generation===serial){blob=part;url=URL.createObjectURL(part);audio.src=url;audio.hidden=false;}},
         done(){if(!closed&&generation===serial){clearTimeout(timer);recording=busy=false;capture=null;stream=null;status.textContent=blob?t("Запись готова. Прослушайте и нажмите «Распознать локально».","Recording ready. Listen and choose Transcribe locally."):t("Запись пуста. Повторите.","Recording empty. Try again.");update();}},
         error(message){release(true);if(!closed){busy=false;status.textContent=message;update();}},
         hasRoom:()=>true,full:()=>{}
       });
       timer=setTimeout(()=>{if(recording){busy=true;release(false);update();}},Math.min(60000,ChatDictation.maxMs));
       status.textContent=t("Идёт запись (до 60 секунд). Нажмите «Остановить».","Recording (up to 60 seconds). Choose Stop.");update();
     }catch(e){if(!closed){release(true);busy=false;status.textContent=deps.micProblem(e);update();}}
   };
   stop.onclick=()=>{if(recording){busy=true;status.textContent=t("Завершаю запись…","Finishing recording…");release(false);update();}};
   transcribe.onclick=async()=>{
      if(!blob||closed||busy||recording)return;
      busy=true;update();const generation=serial;
      try{
        status.textContent=t("Распознаю на локальном сервисе…","Transcribing on the local service…");
        const bytes=new Uint8Array(await blob.arrayBuffer());if(closed||generation!==serial)return;
        const result=await deps.invoke(bytes,{"x-review-ticket":ticket,"x-chat-capture":String(epoch),"x-stt-url":config.url,"x-stt-model":config.model,"x-stt-mime":blob.type,"x-stt-consent":"no"});
        if(closed||generation!==serial)return;
        const raw=typeof result.text==="string"?result.text.trim():"";
        if(!raw)status.textContent=t("Речь не распознана. Попробуйте ещё раз.","No speech recognized. Try again.");
        else {text.value=raw.slice(0,text.maxLength);status.textContent=t("Проверьте текст. Только кнопка вставки добавит его в черновик оценки.","Check the text. Only Insert will add it to the review draft.");}
      }catch(_){if(!closed)status.textContent=t("Локальный сервис не ответил или отклонил запись. Проверьте адрес, модель и формат.","The local service did not respond or rejected the recording. Check its address, model and format.");}
      finally{if(!closed){busy=false;update();}}
   };
   insert.onclick=async()=>{
     if(insert.disabled||closed)return;
     busy=true;update();
     try{await deps.api("review_voice_return",{ticket,text:text.value,confirmed:true});await finish(true);}
     catch(_){if(!closed){busy=false;update();status.textContent=t("Карточка недоступна. Текст не был добавлен.","The review is no longer available. Text was not inserted.");}}
   };
   update();d.showModal();(config.configured?start:setup).focus();
   return done;
 }
 return {open,active:()=>!!running,cancel:ticket=>{if(!ticket||running?.ticket===ticket)running?.cancel();}};
})();
