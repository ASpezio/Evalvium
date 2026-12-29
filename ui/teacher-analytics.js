// Read-only teacher overview. Student identities, subjects, topics, criterion labels
// and actual grades come from the selected journal; never translate or rewrite them.
"use strict";
window.TeacherAnalytics = (() => {
  const T=(ru,en)=>PVI18n.t(ru,en);
  const own=(object,key)=>object && Object.hasOwn(object,key) ? object[key] : undefined;
  const cmp=(a,b)=>a.localeCompare(b,PVI18n.locale(),{numeric:true});
  const fmt=(n,d=1)=>n.toLocaleString(PVI18n.locale(),{maximumFractionDigits:d});
  const year=t=>{
    const term=String(t.semester||"").match(/(?:^|[^\d])((?:19|20)\d\d)\s*[/–—-]\s*(\d{4}|\d{2})(?!\d)/);
    if(term){const start=+term[1],end=term[2].length===2?Math.floor(start/100)*100+(+term[2]):+term[2];if(end===start+1)return start+"/"+String(end).slice(-2);}
    const date=String(t.issued||"").match(/^(\d{4})-(\d{2})-/);
    if(!date||+date[2]<1||+date[2]>12)return "";
    const start=+date[1]-(+date[2]<9?1:0);return start+"/"+String(start+1).slice(-2);
  };
  const cell=(s,t)=>own(s.cells,t.code);
  function observed(c){
    return c && !c.grade_excluded && !c.returned && !c.stale_grade && !c.missing_two && Number.isFinite(c.grade) && c.grade>=2 && c.grade<=5 ? c.grade:null;
  }
  const topicName=t=>[...new Set([t.code_label||t.code,t.title,t.subject,t.semester].filter(Boolean))].join(" · ");
  // Schema snapshots retain incomplete criteria with a null score. In older snapshots
  // only competency-linked evidence survived: never invent the missing criteria.
  function snapshot(c){
    if(observed(c)===null || !c.learning)return null;
    const fresh=Array.isArray(c.learning.criteria)&&c.learning.criteria.length>0;
    const source=fresh?c.learning.criteria:(Array.isArray(c.learning.scores)?c.learning.scores:[]);
    const rows=[],index=new Map();
    for(const entry of source){
      const name=typeof entry?.criterion==="string"?entry.criterion.trim():"", max=entry?.max;
      if(!name||!Number.isFinite(max)||max<=0)continue;
      const p=entry.points,pts=Number.isFinite(p)&&p>=0&&p<=max?p:null;
      const key=JSON.stringify([name,max]);
      if(!fresh&&index.has(key)){
        // A legacy criterion is repeated once per linked competency, not once per attempt.
        const row=rows[index.get(key)];if(row.points!==pts)row.points=null;
      }else{index.set(key,rows.length);rows.push({name,max,points:pts});}
    }
    return rows.length?{legacy:!fresh,rows}:null;
  }
  function compute(group,topics,studentName,rubricId){
    const people=group.students||[], rubrics=new Map(), samples=new Map(),hist=[0,0,0,0],debts=[],dates=new Map();
    let dated=0,undated=0,graded=0;
    for(const person of people){
      const personSamples=new Map();samples.set(person.name,personSamples);
      for(const t of topics){
        const c=cell(person,t),grade=observed(c);
        if(grade!==null){
          hist[Math.min(3,Math.floor(grade)-2)]++;graded++;
          if(person.name===studentName){
            const date=trendDate(c,t);
            if(date){const day=dates.get(date)||{sum:0,n:0};day.sum+=grade;day.n++;dates.set(date,day);dated++;}
            else undated++;
          }
        }
        // This is the engine's per-student, per-topic result. A blank cell, a
        // future date, or a displayed missing-two must not create an extra debt.
        const outstanding=Number(own(person.debt_by_topic,t.code)||0);
        if(outstanding>0)debts.push({person:person.name,topic:t,units:outstanding,
          reason:c?.returned_debt?"returned":c?.rule_debt||c?.viol_debt?"rule":t.overdue?"late":"recorded"});
        const sn=snapshot(c);if(!sn)continue;
        const id=JSON.stringify([t.code,sn.legacy,sn.rows.map(x=>[x.name,x.max])]);
        if(!rubrics.has(id))rubrics.set(id,{id,t,legacy:sn.legacy,criteria:sn.rows.map(x=>({name:x.name,max:x.max}))});
        personSamples.set(id,sn.rows);
      }
    }
    const byTopic=new Map();
    for(const r of rubrics.values()){const n=(byTopic.get(r.t.code)||0)+1;byTopic.set(r.t.code,n);r.number=n;}
    const schemes=[...rubrics.values()];
    return {people,topics,schemes,samples,hist,graded,debts,dated,undated,dates:[...dates].sort(([a],[b])=>a.localeCompare(b)),columns:schemes.filter(r=>rubricId==null||rubricId===r.id).flatMap(r=>r.criteria.map((criterion,i)=>({r,criterion,i})))};
  }
  // Compare only like-for-like: assignment, discipline, academic year, term,
  // full ordered criterion structure, competency and criterion ordinal.
  // Never infer an unmapped competency or count duplicate mapping rows.
  function competency(group,topics){
    const map=new Map(),people=group.students||[];
    const selected=topics.filter(x=>x.kind!=="custom");
    const identity=t=>[t.subject||"",year(t),t.semester||"",t.code_label||t.code||"",t.title||""];
    const counts=new Map();
    for(const t of selected){const k=JSON.stringify(identity(t));counts.set(k,(counts.get(k)||0)+1);}
    for(const t of selected){
      const task=identity(t);if(counts.get(JSON.stringify(task))!==1)continue;
      for(const person of people){
        const c=cell(person,t),snap=snapshot(c);if(!snap||snap.legacy)continue;
        const seen=new Set(),matches=new Map();
        for(const [i,r] of snap.rows.entries()){const key=JSON.stringify([r.name,r.max]);if(matches.has(key))matches.set(key,null);else matches.set(key,i);}
        for(const row of c.learning?.scores||[]){
          const j=matches.get(JSON.stringify([row.criterion,row.max])),code=row.code?.trim?.();if(!code||j==null)continue;
          const item=snap.rows[j];if(item.points===null || item.points!==row.points)continue;
          const key=JSON.stringify([task,snap.rows.map(x=>[x.name,x.max]),code,j]);if(seen.has(key))continue;seen.add(key);
          const rec=map.get(key)||{criterion:item.name,code,task:titleOf(t),canCompare:task.every(Boolean),n:0,total:people.length,sum:0};
          rec.sum+=100*item.points/item.max;rec.n++;map.set(key,rec);
        }
      }
    }
    function titleOf(t){return t.title||t.code_label||t.code||"";}
    return map;
  }
  function competencePanel(a,b){
    const rows=[...a].filter(([key,x])=>!b||(x.canCompare&&b.get(key)?.canCompare));
    if(!rows.length)return '<p>'+T("Нет сопоставимых наблюдений с привязанными компетенциями.","No comparable observations with mapped competencies.")+'</p>';
    const metric=x=>x?'<meter min="0" max="100" value="'+(x.sum/x.n)+'"></meter> '+fmt(x.sum/x.n)+'% · '+x.n+'/'+x.total:'—';
    return '<p class="small muted">'+T("Процент от максимума критерия; n/N — есть балл / всего студентов. Отсутствие результата не равно нулю. Сравнение описательное, не рейтинг групп.","Percentage of criterion maximum; n/N = observed / enrolled. Missing is not zero. This is descriptive, not a group ranking.")+'</p><div class="ji-scroll" tabindex="0"><table class="tp-table"><thead><tr><th>'+T("Компетенция и критерий","Competency and criterion")+'</th><th>'+T("Выбранная группа","Selected group")+'</th>'+(b?'<th>'+T("Группа сравнения","Comparison group")+'</th>':'')+'</tr></thead><tbody>'+rows.slice(0,200).map(([k,x])=>'<tr><th scope="row">'+esc(x.code)+' · '+esc(x.criterion)+' · '+esc(x.task)+'</th><td>'+metric(x)+'</td>'+(b?'<td>'+metric(b.get(k))+'</td>':'')+'</tr>').join("")+'</tbody></table></div>'+(rows.length>200?'<p>'+T("Показаны первые 200 строк. Уточните фильтр.","Showing the first 200 rows. Narrow the filters.")+'</p>':'');
  }
  function trendDate(c,t){
    // Use observed grade timestamps when present. Older journals sometimes have only an issue date.
    if(Number.isFinite(c?.date)&&c.date>0){
      const d=new Date(c.date*1000);if(!Number.isNaN(d.getTime()))return [String(d.getFullYear()).padStart(4,"0"),String(d.getMonth()+1).padStart(2,"0"),String(d.getDate()).padStart(2,"0")].join("-");
    }
    const fallback=String(t.issued||"").slice(0,10);
    return /^\d{4}-\d{2}-\d{2}$/.test(fallback)&&Number.isFinite(Date.parse(fallback))?fallback:"";
  }
  const band=p=>p==null?"na":p<50?"low":p<80?"mid":"high";
  const fill={high:"C6EFCE",mid:"FFEB9C",low:"FFC7CE",na:"D8DCE6"};
  const strength=b=>({high:T("Освоено","Strong"),mid:T("В процессе","Developing"),low:T("Нужна практика","Needs practice"),na:T("Нет данных","No data")})[b];
  const why=k=>({late:T("Прошёл срок","Overdue"),returned:T("На доработку","Returned"),rule:T("Правило журнала","Gradebook rule"),recorded:T("Долг по журналу","Outstanding")})[k];
  const rubricName=r=>topicName(r.t)+" · "+T("рубрика ","rubric ")+r.number+(r.legacy?T(" (архивная, только связанные критерии)"," (legacy: linked criteria only)"):"");
  const columnName=c=>rubricName(c.r)+" · "+c.criterion.name+" ["+(c.i+1)+"]";
  const pct=(points,max)=>Number((points/max*100).toFixed(2));
  function point(m,p,c){return m.samples.get(p.name)?.get(c.r.id)?.[c.i]?.points??null;}
  function workbook(model,scope){
    const student=T("Студент","Student"),legend=T("Зелёный: ≥80%; жёлтый: 50–<80%; красный: <50%; серый: данных нет. Числа от 0 до 100, не оценки журнала.","Green: ≥80%; yellow: 50–<80%; red: <50%; gray: no data. Values are 0 to 100, not gradebook grades.");
    const sheets=[];
    // Split wide matrices and long evidence lists without silently dropping observations.
    for(let i=0;i<model.columns.length;i+=100){
      const cols=model.columns.slice(i,i+100), rows=[],fills=[];
      for(const p of model.people){const row=[p.name],f=["TEXT"];
        for(const c of cols){const value=point(model,p,c),v=value===null?null:pct(value,c.criterion.max);row.push(v==null?"—":v);f.push(fill[band(v)]);}
        rows.push(row);fills.push(f);
      }
      sheets.push({name:T("Карта","Heatmap")+(i?" "+(i/100+1):""),title:scope,heads:[student,...cols.map(c=>columnName(c)+" (%)")],rows,fills,widths:[30,...cols.map(()=>25)],frozen:1});
    }
    const heads=[student,T("Задание","Assignment"),T("Рубрика","Rubric"),T("Критерий","Criterion"),T("Баллы","Points"),T("Максимум","Maximum"),"%",T("Уровень","Band")];
    let detail,serial=0;
    const newDetail=()=>{serial++;detail={name:T("Данные","Scores")+(serial>1?" "+serial:""),title:scope,heads,rows:[],fills:[],widths:[30,35,16,36,13,13,10,20],frozen:1};sheets.push(detail);};
    newDetail();
    for(const p of model.people)for(const c of model.columns){
      const n=point(model,p,c),v=n==null?null:pct(n,c.criterion.max);if(detail.rows.length>=100000)newDetail();
      detail.rows.push([p.name,topicName(c.r.t),c.r.number,c.criterion.name,n==null?"—":n,c.criterion.max,v==null?"—":v,strength(band(v))]);
      detail.fills.push(["TEXT","TEXT","","TEXT","","",fill[band(v)],fill[band(v)]]);
    }
    sheets.push({name:T("Легенда","Legend"),title:scope,heads:[T("Как читать карту","Reading the heatmap")],rows:[[legend],[T("Процент = сохранённые баллы / максимум критерия × 100. Никаких подстановок по итоговой оценке. Отдельная колонка на критерий задания и версию состава рубрики.","Percent = stored points / criterion maximum × 100. No final grades are substituted. Each assignment and rubric layout has separate columns.")],[T("Архивная рубрика: учтены только сохранённые баллы, привязанные к компетенциям. Пустая ячейка не равна нулю.","Legacy rubric: only saved competency-linked scores are available. Missing is not zero.")]],widths:[110],frozen:0});
    return sheets;
  }
  function trend(model,term,student){
    if(!student||!term)return '<p class="muted small">'+T("Выберите студента и один семестр. Без этого линия не строится.","Choose a student and one semester to see their trend.")+'</p>';
    if(!model.dates.length)return '<p class="muted small">'+T("Нет выставленных оценок с известной датой.","No dated, recorded grades.")+'</p>';
    const dates=model.dates, a=Date.parse(dates[0][0]),b=Date.parse(dates.at(-1)[0]),X=k=>a===b?260:22+(Date.parse(k)-a)/(b-a)*476,Y=v=>98-(v-2)*26;
    const points=dates.map(([date,x])=>[X(date),Y(x.sum/x.n)]);
    const chart='<svg class="ta-line" viewBox="0 0 520 112" role="img" aria-label="'+T("Динамика средних по дням, шкала от 2 до 5. Числа приведены в таблице.","Daily grade averages on a scale from 2 to 5; values are available in the table.")+'">'+[2,3,4,5].map(v=>'<text x="0" y="'+(Y(v)+4)+'">'+v+'</text><path class="ta-grid" d="M22 '+Y(v)+' H498"/>').join("")+
      '<polyline points="'+points.map(x=>x.join(",")).join(" ")+'"/>'+points.map(([x,y])=>'<circle cx="'+x+'" cy="'+y+'" r="3.6"/>').join("")+'</svg>';
    const note=T("Только фактические оценки. На одну дату берётся их среднее; дата записи, а если её нет — дата выдачи темы. Неточные даты не додумываются.","Only recorded grades. Each point is the mean for that day, using the grade date or, if absent, the topic’s issue date. Unknown dates are not inferred.");
    return chart+'<div class="ta-range"><span>'+dates[0][0]+'</span><span>'+dates.at(-1)[0]+'</span></div><p class="small muted">'+note+' '+T("Без даты: ","Undated: ")+model.undated+'</p><details><summary>'+T("Значения по датам","Values by date")+'</summary><div class="ji-scroll"><table class="tp-table"><thead><tr><th>'+T("Дата","Date")+'</th><th>'+T("Среднее","Mean")+'</th><th>'+T("Оценок","Grades")+'</th></tr></thead><tbody>'+dates.map(([d,x])=>'<tr><th>'+d+'</th><td>'+fmt(x.sum/x.n,2)+'</td><td>'+x.n+'</td></tr>').join("")+'</tbody></table></div></details>';
  }
  function selectControl(el,list,selected,multiLabel){
    const choices=list.slice();if(multiLabel!=null)choices.unshift([null,multiLabel]);el.replaceChildren();
    choices.forEach(([value,label],i)=>{const option=new Option(label,String(i));option.selected=value===selected;el.add(option);});
    const index=choices.findIndex(([value])=>value===selected);
    el.selectedIndex=index>=0?index:choices.length?0:-1;
    return {get:()=>choices[el.selectedIndex]?.[0]??null};
  }
  function open(){
    if(S.state?.vault_locked)return;
    if(typeof BlindReview!=="undefined"&&BlindReview.active())return toast(T("Сначала верните ФИО в разделе «Работы студентов».","Restore student names under Student submissions first."));
    const md=simpleModal(T("Обзор преподавателя","Teacher overview"),'<div class="ta" data-ta><p role="status">'+T("Читаю оценки и сохранённые рубрики…","Reading grades and saved rubrics…")+'</p></div>',{width:1020});
    md.el.classList.add("ta-veil");
    const root=md.el.querySelector("[data-ta]"),active=()=>md.el.isConnected;
    const scope={group:S.jGroup||null,year:null,term:S.jFilter?.semester||null,subject:S.jFilter?.subject||null,assignment:null,rubric:null,student:null,reason:null,dp:0,hp:0,hc:0};
    // A snapshot, not an editor: opening/closing filters never writes to the gradebook.
    const build=view=>{
      if(!active())return;
      if(!view.groups?.length){root.textContent=T("Журнал пуст. Добавьте группу и оценки.","The gradebook is empty. Add a group and grades first.");return;}
      const field=(k,l)=>'<label>'+l+'<select class="select input" data-ta-field="'+k+'"></select></label>';
      root.innerHTML='<p class="small muted">'+T("Текущая выборка журнала. Здесь можно менять фильтры, не затрагивая оценки.","Explore the current gradebook. Changing filters here never changes grades.")+'</p><div class="ta-fields">'+field("group",T("Группа","Group"))+field("year",T("Учебный год","Academic year"))+field("term",T("Семестр","Semester"))+field("subject",T("Предмет","Subject"))+
        field("assignment",T("Задание / тема","Assignment / topic"))+'</div><p class="small muted">'+T("Учебный год берётся из названия семестра или даты выдачи (сентябрь – август). При отсутствии этих данных год не указан.","Academic year comes from the semester name or the issue date (September to August). Otherwise it is unspecified.")+'</p>'+
        '<div class="ta-panels"><section><h3>'+T("Распределение оценок","Grade distribution")+'</h3><div data-ta-dist></div></section><section><h3>'+T("Динамика студента","Student trend")+'</h3>'+field("student",T("Студент","Student"))+'<div data-ta-trend></div></section></div>'+
        '<section><h3>'+T("Компетенции и сравнение групп","Competencies and group comparison")+'</h3>'+field("compare",T("Сравнить с группой","Compare with group"))+'<div data-ta-skills></div></section>'+
        '<section><h3>'+T("Долги по журналу","Outstanding work")+'</h3>'+field("reason",T("Показать","Show"))+'<div data-ta-debts></div></section>'+
        '<section><h3>'+T("Карта критериев рубрики","Rubric criterion heatmap")+'</h3><p class="small muted">'+T("В каждой ячейке — процент от сохранённого максимума критерия. Итоговая оценка, в том числе ручная, не подставляется. Разные задания и составы рубрик не объединяются.","Each cell shows a percentage of the stored criterion maximum. Final grades, including manual grades, are never substituted. Distinct assignments and rubric layouts stay separate.")+'</p><div class="ta-actions">'+field("rubric",T("Рубрика","Rubric"))+'<button class="btn" type="button" data-ta-export></button></div><p class="small muted">'+T("В файле Excel будут имена студентов и баллы по критериям. Файл сохраняется только по выбранному вами пути.","The Excel file contains student names and criterion scores. It is saved only to the location you choose.")+'</p><div data-ta-matrix></div></section>';
      const node=k=>root.querySelector('[data-ta-'+k+']'),controls=Object.fromEntries([...root.querySelectorAll("[data-ta-field]")].map(el=>[el.dataset.taField,el])),buffer={};
      const unique=(items,sel)=>[...new Set(items.map(sel))].sort(cmp);
      const note=T("Не указано","Not specified");
      const choose=(k,list,all=null)=>{const opts=selectControl(controls[k],list,scope[k],all);buffer[k]=opts;scope[k]=opts.get();};
      const names=vs=>vs.map(v=>[v,v||note]),any=T("Все","All");
      let model,scopeLabel;
      function draw(){
        choose("group",view.groups.map(g=>[g.name,g.name]));
        const g=view.groups.find(x=>x.name===scope.group);
        let topics=(g.topics||[]).filter(t=>t.kind!=="custom");
        choose("year",names(unique(topics,year)),any);if(scope.year!==null)topics=topics.filter(t=>year(t)===scope.year);
        const terms=unique(topics,t=>t.semester||"");
        choose("term",terms.map(v=>[v,semesterChoiceLabel(v,terms,T)||note]),any);if(scope.term!==null)topics=topics.filter(t=>(t.semester||"")===scope.term);
        choose("subject",names(unique(topics,t=>t.subject||"")),any);if(scope.subject!==null)topics=topics.filter(t=>(t.subject||"")===scope.subject);
        choose("assignment",topics.map(t=>[t.code,topicName(t)]),any);if(scope.assignment!==null)topics=topics.filter(t=>t.code===scope.assignment);
        choose("student",(g.students||[]).map(p=>[p.name,p.name]),T("Выберите студента","Choose a student"));
        model=compute(g,topics,scope.student,null);
        choose("rubric",model.schemes.map(r=>[r.id,rubricName(r)]),any);
        if(scope.rubric!==null)model.columns=model.columns.filter(c=>c.r.id===scope.rubric);
        choose("reason",["late","returned","rule","recorded"].map(v=>[v,why(v)]),any);
        scopeLabel=[g.name,scope.year,scope.term,scope.subject,topics.length===1?topicName(topics[0]):"",scope.rubric?rubricName(model.schemes.find(r=>r.id===scope.rubric)):""].filter(Boolean).join(" · ");
        const labels=["2–<3","3–<4","4–<5","5"];
        node("dist").innerHTML='<p class="small muted">'+T("Выставлено оценок: ","Recorded grades: ")+model.graded+'. '+T("Пустые, устаревшие, подставленные «2» и оценки, исключённые по правилам журнала, не учитываются.","Empty, stale and imputed grades, and grades excluded by gradebook rules, are not counted.")+'</p>'+model.hist.map((n,i)=>'<div class="ta-bar"><b>'+esc(labels[i])+'</b><span><i style="width:'+(model.graded?100*n/model.graded:0)+'%"></i></span><strong>'+n+'</strong></div>').join("");
        node("trend").innerHTML=trend(model,scope.term,scope.student);
        choose("compare",view.groups.filter(x=>x.name!==g.name).map(x=>[x.name,x.name]),T("Без сравнения","No comparison"));
        const other=view.groups.find(x=>x.name===scope.compare);
        node("skills").innerHTML=competencePanel(competency(g,topics),other?competency(other,other.topics||[]):null);
        const debts=model.debts.filter(d=>!scope.reason||d.reason===scope.reason),per=20;
        scope.dp=Math.min(scope.dp,Math.max(0,Math.ceil(debts.length/per)-1));
        node("debts").innerHTML='<p class="small muted">'+T("Студент × задание: ","Student × topic: ")+debts.length+'. '+T("Основание берётся из правил журнала: пустая ячейка сама по себе не считается долгом.","Uses the gradebook’s outstanding-work rules. A blank cell alone does not count.")+'</p>'+
          (debts.length?'<div class="ji-scroll" tabindex="0"><table class="tp-table"><thead><tr><th>'+T("Студент","Student")+'</th><th>'+T("Задание","Assignment")+'</th><th>'+T("Основание","Reason")+'</th><th>'+T("Срок","Due")+'</th></tr></thead><tbody>'+debts.slice(scope.dp*per,(scope.dp+1)*per).map((d,i)=>'<tr><th><button type="button" class="btn sm" data-ta-person="'+i+'">'+esc(d.person)+'</button></th><td>'+esc(topicName(d.topic))+'</td><td><span class="ta-pill ta-'+d.reason+'">'+why(d.reason)+'</span></td><td>'+esc(d.topic.deadline||"—")+'</td></tr>').join("")+'</tbody></table></div>'+pager("dp",scope.dp,debts.length,per):'<p>'+T("Долгов в этой выборке нет.","No outstanding work in this selection.")+'</p>');
        for(const b of node("debts").querySelectorAll("[data-ta-person]"))b.onclick=()=>{const d=debts[scope.dp*per+Number(b.dataset.taPerson)];scope.student=d.person;scope.term=d.topic.semester||"";scope.hp=scope.hc=scope.dp=0;draw();controls.student.focus();};
        const rows=model.people,cs=model.columns;
        scope.hp=Math.min(scope.hp,Math.max(0,Math.ceil(rows.length/20)-1));scope.hc=Math.min(scope.hc,Math.max(0,Math.ceil(cs.length/8)-1));
        const slice=cs.slice(scope.hc*8,(scope.hc+1)*8);
        node("matrix").innerHTML=cs.length?'<p class="small">'+T("Зелёный ≥80%, жёлтый 50–<80%, красный <50%. Прочерк — нет данных, не ноль.","Green ≥80%, yellow 50–<80%, red <50%. A dash means no data, not zero.").replaceAll("<","&lt;")+'</p><div class="ji-scroll" tabindex="0"><table class="tp-table ta-heat"><thead><tr><th>'+T("Студент","Student")+'</th>'+slice.map(c=>'<th scope="col">'+esc(c.criterion.name)+'<small>'+esc(topicName(c.r.t))+' · '+T("рубрика ","rubric ")+c.r.number+' · '+T("макс. ","max ")+fmt(c.criterion.max,2)+'</small></th>').join("")+'</tr></thead><tbody>'+rows.slice(scope.hp*20,(scope.hp+1)*20).map(p=>'<tr><th scope="row">'+esc(p.name)+'</th>'+slice.map(c=>{const n=point(model,p,c),v=n==null?null:pct(n,c.criterion.max),str=v==null?T("Нет данных","No data"):fmt(v,2)+'%';return '<td class="ta-'+band(v)+'" title="'+esc(strength(band(v)))+'">'+str+(n==null?"":'<small>'+fmt(n,2)+' / '+fmt(c.criterion.max,2)+'</small>')+'</td>';}).join("")+'</tr>').join("")+'</tbody></table></div>'+pager("hp",scope.hp,rows.length,20)+pager("hc",scope.hc,cs.length,8):'<p>'+T("В выборке нет сохранённых баллов рубрики. Оценка журнала не заменяет баллы критериев. У старых записей доступны только критерии, привязанные к компетенциям.","No saved rubric points in this selection. A grade is not a criterion score. Older entries may have only competency-linked criteria.")+'</p>';
        const exp=node("export");exp.textContent=T("Скачать Excel с картой","Export heatmap to Excel");exp.disabled=!cs.length;
        for(const b of root.querySelectorAll("[data-ta-page]"))b.onclick=()=>{scope[b.dataset.taPage]+=Number(b.dataset.step);draw();};
      }
      function pager(key,page,total,size){if(total<=size)return '';const label=key==="hc"?T("Критерии","Criteria"):T("Строки","Rows");return '<div class="ta-pages"><span>'+label+' '+(page*size+1)+'–'+Math.min(total,(page+1)*size)+' / '+total+'</span>'+[-1,1].map(d=>'<button type="button" class="btn sm" data-ta-page="'+key+'" data-step="'+d+'" aria-label="'+(d<0?T("Назад","Previous"):T("Далее","Next"))+'" '+((d<0?!page:(page+1)*size>=total)?"disabled":"")+'>'+(d<0?"←":"→")+'</button>').join("")+'</div>';}
      for(const [k,el] of Object.entries(controls))el.onchange=()=>{scope[k]=buffer[k].get();scope.dp=scope.hp=scope.hc=0;draw();};
      node("export").onclick=async()=>{
        if(!model.columns.length)return;
        if(model.people.length*model.columns.length>100000){toast(T("Слишком большая карта. Выберите один семестр, предмет, задание или рубрику.","This heatmap is too large. Narrow it by semester, subject, assignment or rubric."),"err");return;}
        const frozen=model,title=scopeLabel;
        const path=await pickSave(T("Карта критериев","Rubric heatmap")+" - "+scope.group.replace(/[\\/:*?"<>|]/g,"_")+".xlsx","xlsx");if(!path)return;
        try{await withProgress(T("Сохраняю карту критериев в Excel","Saving Excel heatmap"),()=>api("stats_export",{format:"xlsx",path,sheets:workbook(frozen,title)}),path);}catch(e){toast(String(e),"err");}
      };
      draw();
    };
    api("journal",{learning:true,missing_two:false}).then(build).catch(e=>{if(active())root.textContent=String(e);});
  }
  return {open,compute,workbook,year,observed,competency};
})();
