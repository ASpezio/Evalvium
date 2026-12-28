"use strict";
// Сигналы проверки отделены от старых пакетов щелчков интерфейса.
const SoundStudio = (() => {
  const events = () => ({ checked:uiTextSoundStudio("Проверена работа", "Submission graded"), batch:uiTextSoundStudio("Проверена группа", "Group graded"), warning:uiTextSoundStudio("Ловушки, признаки ИИ или плагиата", "Traps, signs of AI use or plagiarism"), error:uiTextSoundStudio("Ошибка проверки или подключения", "Grading or connection error") });
  const schemes = () => ({
    academic:[uiTextSoundStudio("Академический · мягкие аккорды", "Academic · soft chords"),"triangle",1,0.038,0.70,2400],
    zen:[uiTextSoundStudio("Дзен · колокольчики", "Zen · bells"),"sine",1.5,0.13,1.3,4400],
    synth:[uiTextSoundStudio("Синтвейв", "Synthwave"),"sawtooth",0.5,0.085,0.82,850],
    minimal:[uiTextSoundStudio("Минимализм", "Minimal"),"sine",1,0.015,0.27,1600],
    silent:[uiTextSoundStudio("Без звука", "Silent")],
  });
  const cache = new Map(), pending = new Map();
  const scheme = () => Object.hasOwn(schemes(), settings().sound_scheme) ? settings().sound_scheme : "academic";
  const library = () => Array.isArray(settings().sound_library) ? settings().sound_library : [];
  const binding = id => settings().sound_bindings?.[id] || "";
  const waves = ["sine","triangle","sawtooth","square"];
  const ranges = {freq:[60,4000],start:[0,3],duration:[0.08,2],gain:[0.01,0.3],filterFreq:[100,10000]};
  const valid = notes => Array.isArray(notes) && notes.length>=1 && notes.length<=12 &&
    notes.every(n=>n && waves.includes(n.type) && Object.entries(ranges).every(([k,[lo,hi]])=>Number.isFinite(n[k]) && n[k]>=lo && n[k]<=hi));
  function standard(id) {
    const [,type,scale,delay,duration,filterFreq]=schemes()[scheme()];
    const chords={checked:[392,494,587],batch:[392,494,587,784,988],warning:[440,523,659,622],error:[392,330,247]};
    const notes=chords[id].slice(0,scheme()==="minimal"?2:5);
    return notes.map((f,i)=>({freq:f*scale,type,start:i*delay,duration,gain:type==="sawtooth"?0.075:0.14,filterFreq}));
  }

  // Короткая атака, спад, удержание и плавное отпускание. Суммарный пик аккорда ограничен.
  function synth(ctx, notes, volume) {
    if(!valid(notes)) throw Error(uiTextSoundStudio("Неверные параметры звука", "Invalid sound settings"));
    const factor=volume*Math.min(1,0.38/notes.reduce((s,n)=>s+n.gain,0));
    const base=ctx.currentTime+0.012;
    for(const n of notes) {
      const osc=ctx.createOscillator(),filter=ctx.createBiquadFilter(),amp=ctx.createGain();
      const t=base+n.start, end=t+n.duration, peak=n.gain*factor;
      osc.type=n.type;osc.frequency.value=n.freq;
      filter.type="lowpass";filter.frequency.value=n.filterFreq;filter.Q.value=0.55;
      const g=amp.gain;
      g.setValueAtTime(0,t);
      g.linearRampToValueAtTime(peak,t+Math.min(0.026,n.duration*0.13));
      g.exponentialRampToValueAtTime(peak*0.53,t+n.duration*0.28);
      g.linearRampToValueAtTime(peak*0.44,t+n.duration*0.55);
      g.exponentialRampToValueAtTime(0.00001,end-0.007);
      g.linearRampToValueAtTime(0,end);
      osc.connect(filter).connect(amp).connect(ctx.destination);osc.start(t);osc.stop(end+0.005);
    }
  }
  async function decode(ctx,bytes) {
    const audio=await ctx.decodeAudioData(bytes);
    if(!(audio.duration>0 && audio.duration<=10 && audio.numberOfChannels<=2)) throw Error(uiTextSoundStudio("Выберите сигнал до 10 секунд, моно или стерео", "Choose a mono or stereo sound up to 10 seconds long"));
    return audio;
  }
  async function play(id, preset=null, test=false) {
    let volume=Math.min(1,Math.max(0,SND.volume()));
    if(!SND.enabled() || !volume || scheme()==="silent") {
      if(test)throw Error(uiTextSoundStudio("Включите звук и проверьте громкость и схему", "Enable sound and check the volume and sound scheme"));
      return;
    }
    const ctx=SND.ac();
    if(!ctx)throw Error(uiTextSoundStudio("Воспроизведение звука недоступно", "Sound playback unavailable"));
    const key=binding(id);
    if(!preset && key.startsWith("file:")){
      if(SND.freshFileSounds||!cache.has(id)){
        if(!pending.has(id)) pending.set(id,api("sound_read",{event:id,ext:key.slice(5)})
          .then(r=>decode(ctx,Uint8Array.from(atob(r.data), c=>c.charCodeAt(0)).buffer))
          .finally(()=>pending.delete(id)));
        const buffer=await pending.get(id);
        volume=Math.min(1,Math.max(0,SND.volume()));
        if(binding(id)!==key || !SND.enabled() || !volume || scheme()==="silent" || (!test&&settings().sound_events?.[SND.groups[id]]===false))return;
        cache.set(id,buffer);
      }
      const source=ctx.createBufferSource(),amp=ctx.createGain();
      source.buffer=cache.get(id);const t=ctx.currentTime,d=source.buffer.duration,fade=Math.min(0.02,d/3);
      amp.gain.setValueAtTime(0,t);amp.gain.linearRampToValueAtTime(volume,t+fade);
      amp.gain.setValueAtTime(volume,t+d-fade);amp.gain.linearRampToValueAtTime(0,t+d);
      source.connect(amp).connect(ctx.destination);source.start();return;
    }
    const custom=preset || library().find(p=>p.id===key);
    synth(ctx,custom?custom.notes:standard(id),volume);
  }

  function mount(el) {
    let drafts=[];
    const one=s=>$(s,el);
    const bind=async(id,key)=>saveSettings({sound_bindings:{[id]:key}});
    PVI18n.renderHTML(el, () => `<label class="field"><span>${uiTextSoundStudio("Схема проверки", "Grading sound scheme")}</span><select id="sndScheme" class="input select">
      ${Object.entries(schemes()).map(([id,[label]])=>`<option value="${id}" ${scheme()===id?"selected":""}>${label}</option>`).join("")}</select></label>
      <small class="muted">${uiTextSoundStudio("Свои файлы: MP3, WAV, OGG до 2 МБ и 10 секунд. Копии сохраняются в данных приложения.", "Custom files: MP3, WAV or OGG, up to 2 MB and 10 seconds. Copies are stored in the app’s data.")}</small>
      <div id="sndRows"></div>
      <label class="field"><span>${uiTextSoundStudio("Пожелания к звуку (необязательно)", "Sound preferences (optional)")}</span>
      <input id="sndWish" class="input" maxlength="400" placeholder="${uiTextSoundStudio("Например, тихая калимба с коротким эхом", "For example, quiet kalimba with a short echo")}"></label>
      <small class="muted">${uiTextSoundStudio("Модель шага 3 получит только описание звука и пожелание.", "The model from step 3 will receive only the sound description and your preference.")}</small>
      <button id="sndGenerate" class="btn">${uiTextSoundStudio("✨ Накидать звуков через ИИ", "✨ Suggest sounds with AI")}</button>
      <div id="sndMessage" role="status" class="small"></div><div id="sndDrafts"></div><div id="sndLibrary"></div>`);
    const status = text => one("#sndMessage").textContent=text;
    const listen = async(id,preset) => {try{await play(id,preset,true);status("");}catch(err){status(String(err));}};
    const card = (p,i,saved) => `<div class="snd-row"><b>${esc(p.name)}</b><small class="muted">${esc(events()[p.event])}</small>
      <button class="btn sm" data-audition="${i}">${uiTextSoundStudio("▶ Прослушать", "▶ Listen")}</button>
      <button class="btn sm" data-keep="${i}">${saved?uiTextSoundStudio("Удалить", "Delete"):uiTextSoundStudio("Сохранить в библиотеку", "Save to library")}</button></div>`;
    function draw() {
      const sounds=library();
      PVI18n.renderHTML(one("#sndRows"), () => Object.entries(events()).map(([id,label])=>{
        const key=binding(id),file=key.startsWith("file:");
        return `<div class="snd-row" data-signal="${id}"><b>${label}</b>
          <select class="select input sm" aria-label="${label}"><option value="">${uiTextSoundStudio("По схеме", "From scheme")}</option>
            ${file?`<option selected value="${esc(key)}">${uiTextSoundStudio("Свой файл ·", "Custom file ·")} ${esc(key.slice(5).toUpperCase())}</option>`:""}
            ${sounds.map(p=>`<option value="${esc(p.id)}" ${p.id===key?"selected":""}>${esc(p.name)}</option>`).join("")}
          </select>
          <input type="file" accept=".mp3,.wav,.ogg" hidden><button class="btn sm" data-upload>${uiTextSoundStudio("Загрузить файл", "Upload file")}</button>
          <button class="btn sm" data-listen>${uiTextSoundStudio("▶ Прослушать", "▶ Listen")}</button><button class="btn ghost sm" data-reset>${uiTextSoundStudio("Сбросить на стандартный", "Reset to default")}</button>
          <small role="status"></small></div>`;
      }).join(""));
      $$("[data-signal]",el).forEach(row=>{
        const id=row.dataset.signal;
        const input=$("input",row);
        $("select",row).onchange=async e=>{await bind(id,e.target.value);draw();};
        $("[data-reset]",row).onclick=async()=>{await bind(id,"");cache.delete(id);draw();};
        $("[data-listen]",row).onclick=()=>listen(id);
        $("[data-upload]",row).onclick=()=>input.click();
        input.onchange=async()=>{
          const file=input.files[0];if(!file)return;
          const ext=file.name.split(".").pop().toLowerCase();
          try{
            if(!["wav","ogg","mp3"].includes(ext)||!file.size||file.size>2*1024*1024)throw Error(uiTextSoundStudio("Нужен файл MP3, WAV или OGG до 2 МБ", "Choose an MP3, WAV or OGG file up to 2 MB"));
            const buffer=await decode(SND.ac(),await file.arrayBuffer());
            const data=await new Promise((ok,fail)=>{
              const reader=new FileReader();reader.onload=()=>ok(reader.result.split(",")[1]);
              reader.onerror=()=>fail(reader.error);reader.readAsDataURL(file);
            });
            await api("sound_store",{event:id,ext,data});
            cache.set(id,buffer);
            await bind(id,"file:"+ext);draw();
          }catch(err){$("small",row).textContent=String(err);input.value="";}
        };
      });
      for(const saved of [false,true]){
        const list=saved?sounds:drafts,box=one(saved?"#sndLibrary":"#sndDrafts");
        PVI18n.renderHTML(box, () => list.length?`<b>${saved?uiTextSoundStudio("Библиотека · выберите звук в строке события", "Library · choose a sound in an event row"):uiTextSoundStudio("Предпросмотр звуков", "Sound preview")}</b>${list.map((p,i)=>card(p,i,saved)).join("")}`:"");
        $$("[data-audition]",box).forEach(b=>b.onclick=()=>{const p=list[+b.dataset.audition];listen(p.event,p);});
        $$("[data-keep]",box).forEach(b=>b.onclick=async()=>{
          const i=+b.dataset.keep,p=list[i];b.disabled=true;
          if(saved){
            const bindings=Object.fromEntries(Object.keys(events()).filter(id=>binding(id)===p.id).map(id=>[id,""]));
            await saveSettings({sound_library:sounds.filter(x=>x.id!==p.id),sound_bindings:bindings});
          }else if(sounds.length>=50)status(uiTextSoundStudio("Библиотека заполнена (50 звуков). Удалите ненужные.", "Library full (50 sounds). Remove sounds you no longer need."));
          else if(await saveSettings({sound_library:[...sounds,{...p,id:"preset:"+crypto.randomUUID()}]})) drafts.splice(i,1);
          draw();
        });
      }
    }
    one("#sndScheme").onchange=async e=>{await saveSettings({sound_scheme:e.target.value});};
    one("#sndGenerate").onclick=async e=>{
      const btn=e.currentTarget;btn.disabled=true;status(uiTextSoundStudio("Модель подбирает ноты…", "The model is choosing notes…"));
      try{
        const r=await api("sound_generate",{wish:one("#sndWish").value});
        drafts=r.presets;draw();status(uiTextSoundStudio("Прослушайте сигналы и сохраните понравившиеся.", "Preview the sounds and save the ones you like."));
      }catch(err){status(String(err));}finally{btn.disabled=false;}
    };
    draw();
  }
  return {mount,play,scheme};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextSoundStudio(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
