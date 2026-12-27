/* Карточка работы. Текст замечания — подсказка для поиска, не источник
 * доказательств, пути, HTML или команд. Сохранённая оценка не меняется. */
"use strict";

const ReviewWorkspace = (() => {
  const base = path => path.split(/[\\/]/).pop();
  const missing = reason => ({note: uiTextEvidenceWorkspace("Подтверждение не найдено.", "No supporting evidence found.") + (reason ? " " + reason : "")});
  const norm = s => s.toLowerCase().replace(/ё/g,"е");
  const short = s => String(s).length > 420 ? String(s).slice(0,417) + "…" : String(s);
  let current = null;

  const t=uiTextEvidenceWorkspace;
  const LIMIT=16, SEARCH_LIMIT=2000000;
  const normal=s=>norm(String(s??"")).replace(/\s+/gu," ").trim();
  const cleanQuote=s=>String(s??"").trim().replace(/^[«"“\x60](.*)[»"”\x60]$/su,"$1");
  // Unicode-aware boundaries mirror the grading audit. A1 is not A10,
  // 12.7 is not -12.7 or 12.7%, and a word is not part of a larger word.
  function exactOffsets(haystack,needle,limit=LIMIT){
    let offsets=[],pos=0,truncated=false;if(!needle)return {offsets,truncated};
    const word=/[\p{L}\p{N}$_]/u;
    const startsWord=/^[\p{L}\p{N}$_]/u.test(needle),endsWord=/[\p{L}\p{N}$_]$/u.test(needle);
    while((pos=haystack.indexOf(needle,pos))>=0){
      const end=pos+needle.length;
      const lowSurrogate=pos>1&&/[\uDC00-\uDFFF]/u.test(haystack[pos-1]);
      const l=pos?haystack.slice(pos-(lowSurrogate?2:1),pos):"",r=end<haystack.length?String.fromCodePoint(haystack.codePointAt(end)):"";
      // The normalized source has at most one intervening space.
      const previous=l===" "?haystack[pos-2]||"":l;
      if(!(startsWord&&word.test(l)||endsWord&&word.test(r)||/^\d/u.test(needle)&&(/[−+\-]/u.test(previous)||/\d[,.]$/u.test(haystack.slice(Math.max(0,pos-2),pos)))||/\d$/u.test(needle)&&/^(?:%|[,.]\d)/u.test(haystack.slice(end,end+2)))){
        if(offsets.length===limit){truncated=true;break;}offsets.push([pos,end]);
      }
      pos=end;
    }
    return {offsets,truncated};
  }
  // Maintain original UTF-16 boundaries while collapsing whitespace and case.
  // Labels and selected context always come from the original extraction.
  function mappedText(source){
    const raw=String(source??"").slice(0,SEARCH_LIMIT),starts=[],ends=[];let text="",pos=0,pending=null;
    for(const ch of raw){
      const end=pos+ch.length;
      if(/\s/u.test(ch)){if(text&&pending==null)pending=pos;pos=end;continue;}
      if(pending!=null){text+=" ";starts.push(pending);ends.push(pos);pending=null;}
      const value=norm(ch);text+=value;
      for(let i=0;i<value.length;i++){starts.push(pos);ends.push(end);}
      pos=end;
    }
    return {text,raw,starts,ends,limited:String(source??"").length>raw.length};
  }
  function literals({item,text}){
    const explicit=Array.isArray(item.quotes);
    const list=explicit?item.quotes.map(q=>typeof q==="string"?{text:q}:q||{}):[];
    if(!explicit){
      if(item.quote)list.push({text:item.quote});
      if(item.snippet)list.push({text:String(item.snippet).replace(/^…|…$/gu,"")});
      // Older reviews: only literal quoted spans, not inferred fragments.
      if(!list.length&&!Object.hasOwn(item,"quote"))for(const m of String(text||"").matchAll(/«([^»]{1,600})»|"([^"\n]{1,600})"|“([^”]{1,600})”/gu)){
        list.push({text:m[1]||m[2]||m[3]});if(list.length>=12)break;
      }
    }
    const seen=new Set();return list.flatMap(q=>{
      const literal=cleanQuote(q.text),key=normal(literal);
      if(!key||key.length>600||seen.has(key))return [];
      seen.add(key);return [{...q,text:literal,key}];
    }).slice(0,12);
  }
  function textMatches(mapped,quote){
    const found=exactOffsets(mapped.text,quote.key);
    return {truncated:found.truncated||mapped.limited,choices:found.offsets.map(([start,end])=>{
      const a=mapped.starts[start],b=mapped.ends[end-1],raw=mapped.raw;
      const line=raw.slice(0,a).split("\n").length;
      const from=Math.max(0,a-90),to=Math.min(raw.length,b+90);
      return {type:"text",quote:raw.slice(a,b),start:a,end:b,from,to,line,context:raw.slice(from,to),label:`${t("Извлечённый текст, строка", "Extracted text, line")} ${line}`};
    })};
  }
  const cellPieces=data=>[String(data?.v??""),String(data?.raw??"")].filter(Boolean);
  const cellHas=(data,quote)=>cellPieces(data).some(v=>exactOffsets(normal(v),quote.key,1).offsets.length>0);
  function actualCells(model,quote,path,filename,preferredSheet){
    const found=[];let visits=0,truncated=false;
    if(model.kind!=="xlsx")return {found,truncated};
    for(const sheet of model.sheets||[]){
      if(preferredSheet&&sheet.name.toLowerCase()!==preferredSheet.toLowerCase())continue;
      truncated ||= !!sheet.truncated;
      for(const [ref,data] of Object.entries(sheet.cells||{})){
        if(++visits>150000||found.length>=LIMIT){truncated=true;break;}
        if(!cellHas(data,quote))continue;
        const detail=verifyCell(model,{sheet:sheet.name,ref});if(detail.note)continue;
        found.push({type:"cell",path,cell:{sheet:sheet.name,ref},quote:quote.text,query:quote,label:`${filename(path)} · ${sheet.name}!${ref}`,context:detail.detail});
      }
      if(visits>150000||found.length>=LIMIT)break;
    }
    return {found,truncated};
  }

  // Тип обязателен: в Access форма и отчёт могут называться одинаково.
  function databaseRef(text,subject) {
    // Собственная диагностика проверок Access использует некавыченные
    // «Таблица Имя», «Имя.Поле · тип» и «Связь Таблица.Поле → Таблица.Поле».
    if (subject) {
      const field = /^([^.]{1,64})\.([^.]{1,64}) · /u.exec(text);
      if (field) return {key:"tables",title:uiTextEvidenceWorkspace("Таблица", "Table"),tab:0,name:field[1],field:field[2]};
      const rel = /^Связь (.{1,129}) → (.{1,129})$/u.exec(text);
      if (rel) return {key:"relations",title:uiTextEvidenceWorkspace("Связь", "Relationship"),tab:1,from:rel[1],to:rel[2]};
      if (text.startsWith("Таблица ")) return {key:"tables",title:uiTextEvidenceWorkspace("Таблица", "Table"),tab:0,name:text.slice(8)};
    }
    const m = /(?:^|[^\p{L}])(таблиц[аыуе]|форм[аыуе]|запрос(?:а|е|у)?|отч[её]т(?:а|е|у)?)(?![\p{L}\d_])\s*[:№]?\s*(?:«([^»]{1,64})»|"([^"]{1,64})"|“([^”]{1,64})”|\[([^\]]{1,64})\]|'([^']{1,64})'|([\p{L}_][\p{L}\d_]{0,63})(?=$|[.,;:]))/iu.exec(text);
    if (!m) return null;
    const type = m[1].toLowerCase();
    const [key, title, tab] = type.startsWith("табл") ? ["tables",uiTextEvidenceWorkspace("Таблица", "Table"),0] :
      type.startsWith("запрос") ? ["queries",uiTextEvidenceWorkspace("Запрос", "Query"),2] :
      type.startsWith("форм") ? ["forms",uiTextEvidenceWorkspace("Форма", "Form"),3] : ["reports",uiTextEvidenceWorkspace("Отчёт", "Report"),4];
    return {key,title,tab,name:m.slice(2).find(Boolean)};
  }

  function verifyObject(db, ref) {
    if (db.kind !== "access") return missing();
    if (ref.key === "relations") {
      const rel = db.relations.filter(r => r.from === ref.from && r.to === ref.to);
      return rel.length === 1 ? {object:ref,detail:`${uiTextEvidenceWorkspace("Связь", "Relationship")} ${rel[0].from} → ${rel[0].to}`} : missing();
    }
    const names = (db[ref.key] || []).map(o => typeof o === "string" ? o : o.name);
    const indices = names.flatMap((name,i) => name?.toLowerCase() === ref.name.toLowerCase() ? [i] : []);
    if (indices.length !== 1) return missing(uiTextEvidenceWorkspace("Нет однозначного совпадения в списке объектов базы.", "No unique match in the database object list."));
    const index = indices[0];
    const name = names[index];
    let detail = `${ref.title} «${name}»`;
    if (ref.field) {
      const field = db.tables[index].fields.filter(f => f.name.toLowerCase() === ref.field.toLowerCase());
      if (field.length !== 1) return missing(uiTextEvidenceWorkspace("Поле с таким именем не найдено.", "No field with that name found."));
      detail += ` ${uiTextEvidenceWorkspace("· поле «", "· field “")}${field[0].name}${uiTextEvidenceWorkspace("», тип:", "”, type:")} ${field[0].type}`;
    }
    return {object:{...ref,index,name},detail};
  }

  function verifyCell(model, cell) {
    if (model.kind !== "xlsx") return missing();
    const sheets = model.sheets || [];
    if (cell.sheet == null && sheets.length !== 1) return missing(uiTextEvidenceWorkspace("Лист не указан. Выберите его по ссылке с адресом ячейки.", "Sheet not specified. Select it from the cell reference."));
    const found = cell.sheet ? sheets.filter(s => s.name.toLowerCase() === cell.sheet.toLowerCase()) : sheets.slice(0,1);
    if (found.length !== 1) return missing(uiTextEvidenceWorkspace("Указанный лист не найден.", "The specified sheet was not found."));
    const sheet = found[0];
    if (!cell.ref) return {sheet:sheets.indexOf(sheet), detail:`${uiTextEvidenceWorkspace("Лист «", "Sheet “")}${sheet.name}»`};
    const data = sheet.cells?.[cell.ref];
    if (!data || (!data.f && !String(data.v ?? data.raw ?? "").trim()))
      return missing(uiTextEvidenceWorkspace("В предпросмотре нет данных по этому адресу.", "No preview data at this address."));
    const parts = [sheet.name + "!" + cell.ref];
    if (data.f && data.raw) parts.push(uiTextEvidenceWorkspace("формула: ", "formula: ") + short(data.raw));
    if (data.v !== "" && data.v != null) parts.push(uiTextEvidenceWorkspace("значение: ", "value: ") + short(data.v));
    if (parts.length === 1) return missing();
    return {cell:{ref:cell.ref, sheet:sheet.name}, detail:parts.join(" · ")};
  }

  function criteria(w) {
    if (w.outcome?.llm?.rubric?.length) return "";
    const template = w.free_check ? w.free_rubric : settings().rubrics?.[w.assignment_id];
    const common = settings().criteria || "";
    const general = window.BlindReview?.active() ? window.BlindReview.redact(common) : common;
    const items = template?.enabled !== false && Array.isArray(template?.items) ? template.items : [];
    return `<h3 class="sec" id="wkCriteria">${uiTextEvidenceWorkspace("Критерии", "Criteria")}</h3>${items.length
      ? `<p class="small muted">${uiTextEvidenceWorkspace("Текущий шаблон", "Current template")}${template.title ? ": " + esc(template.title) : ""}${uiTextEvidenceWorkspace(". Баллы по критериям не выставлены.", ". No scores assigned by criterion.")}</p>
         <ul class="wk-criteria">${items.map(c => `<li><b>${esc(c.name)}</b> ${uiTextEvidenceWorkspace("· до", "· up to")} ${esc(c.max)} ${uiTextEvidenceWorkspace("б.", "pts")}${c.desc ? "<br>" + esc(c.desc) : ""}</li>`).join("")}</ul>`
      : `<p class="small muted">${uiTextEvidenceWorkspace("Разбивки по критериям нет.", "No breakdown by criterion.")}${w.free_check && w.free_note ? uiTextEvidenceWorkspace(" Пожелание: ", " Instructor’s notes: ") + esc(w.free_note) : ""}</p>
         ${general ? `<details><summary>${uiTextEvidenceWorkspace("Общие критерии в текущих настройках", "General criteria in current settings")}</summary><div class="work-text">${esc(general)}</div></details>` : ""}`}`;
  }

  function create(w) {
    const paths = [...new Set([w.path,...(w.source_paths || [])].filter(Boolean))];
    const blind = !!window.BlindReview?.active();
    const filename = path => blind ? uiTextEvidenceWorkspace("Файл ", "File ") + (paths.indexOf(path)+1) : base(path);
    const proofs = [];
    let root, host, textBox, files, viewer, cached, masked = blind, alive = true;
    let navigation = 0, lookup = 0, extracted;
    const panel = (legend, html) => `<section class="wk-preview" aria-label="${uiTextEvidenceWorkspace("Работа студента", "Student submission")}">
      <div class="wk-bar">
        <select class="input select sm lock-ok" id="wkFile" aria-label="${uiTextEvidenceWorkspace("Файлы работы", "Submission files")}">${paths.map((path, i) =>
          `<option value="${i}">${esc(filename(path))}</option>`).join("")}</select>
        <div class="seg" role="group" aria-label="${uiTextEvidenceWorkspace("Вид работы", "Submission view")}">
          <button type="button" class="lock-ok" id="wkDoc" title="${uiTextEvidenceWorkspace("Открыть файл внутри карточки", "Open file in this card")}">${uiTextEvidenceWorkspace("Документ", "Document")}</button>
          <button type="button" class="lock-ok" id="wkText" title="${uiTextEvidenceWorkspace("Извлечённый текст со всеми выделениями", "Extracted text with all highlights")}">${uiTextEvidenceWorkspace("Текст", "Text")}</button>
        </div>
        <button type="button" class="btn ghost sm lock-ok" id="wkExpand" title="${uiTextEvidenceWorkspace("Открыть выбранный документ в отдельном окне", "Open selected document in a separate window")}">${uiTextEvidenceWorkspace("Развернуть", "Expand")}</button>
      </div>
      <p class="small muted" role="status" id="wkNotice" hidden></p>
      <div id="wkReader"></div>
      <div id="wkSnapshot" hidden>${legend}<div id="wkMatchContext" class="wk-match-context" hidden></div><div class="work-text" id="wdText" tabindex="0" aria-label="${uiTextEvidenceWorkspace("Текст работы", "Submission text")}">${html || uiTextEvidenceWorkspace("Извлечённого текста нет.", "No extracted text.")}</div></div>
    </section>
    <section class="wk-review" aria-label="${uiTextEvidenceWorkspace("Проверка работы", "Submission review")}">
      <nav class="wk-nav" aria-label="${uiTextEvidenceWorkspace("Разделы проверки", "Review sections")}">
        <button class="btn sm ghost lock-ok" data-wk-go="wkCriteria">${uiTextEvidenceWorkspace("Критерии", "Criteria")}</button>
        <button class="btn sm ghost lock-ok" data-wk-go="wkRemarks">${uiTextEvidenceWorkspace("Замечания", "Comments")}</button>
        <button class="btn sm ghost lock-ok" data-wk-go="wkGrade">${uiTextEvidenceWorkspace("Оценка", "Grade")}</button>
      </nav>
      <div class="wk-details" tabindex="0">`;
    const proof = info => {
      const n = proofs.push(info) - 1;
      return `<span class="wk-proof"><button type="button" class="lock-ok" data-proof="${n}" aria-expanded="false"
        aria-controls="wkSource${n}">${uiTextEvidenceWorkspace("Почему так решил?", "Why this result?")}</button>
        <span class="wk-source" role="status" id="wkSource${n}" hidden></span></span>`;
    };

    function read(path) {
      // Не принимаем путь от модели. Держим только один документ и используем
      // одну и ту же модель для проверки адреса и отрисовки его на экране.
      if (!paths.includes(path)) throw Error(uiTextEvidenceWorkspace("Нет такого файла в работе", "No such file in the submission"));
      if (cached?.path !== path) {
        const slot = {path, promise:api("doc_view", {path})};
        cached = slot;
        slot.promise.catch(() => { if (cached === slot) cached = null; });
      }
      return cached.promise;
    }
    async function resolve(info) {
      const {text,item,books,cells}=info;
      const rejected=item.hallucinated||item.quotes?.some(q=>q?.hallucinated);
      const qs=literals(info);
      const dbs=paths.filter(path=>/\.(?:accdb|mdb)$/i.test(path));
      const ref=dbs.length&&databaseRef(text,info.source==="access");
      const sheet=!cells.length&&/(?:^|[^\p{L}])лист(?:а|е)?\s+[«“"]([^»”"]{1,31})[»”"]/iu.exec(text);
      // Explicit named objects/addresses are useful to inspect, even when the
      // claim itself is unverified. Never imply that existence proves an error.
      if(ref||cells.length||(sheet&&books.length&&(!qs.length||qs.every(q=>q.key===normal(sheet[1]))))){
        if(masked)return missing(t("В режиме без имён оригинал скрыт. Чтобы сверить адрес, откройте «Документ».","Anonymous mode hides the original. Open Document to check the address."));
        const named=ref?dbs.filter(p=>text.startsWith(base(p)+": ")):[];
        const candidates=ref?(named.length?named:dbs):books;
        const choices=[],failures=new Set();
        let sheetUnknown=false,truncated=candidates.length>6;
        for(const path of candidates.slice(0,6)){
          let model;try{model=await read(path);}catch(_){truncated=true;continue;}
          // A bare address in a workbook with several sheets is ambiguous
          // even if only one currently contains data at that cell.
          sheetUnknown ||= !ref&&cells.some(c=>c.sheet==null)&&(model.sheets||[]).length>1;
          const targets=ref?[ref]:(cells.length?cells:[{sheet:sheet[1]}]).flatMap(c=>c.sheet==null?(model.sheets||[]).map(sh=>({...c,sheet:sh.name})): [c]);
          for(const target of targets){
            const result=ref?verifyObject(model,target):verifyCell(model,target);
            if(result.note){failures.add(result.note);continue;}
            const key=result.cell?`${result.cell.sheet}!${result.cell.ref}`:result.sheet!=null?model.sheets[result.sheet].name:result.detail;
            if(choices.some(x=>x.path===path&&x.key===key))continue;
            if(choices.length>=LIMIT){truncated=true;break;}
            choices.push({...result,type:"address",key,path,label:filename(path)+" · "+key,context:result.detail});
          }
          if(choices.length>=LIMIT){truncated=true;break;}
        }
        if(choices.length===1&&!sheetUnknown&&!truncated)return {...choices[0],rejected,addressOnly:true,noQuote:!qs.length};
        if(choices.length)return {claims:[{state:sheetUnknown?"sheetUnknown":"address",choices,truncated}],rejected};
        // If a real quotation exists but a model-proposed address is wrong,
        // do not hide other actual text locations.
        if(!qs.length||ref){
          if(sheetUnknown)return missing(t("Лист не указан. В доступном предпросмотре нет подтверждённого места с данными по этому адресу. Выберите лист по ссылке с адресом ячейки для ручной сверки.","Sheet not specified. No location with data was established at this address in the available preview. Select the sheet using the cell reference to inspect it manually."));
          if(failures.size===1&&!truncated)return {note:[...failures][0]};
          return missing(t("Указанный объект или адрес не найден. Отсутствие элемента следует проверять в самом документе.","The specified object or address was not found. Check a claimed absence in the actual document."));
        }
      }
      if(!qs.length||info.source==="access")return {noQuote:true};
      extracted??=mappedText(w.text||"");
      const claims=qs.map(q=>{
        const found=textMatches(extracted,q);
        return {quote:q,state:found.choices.length>1?"multiple":found.choices.length===1?"exact":q.match==="similar"?"similar":found.truncated?"limited":"missing",textChoices:found.choices,choices:[],truncated:found.truncated};
      });
      if(!masked&&books.length){
        for(const path of books.slice(0,6)){
          let model;try{model=await read(path);}catch(_){claims.forEach(c=>c.truncated=true);continue;}
          for(const claim of claims){
            const result=actualCells(model,claim.quote,path,filename,sheet?.[1]);
            claim.truncated ||= result.truncated||books.length>6;
            claim.choices.push(...result.found.slice(0,Math.max(0,LIMIT-claim.choices.length)));
          }
        }
      }
      if(!masked&&claims.some(c=>c.state!=="exact"||c.quote.key.length<6||!c.quote.key.includes(" ")||rejected)){
        const plain=paths.filter(path=>/\.(?:txt|text|md|markdown|log|csv|tsv|py|js|rs|c|cpp|java)$/iu.test(path));
        for(const path of plain.slice(0,6)){
          let model;try{model=await read(path);}catch(_){continue;}
          if(typeof model.text!=="string")continue;
          const original=mappedText(model.text.replace(/\r\n?/gu,"\n"));
          for(const claim of claims){
            const hits=textMatches(original,claim.quote);claim.truncated ||= hits.truncated||plain.length>6;
            for(const choice of hits.choices.slice(0,Math.max(0,LIMIT-claim.choices.length)))claim.choices.push({...choice,type:"original_text",path,query:claim.quote,label:`${filename(path)} · ${t("строка","line")} ${choice.line}`});
          }
        }
      }
      for(const claim of claims){
        // Current workbook addresses are more useful than identical extracted
        // fragments; retain separate text alternatives if the workbook does not
        // offer that occurrence or if the original is unavailable.
        claim.choices.push(...claim.textChoices.slice(0,Math.max(0,LIMIT-claim.choices.length)));
        if(claim.choices.length>1)claim.truncated ||= claim.choices.length>=LIMIT;
      }
      if(!rejected&&claims.length===1&&claims[0].state==="exact"&&claims[0].choices.length===1&&claims[0].choices[0].type==="text"&&claims[0].quote.key.length>=6&&claims[0].quote.key.includes(" ")){
        const only=claims[0].choices[0];return {quote:only.quote,label:t("Текст работы","Submission text"),detail:`«${only.quote}»`};
      }
      return {claims,rejected};
    }

    function mode(doc, notice = "") {
      host.hidden = !doc;
      textBox.hidden = doc;
      for (const [id, on] of [["#wkDoc",doc], ["#wkText",!doc]]) {
        const btn = $(id,root);
        btn.classList.toggle("on",on);
        btn.setAttribute("aria-pressed",String(on));
      }
      const note = $("#wkNotice",root);
      note.hidden = !notice;
      note.textContent = notice;
    }
    function disposeViewer() {
      viewer?.dispose?.();
      viewer = null;
      host.replaceChildren();
    }
    async function allowOriginal() {
      if (!masked) return true;
      if (!await askConfirm(uiTextEvidenceWorkspace("Имя студента может быть видно в оригинале файла. Всё равно показать оригинал в этой карточке?", "The original file may reveal the student’s name. Show it in this card anyway?"), {ok:uiTextEvidenceWorkspace("Показать оригинал", "Show original"),cancel:uiTextEvidenceWorkspace("Оставить без имён", "Stay anonymous")})) return false;
      if (!alive) return false;
      masked = false;
      return true;
    }
    async function show(path, target = {}) {
      if (!path || !alive || !paths.includes(path)) return;
      const step = ++navigation;
      if (masked && !await allowOriginal()) { files.value = "0"; return; }
      if (!alive || step !== navigation) return;
      files.value = String(paths.indexOf(path));
      mode(true);
      try {
        if (viewer?.path !== path || (target.model && target.model !== viewer?.model)) {
          disposeViewer();
          host.innerHTML = `<div class="thinking"><div class="spinner"></div>${uiTextEvidenceWorkspace("Открываю документ…", "Opening document…")}</div>`;
          const model = target.model || await read(path);
          if (!alive || step !== navigation) return;
          viewer = {path,root:host,model};
          await openDocView(path,{title:filename(path),inline:viewer,originalConfirmed:true});
        }
        if (!alive || step !== navigation) return;
        return await viewer.jump?.(target);
      } catch (_) {
        if (!alive || step !== navigation) return;
        disposeViewer();
        mode(false,uiTextEvidenceWorkspace("Оригинал не открылся. Показан текст из карточки работы.", "Could not open the original. Showing the text saved in the submission card."));
      }
    }
    function showText() {
      ++navigation;
      const panel=$("#wkMatchContext",root);if(panel)panel.hidden=true;
      mode(false,masked ? uiTextEvidenceWorkspace("Режим без имён. Оригинал может содержать ФИО.", "Anonymous mode. The original may contain names.") : "");
    }
    async function showQuote(result,item) {
      for (const el of $$("mark.criterion-mark",root)) el.replaceWith(...el.childNodes);
      const criterion = {...item,quote:result.quote};
      if (!masked) {
        // Original only: the viewer verifies the exact quotation again instead
        // of assuming that a snapshot match locates the corresponding page.
        const first=paths[+files.value] || paths[0];
        const candidates=[first,...paths.filter(p=>p!==first)].filter(Boolean);
        for (const path of candidates.slice(0,12)) {
          if (!alive) return;
          const before=navigation;
          const ok=await show(path,{quote:criterion});
          if(!alive || navigation!==before+1)return;
          if(ok===true)return;
        }
      }
      showText();
      mode(false,masked ? uiTextEvidenceWorkspace("Режим без имён. Показан извлечённый текст.", "Anonymous mode. Showing the extracted text.")
        : uiTextEvidenceWorkspace("В оригинале точное место не установлено. Показан извлечённый текст.", "No exact location established in the original. Showing the extracted text."));
      markCriterion($("#wdText",root),criterion,true);
    }
    function showTextCandidate(choice){
      showText();
      const panel=$("#wkMatchContext",root);if(!panel)return;
      const label=document.createElement("b"),pre=document.createElement("pre"),mark=document.createElement("mark");
      label.textContent=choice.label+" · "+t("выбранный фрагмент","selected excerpt");
      mark.textContent=choice.quote;mark.className="criterion-mark";
      const raw=extracted.raw;
      pre.append(document.createTextNode((choice.from?"…":"")+raw.slice(choice.from,choice.start)),mark,document.createTextNode(raw.slice(choice.end,choice.to)+(choice.to<raw.length?"…":"")));
      panel.replaceChildren(label,pre);panel.hidden=false;panel.tabIndex=-1;panel.focus({preventScroll:true});
      mode(false,t("Показан точный фрагмент сохранённого извлечённого текста. Его наличие само по себе не подтверждает утверждение.","Exact excerpt from the saved extraction. Its presence alone does not establish the claim."));
    }
    async function showCandidate(choice,out){
      if(!alive||out.hidden)return;
      if(choice.type==="text"){showTextCandidate(choice);return;}
      if(masked)return;
      const step=++lookup,view=navigation;
      try{
        // Read again before a jump. A cached preview from a changed workbook
        // cannot turn into a newly verified quote or a false cell address.
        cached=null;const model=await read(choice.path);if(!alive||out.hidden||step!==lookup||view!==navigation)return;
        if(choice.type==="original_text"){
          if(typeof model.text!=="string")throw Error();
          const actual=mappedText(model.text.replace(/\r\n?/gu,"\n"));
          const valid=textMatches(actual,choice.query).choices.some(x=>x.start===choice.start&&x.end===choice.end&&x.quote===choice.quote);
          if(!valid)throw Error();
          const ok=await show(choice.path,{model,textRange:{start:choice.start,end:choice.end,expected:choice.quote}});
          if(ok!==true&&alive&&!out.hidden)out.append(document.createTextNode(" "+t("Не удалось выделить выбранный фрагмент в оригинале. Сверьте извлечённый текст.","The selected excerpt could not be highlighted in the original. Check the extraction.")));
        }else if(choice.type==="cell"){
          const sh=(model.sheets||[]).find(x=>x.name===choice.cell.sheet);
          if(!sh||!cellHas(sh.cells?.[choice.cell.ref],choice.query))throw Error();
          const checked=verifyCell(model,choice.cell);if(checked.note)throw Error();
          await show(choice.path,{...checked,model});
        }else{
          let checked;
          if(choice.object)checked=verifyObject(model,choice.object);
          else if(choice.cell)checked=verifyCell(model,choice.cell);
          else if(choice.sheet!=null)checked=verifyCell(model,{sheet:choice.key});
          if(!checked||checked.note)throw Error();
          await show(choice.path,{...checked,model});
        }
      }catch(_){if(alive&&!out.hidden&&step===lookup)out.append(document.createTextNode(" "+t("Источник изменился или недоступен. Откройте замечание заново.","The source changed or is unavailable. Reopen this comment.")));}
    }
    function claimResults(out,result){
      const lead=document.createElement("p");lead.className="wk-source-note";
      lead.textContent=t("Совпадение текста или наличие адреса не доказывает вывод модели. Сверьте замечание вручную.","A matching excerpt or existing address does not prove the model's claim. Check the comment manually.")+(result.rejected?" "+t("Исходная проверка не подтвердила цитату. Результат и оценка не изменены.","The original audit did not verify the quotation. Its result and the grade are unchanged."):"");
      out.replaceChildren(lead);
      for(const claim of result.claims){
        const h=document.createElement("b");
        const label={multiple:t("Дословная цитата найдена несколько раз; место не уточнено.","The quotation occurs more than once; no specific location was given."),exact:t("Дословный фрагмент найден.","An exact excerpt was found."),similar:t("Похожий фрагмент, но дословного совпадения в проверенном тексте нет.","Similar excerpt only; no verbatim match in the graded text."),missing:t("Цитата не найдена в сохранённом извлечённом тексте.","The quotation was not found in the saved extraction."),limited:t("Точное место не установлено в доступной части текста.","No exact location established in the available text."),address:t("Возможные адреса. Выберите место для ручной сверки.","Possible addresses. Choose a location to inspect."),sheetUnknown:t("Лист не указан. Показаны доступные адреса с данными; выберите лист для ручной сверки.","Sheet not specified. Available cells with data are shown; choose a sheet to inspect manually.")}[claim.state];
        h.textContent=label+(claim.quote?` «${claim.quote.text}»`:"");out.append(h);
        const items=document.createElement("div");items.className="wk-match-list";
        for(const choice of claim.choices){
          const b=document.createElement("button");b.type="button";b.className="wk-match-option btn sm lock-ok";
          const title=document.createElement("strong"),context=document.createElement("small");title.textContent=choice.label;context.textContent=short(choice.context);b.append(title,context);
          b.onclick=()=>showCandidate(choice,out);items.append(b);
        }
        if(claim.choices.length)out.append(items);
        if(claim.truncated){const note=document.createElement("small");note.textContent=t("Показана только доступная часть совпадений.","Only the available portion of matches is shown.");out.append(note);}
      }
    }
    async function explain(button) {
      const out = button.nextElementSibling;
      const expanded = button.getAttribute("aria-expanded") === "true";
      button.setAttribute("aria-expanded",String(!expanded));
      out.hidden = expanded;
      if (expanded) return;
      const info = proofs[+button.dataset.proof], step = ++lookup, view = navigation;
      out.textContent = uiTextEvidenceWorkspace("Сверяю с работой…", "Checking against submission…");
      let result;
      try { result = await resolve(info); }
      catch (_) { result = missing(uiTextEvidenceWorkspace("Не удалось прочитать файл работы.", "Could not read the submission file.")); }
      if (!alive || out.hidden) return;
      if (result.noQuote&&!result.addressOnly) {
        out.textContent=t("Модель не привела дословную цитату. Если замечание об отсутствии элемента, текстовой цитатой это не подтверждается: сверьте документ, лист или требование вручную.","The model supplied no verbatim quotation. A claim that something is absent cannot be substantiated by quoting it: inspect the document, sheet or requirement manually.");
        const open=document.createElement("button");open.className="btn sm lock-ok";open.type="button";open.textContent=t("Открыть файл для сверки","Open file to inspect");open.onclick=()=>show(paths[+files.value]);out.append(open);return;
      }
      if (result.claims) {claimResults(out,result);return;}
      if (result.note) { out.textContent = result.note; return; }
      const heading = document.createElement("b");
      heading.textContent = result.label;
      const detail = document.createElement("span");
      detail.textContent = result.detail;
      out.replaceChildren(heading,detail,result.addressOnly
        ? (result.rejected?t("Этот адрес существует, но цитата не прошла проверку. Сверьте утверждение вручную.","This address exists, but the quotation could not be verified. Check the claim manually."):
          t("Это место в текущем файле, а не доказательство замечания. Сверьте утверждение вручную.","This is a location in the current file, not proof of the comment. Check the claim manually."))
        :t("Дословный фрагмент найден. Сверьте вывод модели по источнику.","Exact wording found. Check the model's conclusion against the source."));
      if (step !== lookup || view !== navigation) return;
      if (result.quote) await showQuote(result,info.item);
      else if(result.type==="address")await showCandidate(result,out);
      else await show(result.path,result);
    }
    async function expand(path) {
      if (!alive || !path || !await allowOriginal()) return;
      ++navigation;
      if (photoPath(path)) return openDocView(path, {title:filename(path),originalConfirmed:true});
      disposeViewer();
      cached = null;
      await openDocView(path,{title:filename(path),originalConfirmed:true,onClose:() => {
        if (!alive) return;
        for (const button of $$("[data-proof]",root)) {
          button.setAttribute("aria-expanded","false");
          button.nextElementSibling.hidden = true;
        }
        show(path);
      }});
    }
    function mount(container) {
      root = container;
      host = $("#wkReader",root);
      textBox = $("#wkSnapshot",root);
      files = $("#wkFile",root);
      const currentPath = () => paths[+files.value];
      const focus = $("#drawerClose");
      const previous = document.activeElement;
      current = {close() {
        alive = false;
        disposeViewer();
        cached = null;
        if (previous?.isConnected && !root.contains(previous)) previous.focus({preventScroll:true});
      }};
      for (const btn of $$("[data-wk-go]",root)) {
        const target = btn.dataset.wkGo === "wkRemarks" ? $("[data-wk-remarks]",root) : document.getElementById(btn.dataset.wkGo);
        if (!target) { btn.hidden = true; continue; }
        target.tabIndex = -1;
        btn.onclick = () => {
          target.scrollIntoView({block:"start",behavior:reducedMotion() ? "instant" : "smooth"});
          target.focus({preventScroll:true});
        };
      }
      for (const btn of $$("[data-proof]",root)) btn.onclick = () => explain(btn);
      for (const row of $$("[data-rubric-jump]",root)) {
        row.onclick = e => { if (!e.target.closest(".wk-proof")) $("[data-proof]",row)?.click(); };
      }
      files.onchange = () => show(currentPath());
      $("#wkText",root).onclick = showText;
      $("#wkDoc",root).onclick = () => show(currentPath());
      $("#wkExpand",root).onclick = () => expand(currentPath());
      for (const a of $$("[data-review-file]",root)) a.onclick = e => {
        e.preventDefault();
        show([w.path,...(w.source_paths || [])][+a.dataset.reviewFile]);
      };
      focus.focus({preventScroll:true});
      if (masked || !paths.length) showText();
      else show(paths[0]);
    }
    return {panel,proof,mount,showText,expand,show,locateQuote:q=>showQuote({quote:q},{}),criteria:() => criteria(w)};
  }

  function close() { current?.close(); current = null; }
  return {create,close};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextEvidenceWorkspace(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
