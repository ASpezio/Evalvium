// The IPC receives IDs/revisions, never arbitrary texts, model URLs or paths.
export async function openSemanticCompare({id,api,t,mount,compare}) {
  const veil=document.createElement("div"); veil.className="modal-veil";
  veil.innerHTML='<div class="modal" role="dialog" aria-modal="true" aria-labelledby="semTitle" style="width:min(720px,100%)"><div class="modal-head"><h2 id="semTitle"></h2></div><div class="modal-body" style="max-height:65vh;overflow:auto"><p data-intro></p><div data-config></div><div data-state class="small muted" role="status" aria-live="polite"></div><div data-results></div></div><div class="modal-foot"><button class="btn ghost" data-close></button><button class="btn primary" data-run hidden></button></div></div>';
  const one=sel=>veil.querySelector(sel);
  const closeButton=one("[data-close]"),run=one("[data-run]"),state=one("[data-state]"),cfg=one("[data-config]"),results=one("[data-results]");
  one("h2").textContent=t("Смысловое сходство ответов","Semantic similarity");
  one("[data-intro]").textContent=t("Сравнение работает вручную, внутри одной группы, задания и семестра. Оценивается сходство смысла, а не авторство. Оценки и журнал не меняются.","Compare submissions manually within one group, assignment and semester. Similar meaning is not proof of authorship. Grades and the gradebook are never changed.");
  closeButton.textContent=t("Закрыть","Close"); run.textContent=t("Сравнить локально","Compare locally");
  state.textContent=t("Проверяю состав группы и модели локального Ollama…","Checking eligible submissions and local Ollama models…");
  let closed=false;
  const close=mount(veil,{initial:"[data-close]",onEscape:()=>finish()});
  const finish=()=>{closed=true;close();}; closeButton.onclick=finish;
  let plan, choices;
  try {plan=await api("semantic_plan",{id}); if (closed) return; choices=await api("semantic_models");}
  catch(e){if(!closed)state.textContent=String(e);return;}
  if (closed) return;
  const works=Array.isArray(plan.works)?plan.works:[],models=Array.isArray(choices.models)?choices.models:[];
  if(works.length<2){state.textContent=t("Нет двух подходящих текстовых ответов. Укажите авторов, группу, задание и семестр; таблицы, смешанные комплекты и короткие ответы не сравниваются.","Not enough eligible text responses. Set individual authors, group, assignment and semester. Spreadsheets, mixed submissions and very short answers are excluded.");return;}
  if(!models.length){state.textContent=t("В локальном Ollama не найдена установленная модель эмбеддингов. Установите её самостоятельно (например, nomic-embed-text) и откройте сравнение снова. Приложение не скачивает модели.","No installed embedding model was found in local Ollama. Install one yourself (for example, nomic-embed-text), then reopen comparison. The app does not download models.");return;}
  cfg.innerHTML='<p data-scope></p><label><span data-model-label></span><select class="input" data-model></select></label><p data-work-label></p><div data-works style="display:grid;gap:4px;max-height:10rem;overflow:auto"></div><p data-budget class="small muted"></p><label class="cmp"><input type="checkbox" class="cbx" data-consent><span data-consent-label></span></label>';
  const sc=plan.scope||{};
  one("[data-scope]").textContent=[sc.group,sc.assignment,sc.semester].filter(Boolean).join(" · ")+(plan.skipped?t(" · Пропущено: "," · Omitted: ")+plan.skipped:"");
  one("[data-model-label]").textContent=t("Установленная модель","Installed model");
  const modelEl=one("[data-model]");
  models.forEach((m,i)=>modelEl.add(new Option(m.name,String(i))));
  one("[data-work-label]").textContent=t("Работы (2–24, не более одной попытки от автора)","Submissions (2–24, one attempt per author)");
  one("[data-budget]").textContent=t("Берутся до трёх фрагментов по 900 символов на работу. Общие строки из условия пропускаются. Сходная терминология сама по себе не доказывает списывание.","At most three excerpts of 900 characters per submission. Matching lines from the assignment are omitted. Shared terminology alone does not demonstrate copying.");
  const list=one("[data-works]");
  works.forEach((w,i)=>{
    const row=document.createElement("label"),cb=document.createElement("input"),label=document.createElement("span");
    row.className="cmp";cb.type="checkbox";cb.className="cbx";cb.value=String(i);cb.checked=w.selected===true;
    cb.disabled=w.id===id;label.textContent=w.name;row.append(cb,label);list.append(row);
  });
  const grant=one("[data-consent]");
  one("[data-consent-label]").textContent=t("Разрешаю для этого сравнения передать выбранные фрагменты локальному Ollama на 127.0.0.1:11434. В самом тексте могут быть персональные данные. Векторы не сохраняются.","For this comparison only, send selected excerpts to local Ollama at 127.0.0.1:11434. The text itself may contain personal data. Embeddings are not stored.");
  let busy=false;
  const selected=()=>Array.from(list.querySelectorAll("input:checked"),e=>works[Number(e.value)]);
  function sync(){const n=selected().length;run.disabled=busy||!grant.checked||n<2||n>24; }
  // Selection/model changes invalidate the one-shot consent and old results.
  const changed=()=>{grant.checked=false;results.replaceChildren();state.textContent="";sync();};
  list.onchange=changed;modelEl.onchange=changed;grant.onchange=sync;
  state.textContent=choices.partial?t("Список моделей ограничен; показаны подтверждённые локальные модели.","Model discovery was limited; only verified models are shown."):"";
  run.hidden=false;sync();
  run.onclick=async()=>{
    if(run.disabled)return; const rows=selected(),model=models[Number(modelEl.value)];
    busy=true;run.disabled=true;cfg.inert=true;state.textContent=t("Сравниваю текстовые фрагменты локально…","Comparing excerpts locally…");results.replaceChildren();
    try{
      const data=await api("semantic_compare",{id,work_ids:rows.map(w=>w.id),revisions:Object.fromEntries(rows.map(w=>[w.id,w.revision])),model:model.name,digest:model.digest,confirmed:true});
      if(closed)return;
      const names=new Map(rows.map(w=>[w.id,w.name]));
      state.textContent=t("Косинусное сходство × 100 (от −100 до 100), не вероятность плагиата. Работ: ","Cosine similarity × 100 (−100 to 100), not the probability of plagiarism. Submissions: ")+data.compared+t(". Фрагментов: ",". Excerpts: ")+data.chunks+t(". Сокращено работ: ",". Truncated submissions: ")+data.truncated+".";
      const table=document.createElement("ol");results.append(table);
      for(const pair of data.pairs||[]){
        const li=document.createElement("li"),btn=document.createElement("button");
        btn.type="button";btn.className="btn ghost sm";btn.textContent=t("Сверить тексты","Review texts");
        btn.onclick=()=>{finish();compare(pair.a,pair.b);};
        li.append(document.createTextNode(pair.percent+"% · "+(names.get(pair.a)||"?")+" / "+(names.get(pair.b)||"?")+" "),btn);table.append(li);
      }
    }catch(e){if(!closed)state.textContent=String(e);}
    finally{if(!closed){busy=false;cfg.inert=false;grant.checked=false;sync();}}
  };
}
