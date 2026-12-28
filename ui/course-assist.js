/* Local course assistance. No direct network requests, no automatic changes to a rubric. */
window.CourseAssist = (() => {
  const T=(ru,en)=>checkingText(ru,en);
  const el=id=>document.getElementById(id);
  const box=()=>el("courseAssistOut");
  const err=e=>{if(box())box().textContent=String(e);};
  const run=fn=>async()=>{try{await fn();}catch(e){err(e);}};
  const courseId=()=>el("caScope").value;
  async function documents(file){
    if(file.size>20*1024*1024)throw Error(T("Файл больше 20 МБ","File exceeds 20 MB"));
    if(!/\.pdf$/i.test(file.name))return [{page:0,text:await file.text()}];
    const bytes=new Uint8Array(await file.arrayBuffer());let encoded="";
    for(let i=0;i<bytes.length;i+=0x6000)encoded+=String.fromCharCode(...bytes.subarray(i,i+0x6000));
    const r=await api("pdf_native_text",{b64:btoa(encoded)});
    if(r.backend!=="pdfium-8216-confined")throw Error(T("Защищённое чтение PDF недоступно","Confined PDF reading unavailable"));
    if(r.page_count>300)throw Error(T("PDF длиннее 300 страниц. Разделите его.","Split PDFs longer than 300 pages."));
    let rows=[],n=0;
    for(const p of r.pages){n+=p.text.length;if(n>160000)throw Error(T("Слишком много текста. Выберите раздел курса.","Too much text. Choose a course section."));rows.push({page:p.page,text:p.text});}
    return rows;
  }
  async function open(preferred=""){
    const state=await api("course_assist_state"),opt=settings().ai_assist||{}, group=sets();
    const scope=group.find(s=>s.id===preferred)?.id||group[0]?.id||"";
    openDrawer(`<h2>${T("Помощник проверки","Grading assistant")}</h2>
      <p class="small muted">${T("Никаких запросов к моделям из этого окна. Настройки действуют только при явно запущенной проверке или пробном прогоне.","This window makes no model requests. Options take effect only when you explicitly start grading or a trial.")}</p>
      <div class="field"><label>${T("Стиль обратной связи","Feedback style")}</label><select class="input" id="caStyle">${[["neutral",T("Обычный","Default")],["strict",T("Строгий","Strict")],["supportive",T("Лояльный","Supportive")],["formal",T("Формальный","Formal")]].map(([k,v])=>`<option value="${k}" ${(opt.style||"neutral")===k?"selected":""}>${v}</option>`).join("")}</select><small>${T("Меняет тон и формулировки, не шкалу/баллы рубрики.","Changes tone and wording, not rubric scores or grading thresholds.")}</small></div>
      <label class="idea"><input type="checkbox" id="caAB" ${opt.ab?"checked":""}>${T("A/B в пробном прогоне: одна работа, основная и одна дополнительная модель","A/B trial: one submission, primary and one additional model")}</label>
      <p class="small muted">${T("Настройте одну модель перепроверки на шаге «Модель». Прогон не меняет оценки.","Configure exactly one additional model on the Model page. Trial results never change grades.")}</p>
      <label class="idea"><input type="checkbox" id="caEconomy" ${opt.economy?"checked":""}>${T("Локальный черновик → финальная модель","Local draft → final model")}</label>
      <label class="field"><span>${T("Сервер черновой модели","Draft model server")}</span><select id="caProvider" class="input">${(settings().providers||[]).filter(p=>["ollama","llamacpp","lmstudio","basalt"].includes(p.kind)).map(p=>`<option value="${esc(p.id)}" ${p.id===opt.draft_provider?"selected":""}>${esc(p.name||p.id)} · ${esc(p.model||"")}</option>`).join("")}</select></label>
      <label class="field"><span>${T("Имя уже установленной маленькой модели","Installed small model name")}</span><input id="caModel" class="input" value="${esc(opt.draft_model||"")}" maxlength="256"></label><p class="small muted">${T("Только локальные адреса 127.0.0.1/::1. Два прохода, без автоскачивания; результат второго (основного) прохода имеет приоритет. Не гарантирует ускорения.","Loopback addresses only, no automatic download; the second (primary) pass is authoritative. Not guaranteed to be faster.")}</p>
      <button class="btn primary" id="caSave">${T("Сохранить параметры ИИ","Save AI options")}</button>
      <hr><h3>${T("Материалы курса и библиотека","Course materials and library")}</h3>
      <label class="field"><span>${T("Конкретное задание","Specific assignment")}</span><select class="input" id="caScope">${group.map(s=>`<option value="${esc(s.id)}" ${s.id===scope?"selected":""}>${esc(s.name||s.code||s.id)} · ${esc(s.semester||"")}</option>`).join("")}</select></label>
      <label class="field"><span>${T("Добавить PDF или текстовый файл","Add a PDF or UTF-8 text file")}</span><input type="file" id="caFile" accept=".pdf,.txt,.md,text/plain"><small>${T("PDF без текстового слоя не распознаётся этим инструментом.","Scanned PDFs without a text layer are not read by this tool.")}</small></label>
      <div id="caDocs"></div><label class="idea"><input type="checkbox" id="caPolicy">${T("Только по материалам (локальный поиск фрагментов)","Course materials only (local excerpt retrieval)")}</label><p class="small muted">${T("Фрагменты передаются только локальным моделям выбранного задания. При недостатке материала проверка останавливается; выводы всегда проверяет преподаватель.","Excerpts go only to local models for this assignment. Grading stops if no adequate excerpts are found; conclusions always require teacher review.")}</p>
      <label class="field"><span>${T("Поиск по материалам","Search course materials")}</span><input id="caQuery" class="input"></label><button class="btn sm" id="caSearch">${T("Найти отрывки","Find excerpts")}</button>
      <hr><h3>${T("Сохранённые инструкции и рубрики","Saved instructions and rubrics")}</h3>
      <label class="field"><span>${T("Название шаблона","Template title")}</span><input class="input" id="caTitle" maxlength="100"></label>
      <label class="field"><span>${T("Теги через запятую","Comma-separated tags")}</span><input class="input" id="caTags"></label>
      <button class="btn sm" id="caTemplateSave">${T("Сохранить текущие инструкцию и рубрику задания","Save current assignment instruction and rubric")}</button>
      <button class="btn" id="caCoursePack">${T("Пакет дисциплины…","Course pack…")}</button><div id="caLibrary"></div><div id="courseAssistOut" role="status" aria-live="polite" class="small" style="white-space:pre-wrap;overflow-wrap:anywhere"></div>`);
    el("caCoursePack").onclick=()=>CoursePack.open(courseId,state.rule_presets||[]);
    function render(){
      const id=courseId();
      el("caPolicy").checked=!!state.scopes?.[id];el("caPolicy").disabled=!id;
      el("caDocs").innerHTML=state.materials.filter(d=>d.scope===id).map(d=>`<div class="ev"><span>${esc(d.name)} · ${d.pages} ${T("стр.","pages")}</span><button class="btn sm" data-doc-remove="${esc(d.id)}">${T("Убрать","Remove")}</button></div>`).join("");
      el("caDocs").querySelectorAll("[data-doc-remove]").forEach(b=>b.onclick=run(async()=>{if(confirm(T("Удалить материал из базы курса?","Remove this course material?"))){await api("course_assist_remove",{id:b.dataset.docRemove});await open(id);}}));
      el("caLibrary").innerHTML=state.library.map((r,i)=>`<details><summary>${esc(r.title)} · ${esc((r.tags||[]).join(", "))}</summary><p style="white-space:pre-wrap">${esc(r.prompt||"")}</p><small>${r.rubric?.items?.length||0} ${T("критериев","criteria")}</small> <button class="btn sm" data-copy-template="${i}">${T("Применить к заданию…","Apply to assignment…")}</button> <button class="btn sm" data-del-template="${i}">${T("Удалить","Delete")}</button></details>`).join("");
      el("caLibrary").querySelectorAll("[data-copy-template]").forEach(b=>b.onclick=run(async()=>{const r=state.library[+b.dataset.copyTemplate];if(!id||!confirm(T("Заменить инструкцию и рубрику выбранного задания?","Replace the selected assignment's instruction and rubric?")))return;
        if(!await saveSettings({set_instructions:{...(settings().set_instructions||{}),[id]:r.prompt||""}}))return;
        if(r.rubric?.items?.length){S.state=await api("rubric_set",{set:id,rubric:r.rubric});}
        toast(T("Шаблон применён","Template applied"));await open(id);}));
      el("caLibrary").querySelectorAll("[data-del-template]").forEach(b=>b.onclick=run(async()=>{if(!confirm(T("Удалить шаблон?","Delete template?")))return;await api("course_assist_remove_template",{id:state.library[+b.dataset.delTemplate].id});await open(id);}));
    }
    render();el("caScope").onchange=render;
    el("caSave").onclick=run(async()=>{if(await saveSettings({ai_assist:{style:el("caStyle").value,ab:el("caAB").checked,economy:el("caEconomy").checked,draft_provider:el("caProvider").value,draft_model:el("caModel").value.trim()}},false))box().textContent=T("Сохранено","Saved");});
    el("caFile").onchange=run(async()=>{const f=el("caFile").files[0];if(!f||!courseId())return;const id=courseId();box().textContent=T("Извлекаю текст локально…","Extracting text locally…");const pages=await documents(f);await api("course_assist_add",{scope:id,name:f.name,pages});await open(id);});
    el("caPolicy").onchange=run(async()=>{const id=courseId(),b=el("caPolicy"),enabled=b.checked;if(enabled&&!confirm(T("Разрешить использовать отрывки материалов в локальном запросе модели для этого задания?","Allow course excerpts in local model requests for this assignment?"))){b.checked=false;return;}try{await api("course_assist_scope",{scope:id,enabled,confirmed:true});await open(id);}catch(e){b.checked=!enabled;throw e;}});
    el("caSearch").onclick=run(async()=>{const result=await api("course_assist_search",{scope:courseId(),query:el("caQuery").value});box().textContent=result.hits.length?result.hits.map(h=>h.source+(h.page?" · "+T("стр.","page")+" "+h.page:"")+"\n"+h.text).join("\n\n"):T("Подходящие отрывки не найдены.","No relevant excerpts found.");});
    el("caTemplateSave").onclick=run(async()=>{const id=courseId();await api("course_assist_save_template",{title:el("caTitle").value,prompt:settings().set_instructions?.[id]||"",tags:el("caTags").value.split(",").map(s=>s.trim()).filter(Boolean),rubric:settings().rubrics?.[id]||null});await open(id);});
  }
  async function rubric(items){
    const labels={missing:T("Добавьте измеримые критерии с баллами.","Add measurable scored criteria."),name:T("Назовите критерий.","Name the criterion."),duplicate:T("Разведите повторяющиеся критерии.","Distinguish duplicate criteria."),observable:T("Опишите наблюдаемый результат и основания для частичного балла.","Describe observable outcomes and partial-credit conditions."),points:T("Задайте положительный максимальный балл.","Specify a positive maximum score.")};
    const r=await api("course_assist_rubric",{items});const out=el("caRubricOut");if(out)out.textContent=r.suggestions.length?r.suggestions.map(x=>(x.criterion?x.criterion+": ":"")+labels[x.kind]).join("\n"):T("Явных структурных недочётов не найдено. Проверьте содержательное соответствие цели.","No obvious structural issues. Check alignment with the learning objective.");
  }
  async function micro(id){
    if(!confirm(T("Сформировать черновики микро-заданий по указанным в разборе пробелам? Проверьте задания перед выдачей.","Draft micro-tasks based on gaps in the current review? Review them before assigning.")))return;
    const r=await api("course_assist_micro",{id,confirmed:true});const out=el("caMicroOut");
    if(out)out.textContent=r.gaps.length?r.gaps.map((gap,i)=>`${i+1}. ${gap}\n${i===0?T("Исправьте соответствующий фрагмент работы и обоснуйте два изменения с опорой на условие/источник.","Correct the corresponding part of the submission and justify two changes using the assignment or source."):T("Решите аналогичный небольшой пример с другими исходными данными и объясните проверку результата.","Solve a similar small example with different inputs and explain how you checked the result.")}`).join("\n\n"):T("Нет конкретных выявленных пробелов для микро-заданий.","No concrete gaps were identified for micro-tasks.");
  }
  async function askAI(params, output){
    const out=el(output);if(!out)return;
    const plan=await api("course_assist_ai_plan",params);
    const preview=JSON.stringify(plan.data.input,null,2);
    if(!confirm(T("Отправить только эти обезличенные данные установленной локальной модели ","Send only this anonymized input to the installed local model ")+plan.model+"?\n\n"+preview+"\n\n"+T("Подтверждаю, что здесь нет личных данных, и указанные пробелы/критерии верны. Ответ — только черновик.","I confirm these criteria/gaps and that no personal information is included. The output is a draft only.")))return;
    out.textContent=T("Локальная модель формирует черновик…","Local model is drafting…");
    try{
      const r=await api("course_assist_ai",{...params,confirmed:true,proof:plan.proof});
      out.textContent=T("Черновик от модели; проверьте перед использованием.","Model draft; review before use.")+"\n\n"+r.suggestions.map((x,i)=>(i+1)+". "+x).join("\n\n");
    }catch(e){out.textContent=T("Рекомендации модели не получены. Обычные подсказки доступны. ","No model advice received. Ordinary suggestions are available. ")+String(e);}
  }
  return {open,rubric,micro,askAI};

})();
