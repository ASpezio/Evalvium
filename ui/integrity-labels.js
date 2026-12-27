"use strict";
// Display-only classification. Similarity and authorship clues do not establish
// a violation. Only an explicit instructor decision earns a confirmed label.
const IntegrityLabels = (() => {
  const t=(ru,en)=>PVI18n.t(ru,en);
  const icons={ai:'<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.5l1.5 4.7L14 8l-4.5 1.7L8 14.5 6.3 9.7 2 8l4.3-1.8z"/></svg>',copy:'<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5" y="5" width="9" height="9" rx="1"/><path d="M11 5V2H2v9h3"/></svg>',mixed:'<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.5L15 14H1zM8 6v3m0 2v.2"/></svg>'};
  const name=k=>k==="ai"?t("ИИ","AI"):k==="copy"?t("Списывание","Copying"):k==="task"?t("Скрытый текст задания","Hidden assignment text"):t("ИИ или списывание","AI or copying");
  const stateLabel=s=>({confirmed:t("подтверждено преподавателем","confirmed by instructor"),teacher_two:t("преподаватель назначил «2»","instructor assigned a 2"),task_text:t("сверить, не доказывает ИИ","review; not proof of AI"),cleared:t("пометка снята","cleared"),content:t("оценено по содержанию","graded on content"),observed:t("признаки — проверить","indicators — review"),similarity:t("сходство — проверить","similarity — review"),unverified:t("вывод модели без подтверждения","unverified model claim"),recorded:t("записанная отметка","recorded flag"),mentioned:t("упоминается в отзыве","mentioned in feedback"),previous:t("сохранённое совпадение — проверить","previous match — review")}[s]||"");
  const resolved=m=>["cleared","content"].includes(m.state);
  const instructor=m=>["confirmed","teacher_two"].includes(m.state);
  const needsReview=m=>!resolved(m)&&!instructor(m);
  const marksForKind=(marks,k)=>marks.filter(m=>m.kind===k&&!resolved(m));
  const keys=["integrity-ai","integrity-copy","integrity-review","integrity-confirmed","integrity-resolved"];
  function matches(key,marks) {
    switch(key){
      case "integrity-ai":return marksForKind(marks,"ai").length>0;
      case "integrity-copy":return marksForKind(marks,"copy").length>0;
      case "integrity-review":return marks.some(needsReview);
      case "integrity-confirmed":return marks.some(instructor);
      case "integrity-resolved":return marks.some(resolved);
      default:return false;
    }
  }
  function counts(all) {
    const result={};for(const k of keys)result[k]=all.filter(m=>matches(k,m)).length;
    return result;
  }
  function badges(marks,{button=false,compact=false}={}) {
    if(!marks.length)return "";
    return `<span class="integrity-badges${compact?' compact':''}">${marks.map(m=>{
      const label=`${name(m.kind)} · ${stateLabel(m.state)}${m.percent!=null?` · ${m.percent}%`:''}`;
      const short=m.kind==="ai"?t("ИИ","AI"):m.kind==="copy"?t("Спис.","Copy"):t("ИИ/спис.","AI/copy");
      const marker=compact?(m.state==="recorded"?"!":m.state==="mentioned"?"?":""):"";
      const cls=`integrity-badge integrity-${m.kind==="task"?"mixed":m.kind} status-${m.state}${button?' lock-ok':''}`;
      const content=`${icons[m.kind]||icons.mixed}<span>${esc(compact?short+marker:label)}</span>`;
      return button?`<button type="button" class="${cls}" data-integrity-open="${m.kind}" aria-label="${esc(`${label}. ${t('Открыть наблюдения','Open observations')}`)}" title="${esc(label)}">${content}</button>`:`<span class="${cls}" title="${esc(label)}" aria-label="${esc(label)}">${content}</span>`;
    }).join("")}</span>`;
  }
  /* @edition checking */
  const list=x=>Array.isArray(x)?x:[];
  const aiKinds=new Set(["marker","style","style_jump","placeholder","prompt_leak"]);
  // Index current similarity pairs once for each rendered batch. Data contains
  // no identities in the labels. Both sides of a pair are marked, never just
  // the recipient of an automatic result or the later submission.
  function pairs(rows){
    const found=new Map();
    for(const p of list(rows)){
      const v=Number(p.score);if(!Number.isFinite(v)||v<0||v>100)continue;
      for(const id of [p.a,p.b])if(id)found.set(id,Math.max(found.get(id)??0,v));
    }
    return found;
  }
  function work(w,index=new Map(),row=null){
    const o=w?.outcome||{},llm=o.llm||{},out=[];
    const manual=o.override_violation||"",auto=o.auto_violation||o.violation||row?.violation_kind||"";
    const storedCopy=auto==="plagiarism"||o.violation==="plagiarism";
    const storedAi=auto==="ai"||o.violation==="ai";
    const scan=Number(w?.ai_observations||0)>0||list(w?.scan?.evidence).some(e=>aiKinds.has(e.kind));
    const taskText=Number(w?.assignment_text_observations||0)>0||list(w?.scan?.evidence).some(e=>["leak","hidden_copy"].includes(e.kind));
    const aiEvidence=list(o.ai_evidence).length>0||(!taskText&&(!!o.ai_suspect?.signs?.length||o.ai_suspect?.content_grade!=null));
    const claim=llm.ai_detected===true||list(llm.opinions).some(x=>x.ai_detected===true)||llm.second_opinion?.ai_detected===true;
    const aiSignal=scan||aiEvidence||claim||storedAi||!!o.ai_decision;
    let aiState="";
    if(manual==="ai")aiState="confirmed";
    else if(!manual&&o.ai_decision==="two")aiState="teacher_two";
    else if(aiSignal&&manual==="none")aiState="cleared";
    else if(o.ai_decision==="keep")aiState="content";
    else if(scan||aiEvidence)aiState="observed";
    else if(storedAi)aiState="recorded";
    else if(claim)aiState="unverified";
    if(aiState)out.push({kind:"ai",state:aiState});
    const direct=[...list(w?.plag).map(p=>Number(p.score)),index.get(w?.id)].filter(n=>Number.isFinite(n)&&n>=0&&n<=100);
    // Archive scores have the existing 0..1 backend format.
    const archived=list(w?.archive_hits).map(x=>Number(x.score)*100).filter(n=>Number.isFinite(n)&&n>=0&&n<=100);
    const previous=list(o.plag).length>0;
    const percent=[...direct,...archived].length?Math.round(Math.max(...direct,...archived)):null;
    let copyState="";
    if(manual==="plagiarism")copyState="confirmed";
    else if((percent!=null||previous||storedCopy)&&manual==="none")copyState="cleared";
    else if(percent!=null)copyState="similarity";
    else if(storedCopy)copyState="recorded";
    else if(previous)copyState="previous";
    if(copyState)out.push({kind:"copy",state:copyState,percent});
    if(taskText)out.push({kind:"task",state:"task_text"});
    return out;
  }
  function toolbar(all,active,attr){
    const n=counts(all);
    const items=[["integrity-ai",t("ИИ","AI"),"ai"],["integrity-copy",t("Списывание / сходство","Copying / similarity"),"copy"],["integrity-review",t("Нужна сверка","Needs review"),"mixed"],["integrity-confirmed",t("Подтверждено / решение преподавателя","Confirmed / instructor decision"),"mixed"],["integrity-resolved",t("Снято / по содержанию","Cleared / content-based grade"),"mixed"]];
    return `<section class="integrity-overview" aria-label="${t('Отбор по ИИ и списыванию','Filter by AI and copying indicators')}"><div class="integrity-overview-title">${t('ИИ и списывание','AI and copying')}</div><div class="integrity-filter-row">${items.map(([key,label,k])=>`<button type="button" class="integrity-filter integrity-${k} lock-ok" data-${attr}="${key}" aria-pressed="${active===key}">${icons[k]}<span>${label}</span><b>${n[key]}</b></button>`).join("")}</div><p class="small muted">${t('Числа — работы в текущей выборке; одна работа может иметь обе метки. Признаки ИИ и похожесть не доказывают нарушение. Метки не меняют оценки. Нажмите метку у работы, чтобы открыть наблюдения.','Counts refer to submissions in the current selection; a submission may have both labels. AI indicators and similarity are not proof of misconduct. Labels do not change grades. Select a label to open the observations.')}${attr==="f"?t(" Обычная выгрузка оценок и запись в журнал по-прежнему используют группу и задание."," Standard grade export and gradebook updates still use the group and assignment."):""}</p></section>`;
  }
  /* @end */
  /* @edition journal */
  function journal(cell){
    if(!cell)return [];
    const own=cell.violation_own||"",effective=cell.violation||"",flags=cell.comment_ignored?[]:String(cell.flag||"").split(",");
    const out=[];
    for(const [kind,v,flag] of [["ai","ai","ai_text"],["copy","plagiarism","copy_text"]]){
      if(own===v)out.push({kind,state:"recorded"});
      else if(flags.includes(flag))out.push({kind,state:"mentioned"});
      else if(effective===v)out.push({kind,state:"recorded"});
    }
    if(own==="mixed"||effective==="mixed")out.push({kind:"mixed",state:"recorded"});
    return out;
  }
  function journalStudent(s,topics){
    return (topics||[]).filter(t=>t.kind!=="custom").flatMap(t=>journal(s.cells?.[t.code]));
  }
  function journalSummary(s,topics){
    const rows=journalStudent(s,topics);
    return rows.length?`<span class="integrity-journal-summary">${["ai","copy","mixed"].map(kind=>{
      const selected=rows.filter(m=>m.kind===kind);if(!selected.length)return "";
      const recorded=selected.filter(m=>m.state==="recorded").length;
      return `<span class="integrity-journal-count integrity-${kind}" title="${esc(`${name(kind)}: ${recorded} ${t('записано','recorded')}, ${selected.length-recorded} ${t('упоминаний','mentions')}`)}">${icons[kind]} ${name(kind)} ${selected.length}</span>`;
    }).join("")}</span>`:"";
  }
  /* @end */
  return {badges,name,stateLabel,counts,matches,keys,
    /* @edition checking */
    work,pairs,toolbar,
    /* @end */
    /* @edition journal */
    journal,journalStudent,journalSummary,
    /* @end */
  };
})();
