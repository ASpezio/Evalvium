/* Срез по критериям и расчёт итога берём из ядра, а не угадываем
 * из текста отзывов. Персональные PDF собираются только на этом устройстве. */
"use strict";
window.JournalInsights = (() => {
  function matrix(out, data) {
    const { rows, total, codes } = data;
    const line = (student, i) => `<tr><th scope="row">${esc(student.name)}</th>${student.cells.map((cell, k) =>
      `<td><button class="ji-detail" data-comp="${k}" data-person="${i}"
         title="${esc(student.name)} · ${esc(codes[k])}${JText(": показать основания", ": show supporting evidence")}">
        ${!cell || cell.archived ? `—<small>${cell?.archived ? JText("архив", "archived") : JText("нет данных", "no data")}</small>` :
          `<b>${fmtG(cell.pct)} %</b><small>${fmtG(cell.points)} ${JText("из", "of")} ${fmtG(cell.max)}</small>`}</button></td>`
    ).join("")}</tr>`;
    out.innerHTML = `<p class="small muted">${JText("Нажмите на код или результат, чтобы увидеть работы и критерии. Процент — сумма набранных баллов от суммы максимумов. Прочерк не означает «не освоено».", "Select a code or result to view submissions and criteria. Percentages use total points earned divided by total possible. A dash means no data, not a failed competency.")}</p>
      <div class="fg-scroll ji-matrix"><table class="tp-table"><thead><tr><th>${JText("Студент", "Student")}</th>${codes.map((code, k) =>
        `<th scope="col"><button class="ji-detail" data-comp="${k}" title="${JText("Работы и критерии по группе", "Group submissions and criteria")}">${esc(code)}</button></th>`
      ).join("")}</tr></thead><tbody>${rows.map(line).join("")}</tbody><tfoot>${line(total, -1)}</tfoot></table></div>
      <section class="ji-support" hidden tabindex="-1"></section>`;
    const panel = $(".ji-support", out);
    out.onclick = e => {
      const button = e.target.closest("[data-comp]");
      if (!button) return;
      const k = +button.dataset.comp, student = rows[+button.dataset.person];
      const details = (student ? [student] : rows).flatMap(s => (s.evidence || [])
        .filter(x => x.code === codes[k]).map(x => ({ ...x, author:s.name })));
      const direct = details.filter(x => x.criterion?.trim());
      const shown = student || total, cell = shown.cells[k];
      const summary = direct.length && cell && !cell.archived
        ? `${fmtG(cell.points)} ${JText("из", "of")} ${fmtG(cell.max)} ${JText("баллов ·", "points ·")} ${fmtG(cell.pct)} ${JText("% · критериев с оценкой:", "% · scored criteria:")} ${direct.length}`
        : JText("Недостаточно данных: нет оценённых критериев с этим кодом.", "Insufficient data: no scored criteria with this code.");
      const supporting = x => x.criterion?.trim() ? esc(x.criterion) :
        (x.max != null ? JText("Архив: критерий не сохранён. Не входит в подтверждённые баллы.", "Archived criterion not retained; excluded from confirmed points.") :
          JText("Код указан в РПД, но баллов по критерию нет.", "The course outline lists this code, but no criterion score is available."));
      panel.innerHTML = `<h3>${esc(codes[k])} · ${esc(shown.name)}</h3><p>${summary}</p>
        ${details.length ? `<div class="ji-scroll"><table class="tp-table">
          <thead><tr>${student ? "" : ("<th>" + JText("Студент", "Student") + "</th>")}<th>${JText("Работа", "Assignment")}</th><th>${JText("Критерий", "Criterion")}</th><th>${JText("Баллы", "Points")}</th></tr></thead>
          <tbody>${details.map(x=>`<tr>${student ? "" : `<td>${esc(x.author)}</td>`}
            <td>${esc(x.work)}</td><td>${supporting(x)}</td>
            <td>${x.criterion?.trim() ? `${fmtG(x.points)} / ${fmtG(x.max)}` : "—"}</td></tr>`).join("")}</tbody></table></div>` : ""}
        <p class="small muted">${JText("Ноль баллов за отдельный критерий не определяет освоение всей компетенции. Общая оценка за работу не заменяет оценку критерия.", "A zero on one criterion does not establish that the whole competency has not been attained.")}</p>`;
      panel.hidden = false;
      panel.focus({preventScroll:true});
      panel.scrollIntoView({block:"nearest"});
    };
  }

  function options() {
    try {
      const saved = JSON.parse(localStorage.getItem("jexpCols") || "{}");
      return { final_round:saved.__round || "0.5", final_na:!!saved.__na };
    } catch { return {}; }
  }

  /* @edition journal */
  // Used only with the allow-listed presentation returned by the importer, or our own export form.
  function rememberExport(p) {
    const read=k=>JSON.parse(localStorage.getItem(k)||"{}");
    const cols={...read("jexpCols"),...(p.cols||{})};
    const mode=p.sem_mode==="filter" ? (p.f_semester?"one":"all"):p.sem_mode;
    for(const [key,val] of Object.entries({__sem:mode,__sum:p.summary,__round:p.final_round,
      __na:p.final_na,__year:p.year_mode,__parts:p.parts})) if(val!=null)cols[key]=val;
    const appearance=read("jexpPresentation");
    for(const k of ["competencies","round_average","attendance_result","hide_semester_year","att_labels","semesters","f_semester"])
      if(p[k]!=null)appearance[k]=p[k];
    if(p.sem_mode && !p.f_semester)delete appearance.f_semester;
    if(p.sem_mode && !p.semesters?.length)delete appearance.semesters;
    localStorage.setItem("jexpCols",JSON.stringify(cols));
    localStorage.setItem("jexpMarks",JSON.stringify({...read("jexpMarks"),...(p.marks||{})}));
    localStorage.setItem("jexpPresentation",JSON.stringify(appearance));
  }

  // One group at a time: an identical name or topic in another group must
  // never contribute to this baseline. Compare only observed journal marks.
  function studentProfile(host, group, topics, state) {
    if (!host) return;
    if (!group || !group.students.length) {
      host.textContent = JText("Для персонального графика выберите одну группу со студентами.", "Select one group with students to view a student chart.");
      return;
    }
    const students = group.students;
    if (!students.some(p => p.name === state.student)) state.student = "";
    if (!topics.some(t => t.code === state.topic)) state.topic = "";
    const topicLabel = t => [...new Set([journalCode(t), t.title, t.subject, t.semester].filter(Boolean))].join(" · ");
    host.innerHTML = `<div class="ji-profile-head"><div><h3>${JText("Студент и группа по темам", "Student and group by topic")}</h3>
      <p class="small muted">${JText("Сопоставьте оценку с результатами остальных студентов той же группы.", "Compare the student’s grade against other students in the same group.")}</p></div>
      <label>${JText("Студент", "Student")}<select class="input select" data-ji-student><option value="">${JText("Выберите студента", "Select a student")}</option>${students.map(s => `<option value="${esc(s.name)}">${esc(s.name)}</option>`).join("")}</select></label>
      <label>${JText("Тема", "Topic")}<select class="input select" data-ji-topic><option value="">${JText("Все темы выборки", "All topics in selection")}</option>${topics.map(t => `<option value="${esc(t.code)}">${esc(topicLabel(t))}</option>`).join("")}</select></label></div>
      <div class="ji-profile-result" data-ji-profile-result></div>`;
    const student = host.querySelector("[data-ji-student]"), topic = host.querySelector("[data-ji-topic]");
    student.value = state.student;
    topic.value = state.topic;
    const value = (s,t) => {
      const c = s.cells?.[t.code];
      return c && !c.returned && !c.stale_grade && !c.missing_two
        && Number.isFinite(c.grade) && c.grade >= 2 && c.grade <= 5 ? c.grade : null;
    };
    const number = n => Number(n.toFixed(2)).toLocaleString("ru-RU");
    const redraw = () => {
      const area = host.querySelector("[data-ji-profile-result]");
      const person = students.find(s => s.name === student.value);
      state.student = student.value;
      state.topic = topic.value;
      if (!person) { area.replaceChildren(); return; }
      const others = students.filter(s => s !== person), selected = topics.filter(t => !topic.value || t.code === topic.value);
      let count = 0;
      const mark = n => n == null ? "—" : number(n);
      const chart = (n,css) => n == null ? "" : `<span aria-hidden="true" class="ji-profile-track"><i class="${css}" style="width:${(n/5)*100}%"></i></span>`;
      const rows = selected.map(t => {
        const mine = value(person,t);
        if (mine != null) count++;
        const vals = others.map(s => value(s,t)).filter(x => x != null);
        const avg = vals.length ? vals.reduce((sum,n) => sum+n,0)/vals.length : null;
        return `<tr><th scope="row">${esc(topicLabel(t))}</th>
          <td>${mark(mine)}${chart(mine,"mine")}</td><td>${mark(avg)}${chart(avg,"peers")}</td>
          <td>${vals.length} ${JText("из", "of")} ${others.length}</td></tr>`;
      }).join("");
      area.innerHTML = `<p><b>${esc(person.name)}</b> ${JText("· оценено тем:", "· topics graded:")} ${count} ${JText("из", "of")} ${selected.length}.</p>
        <div class="ji-scroll" tabindex="0" role="region" aria-label="${JText("Оценки по темам", "Grades by topic")}"><table class="tp-table"><thead><tr>
        <th>${JText("Тема", "Topic")}</th><th>${JText("Студент", "Student")}</th><th>${JText("Среднее остальных", "Average of other students")}</th><th>${JText("У остальных есть оценка", "Others with a grade")}</th></tr></thead><tbody>${rows}</tbody></table></div>
        <p class="small muted">${JText("Шкала столбцов от 0 до 5. Прочерк означает, что нет оценки для сравнения. Берутся показанные в журнале оценки от 2 до 5; возвраты, прежние попытки и подставленные двойки за пропуск не учитываются. Это срез ячеек, не формула аттестации. Персональный выбор не меняет групповые графики и выгрузки.", "Bar scale: 0 to 5. A dash means no grade is available for comparison.")}</p>`;
    };
    student.onchange = topic.onchange = redraw;
    redraw();
  }

  async function refreshGrade(options) {
    try { rememberExport(options); } catch { /* нет хранилища */ }
    if (S.view !== "journal") return;
    try {
      await loadJournal("journal", {final_round:options.final_round,final_na:options.final_na});
      if (S.view === "journal") renderJournal();
    } catch (e) { toast(String(e),"err"); }
  }

  function gradeButton(s) {
    const grade = s.semester_result?.grade || "—";
    return `<button type="button" class="ji-detail" data-jr-final="${esc(s.name)}"
      title="${JText("Как получился итог:", "How the result was calculated:")} ${esc(s.name)}">${esc(grade)}</button>`;
  }

  function calculation(group, student, filter) {
    if (!student?.semester_result) return;
    const r = student.semester_result;
    const included = new Set(r.included);
    const why = t => {
      const x = student.cells[t.code] || {};
      if (t.kind === "custom") return JText("Свой столбец, в средний не входит", "Custom column; excluded from average");
      if (t.kind === "exam") return JText("Аттестация учитывается отдельно", "Final assessment counted separately");
      if (x.returned) return x.returned_debt ? JText("Возвращена на доработку, долг без оценки", "Returned for revision; outstanding without a grade") : JText("Возвращена на доработку, без оценки", "Returned for revision without a grade");
      if (x.viol_debt || x.rule_debt) return included.has(t.code) ? JText("Есть долг, оценка учитывается", "Outstanding; grade included") : JText("Долг вместо оценки", "Outstanding instead of a grade");
      if (x.violation && x.grade != null && !included.has(t.code)) return JText("Оценка исключена из среднего по настройкам журнала. Нарушение не добавляет долг", "Grade excluded from the average under gradebook rules. Violation flag retained.");
      if (x.missing_two) return JText("Автоматическая двойка за несданную работу", "Automatic grade of 2 for missing work");
      if (x.grade == null) return t.due ? JText("Нет оценки, есть долг", "No grade; outstanding") : JText("Нет оценки", "No grade");
      if (x.raw != null && x.raw !== x.grade) return `${JText("Тест:", "Test:")} ${fmtNum(x.raw)} ${JText("заменено на", "replaced with")} ${fmtNum(x.grade)}`;
      return t.kind === "test" ? JText("Тест", "Test") : JText("Практическая работа", "Practical assignment");
    };
    const exact = n => Number(n.toPrecision(14)).toString().replace(".", ",");
    const scope = [group.name, filter.subject || JText("все предметы", "all subjects"), filter.semester || JText("все семестры", "all semesters")].join(" · ");
    const formula = r.count ? `${exact(r.sum)} ÷ ${r.count} ≈ ${fmtNum(student.avg)}` : JText("Нет оценок для среднего", "No grades available for the average");
    const rule = r.threshold > 0
      ? `${JText("Дробная часть от", "Fractional parts at or above")} ${fmtNum(r.threshold)} ${JText("включительно округляется вверх, меньшая — вниз. Оценка от 2 до 5.", "round up; smaller fractions round down. Grades range from 2 to 5.")}${student.avg === 0 ? JText(" При нулевом среднем оценка не выставляется.", " No grade is assigned for a zero average.") : ""}`
      : JText("В параметрах выгрузки отключена итоговая оценка.", "Final grade disabled in export settings.");
    const debts = r.na_debt ? JText("При долге вместо оценки ставится «н/а».", "Outstanding work changes the result to “н/а” (not assessed).") : JText("Долги не заменяют итог на «н/а».", "Outstanding work does not change the result to “н/а”.");
    const list = orderedTopics(group).map(t => `<tr><td>${esc(t.code)}
        <small>${esc([t.title && t.title !== t.code ? t.title : "", t.semester, t.subject].filter(Boolean).join(" · "))}</small></td>
        <td>${student.cells[t.code]?.grade != null ? exact(student.cells[t.code].grade) : "—"}</td>
        <td>${included.has(t.code) ? `1/${r.count}` : "—"}</td><td>${why(t)}</td></tr>`).join("");
    const extra = (group.calcs || []).map(c => `<li><b>${esc(c.name)}: ${calcCell(student.calc?.[c.name],c)}</b>
      <code>${esc(c.expr)}</code> · ${c.error ? esc(c.error) : c.digits < 0 ? JText("округление до оценки", "rounding to a grade") : `${JText("знаков после запятой:", "decimal places:")} ${c.digits}`}</li>`).join("");
    simpleModal(`${JText("Итог ·", "Result ·")} ${student.name}`, `<section class="ji-calc">
      <div class="muted small">${esc(scope)}</div>
      <h3>${formula} → ${esc(r.grade || "—")}</h3>
      <p>${JText("У всех учтённых оценок одинаковый вес. Среднее округляется до сотых.", "All included grades carry equal weight. The displayed average is rounded.")} ${rule}</p>
      <p>${JText("Долгов:", "Outstanding items:")} ${student.missing}. ${r.threshold ? debts : ""}</p>
      <div class="ji-scroll"><table class="tp-table"><thead><tr><th>${JText("Тема", "Topic")}</th><th>${JText("Оценка", "Grade")}</th><th>${JText("Вес", "Weight")}</th><th>${JText("Учёт", "Treatment")}</th></tr></thead>
        <tbody>${list}</tbody></table></div>
      ${extra ? `<h3>${JText("Отдельные расчётные столбцы", "Separate calculated columns")}</h3><ul>${extra}</ul>` : ""}
      <p class="small muted">${JText("Итог считается из среднего по выбранным темам, без пользовательских формул. Порог и учёт долгов берутся из параметров выгрузки журнала.", "The result uses the mean for the selected topics, excluding custom or calculated columns.")}${!filter.semester ? JText(" Для итога за один семестр выберите его в фильтре журнала.", " To view the result for one semester, select it in the gradebook filter.") : ""}</p>
    </section>`, {width:820});
  }
  /* @end */

  // Стандартные PDF-шрифты не кодируют кириллицу; как в редакторе PDF,
  // рисуем системным шрифтом в повышенном разрешении без сетевых шрифтов.
  async function renderPdf(recipient, overview=null) {
    if (!window.PDFLib) await new Promise((ok, fail) => {
      const script = document.createElement("script");
      script.src = "./vendor/pdf-lib.min.js";
      script.onload = ok;
      script.onerror = () => fail(Error(JText("Не загрузилась локальная библиотека PDF.", "The local PDF library could not be loaded.")));
      document.head.appendChild(script);
    });
    const doc = await PDFLib.PDFDocument.create();
    const canvas = document.createElement("canvas");
    const width = 595, height = 842, margin = 44, right = width - margin;
    canvas.width = width * 2;
    canvas.height = height * 2;
    const ctx = canvas.getContext("2d", {alpha:false});
    ctx.scale(2, 2);
    const ink = "#202020", face = '"Times New Roman", "Liberation Serif", serif';
    const draw = (text,x,y,size,color,weight,align="left") => {
      ctx.fillStyle = color;
      ctx.font = `${weight} ${size}px ${face}`;
      ctx.textAlign = align;
      ctx.fillText(text,x,y);
      ctx.textAlign = "left";
    };
    let y = 0, page = 0;
    function begin() {
      if (++page > 100) throw Error(JText("Больше 100 страниц в одном отзыве. Уменьшите выборку.", "Feedback would exceed 100 pages. Narrow the selection."));
      ctx.fillStyle = "white";
      ctx.fillRect(0,0,width,height);
      // Обычный документ преподавателя: один заголовок на первой странице,
      // без декоративной плашки; нумерация в нижнем колонтитуле.
      draw(String(page),width/2,height-22,10,ink,400,"center");
      y = margin + 14;
    }
    async function finish() {
      const image = await doc.embedPng(canvas.toDataURL("image/png"));
      doc.addPage([width,height]).drawImage(image, {x:0, y:0, width,height});
    }
    async function space(want) {
      if (y + want <= height - margin) return;
      if(overview?.singlePage) throw Error(JText("Сводка не помещается на одну страницу. Уточните выборку или выберите HTML.","The brief exceeds one page. Narrow the scope or choose HTML."));
      await finish();
      begin();
    }
    async function paragraph(value, size=11, color=ink, weight=400, align="left") {
      const lines = [];
      let line = "";
      ctx.font = `${weight} ${size}px ${face}`;
      const fits = s => ctx.measureText(s).width <= right - margin;
      for (const word of value.split(/\s+/).filter(Boolean)) {
        const next = line ? line + " " + word : word;
        if (fits(next)) { line = next; continue; }
        if (line) lines.push(line);
        line = "";
        for (const c of word) {
          if (line && !fits(line+c)) { lines.push(line); line = ""; }
          line += c;
        }
      }
      if (line) lines.push(line);
      for (const text of lines) {
        await space(size * 0.4);
        draw(text, align==="center" ? width/2 : margin, y, size, color, weight, align);
        y += size * 1.48;
      }
    }
    // Отчёт строится из чисел и строк подтверждённого предпросмотра, а не
    // из разделителей в именах студентов или названиях заданий.
    async function reportOverview(r) {
      const area=right-margin, bottom=height-margin, muted="#515861", rule="#b7bcc0", tone="#506372";
      const nonzero=v=>Number.isFinite(v)&&v>0;
      const number=(v,d=0)=>v==null?"—":Number(v).toLocaleString(PVI18n.locale(),{maximumFractionDigits:d});
      const percent=(n,d)=>nonzero(d)?number(100*n/d,1)+"%":"—";
      const portion=(n,d)=>number(n)+"/"+number(d)+" ("+percent(n,d)+")";
      const f=(t,x,base,sz=10,bold=false,col=ink,align="left")=>draw(String(t),x,base,sz,col,bold?700:400,align);
      const line=(x1,y1,x2,y2,c=rule,w=.42)=>{ctx.beginPath();ctx.strokeStyle=c;ctx.lineWidth=w;ctx.moveTo(x1,y1);ctx.lineTo(x2,y2);ctx.stroke();};
      const fill=(x,top,w,h,c)=>{ctx.fillStyle=c;ctx.fillRect(x,top,w,h);};
      const wrap=(v,w,sz=10,bold=false)=>{
        ctx.font=`${bold?700:400} ${sz}px ${face}`;
        const out=[];let current="";
        for(const word of String(v??"—").split(/\s+/).filter(Boolean)) {
          const joined=current ? current+" "+word:word;
          if(ctx.measureText(joined).width<=w){current=joined;continue;}
          if(current){out.push(current);current="";}
          if(ctx.measureText(word).width<=w){current=word;continue;}
          for(const c of word){if(current&&ctx.measureText(current+c).width>w){out.push(current);current="";}current+=c;}
        }
        if(current)out.push(current);return out.length?out:[""];
      };
      async function block(text,sz=10,bold=false,col=ink,after=5,align="left"){
        const leading=sz*1.25;
        for(const l of wrap(text,area,sz,bold)){
          await space(leading);f(l,align==="center"?width/2:margin,y+sz,sz,bold,col,align);y+=leading;
        }
        y+=after;
      }
      async function section(title,needed=42){await space(needed+22);y+=5;f(title,margin,y+12,13,true);y+=22;}
      async function table(headers,proportions,rows,aligns=[]){
        const ws=proportions.map(v=>v*area),sz=10,leading=12.4,pad=4;
        const cells=(row,head)=>row.map((v,i)=>wrap(v,ws[i]-pad*2,sz,head));
        const header=cells(headers,true),headerLines=Math.max(...header.map(c=>c.length));
        function paint(lines,start,count,isHead){
          const h=pad*2+count*leading;let x=margin;
          if(isHead)fill(margin,y,area,h,"#e9ebed");
          for(let i=0;i<ws.length;i++){
            const align=aligns[i]||"left",tx=align==="right"?x+ws[i]-pad:align==="center"?x+ws[i]/2:x+pad;
            for(let j=0;j<count;j++){const v=lines[i][start+j];if(v!==undefined)f(v,tx,y+pad+sz+j*leading,sz,isHead,ink,align);}
            x+=ws[i];
          }
          y+=h;line(margin,y,right,y,isHead?"#858e94":"#d6dadc",isHead ? .65 : .35);
        }
        const headerHeight=2*pad+headerLines*leading;
        await space(headerHeight+2*pad+leading);paint(header,0,headerLines,true);
        const next=async()=>{await space(bottom-y+1);paint(header,0,headerLines,true);};
        for(const row of rows){
          const content=cells(row,false),count=Math.max(...content.map(c=>c.length));
          // Обычную строку переносим целиком; очень длинная может продолжиться
          // после повторённой шапки. Имена, названия и замечания не обрезаются.
          if(count*leading+2*pad>bottom-y && count*leading+2*pad<=bottom-(margin+14)-headerHeight)await next();
          for(let n=0;n<count;){
            let take=Math.min(count-n,Math.floor((bottom-y-2*pad)/leading));
            if(take<1){await next();take=Math.min(count-n,Math.floor((bottom-y-2*pad)/leading));}
            paint(content,n,take,false);n+=take;
          }
        }
        y+=7;
      }
      y=margin;
      await block(r.heading,18,true,ink,3,"center");
      if(r.scopeCaption)await block(r.scopeCaption,11,false,muted,11,"center");
      const s=r.stats,metrics=[
        [JText("Студентов","Students"),number(s.students)],
        [JText("Студент × задание","Student × assignment"),number(s.records)],
        [JText("Выставлено оценок","Graded records"),portion(s.graded,s.records)],
        [JText("Средний балл","Mean grade"),number(s.mean,2)],
        ...(r.journal?[[JText("Долги по журналу","Outstanding records"),portion(s.debts,s.records)]]:[]),
        [JText("Есть данные анализа","Records with analysis"),portion(s.observed,s.records)]
      ];
      const leftW=242,gap=24,chartX=margin+leftW+gap,chartW=area-leftW-gap,rowH=17;
      await space(20+metrics.length*rowH+30);const top=y;
      f(JText("Показатели группы","Group summary"),margin,top+12,13,true);
      f(JText("Распределение оценок","Grade distribution"),chartX,top+12,13,true);
      const mt=top+22;line(margin,mt,margin+leftW,mt,"#879096",.65);
      metrics.forEach(([label,value],i)=>{const ty=mt+i*rowH;f(label,margin+2,ty+12,10);f(value,margin+leftW-2,ty+12,10,true,ink,"right");line(margin,ty+rowH,margin+leftW,ty+rowH,"#d1d5d7");});
      const labels=["2–<3","3–<4","4–<5","5"];
      const plotX=chartX+4,slot=(chartW-8)/4,plotTop=mt+13,base=mt+metrics.length*rowH-18,plotH=base-plotTop;
      if(nonzero(s.graded)) {
        const maximum=Math.max(1,...s.dist);
        for(let i=0;i<4;i++){
          const n=s.dist[i],h=n/maximum*plotH,cx=plotX+(i+.5)*slot;
          if(h>0)fill(cx-slot*.23,base-h,slot*.46,h,tone);
          f(String(n),cx,base-h-3,10,true,ink,"center");
          f(labels[i],cx,base+11,9,false,ink,"center");
        }
        line(plotX,base,chartX+chartW-4,base,"#889197",.65);
      }else f(JText("Оценки ещё не выставлены","No grades recorded"),chartX+chartW/2,(plotTop+base)/2,11,false,muted,"center");
      y=mt+metrics.length*rowH+5;
      if(nonzero(s.graded)){
        const counts=s.dist.map((v,i)=>labels[i]+": "+portion(v,s.graded));
        await block(JText("Доля оценок по интервалам: ","Share by grade band: ")+counts.join("; ")+".",9,false,muted,3);
      }
      await block(JText("Одна запись — один студент и одно задание. Пропущенные оценки не учитываются в среднем.","One record is one student and one assignment. Missing grades do not enter the mean."),9,false,muted,3);
      if(s.legacy)await block(JText("Архивных записей с неполными данными анализа: ","Legacy records with partial analysis: ")+number(s.legacy)+".",9,false,muted,3);
      if(r.signals){
        await section(JText("Результаты анализа","Analysis results"),45);
        if(r.frequency.length){
          await table([JText("Категория","Category"),JText("Записи с анализом","Analyzed records"),JText("Студенты с анализом","Analyzed students")],[.45,.27,.28],
            r.frequency.map(a=>[a.label,portion(a.count,s.observed),portion(a.students,s.observed_students)]),["left","right","right"]);
        }else await block(JText("Нет сохранённых сигналов. Это не означает, что все работы безошибочны.","There are no stored signals. This does not mean all work is error-free."),10);
        if(r.frequency.length)await block(JText("В одной работе может быть несколько категорий. Сигнал не доказывает ошибку или уровень освоения.","Categories can overlap. A signal does not prove an error or mastery."),9,false,muted,3);
        if(r.limited)await block(JText("Показаны самые частые категории: ","Most frequent categories shown: ")+r.frequency.length+".",9,false,muted,3);
        if(r.suggestions.length){
          await section(JText("Для следующего занятия","For the next lesson"),25);
          for(const note of r.suggestions)await block(note,10,false,ink,3);
        }
      }
      if(r.records.length){
        await section(JText("Результаты по работам","Assignment records"));
        await table(r.columns,r.signals?[.22,.29,.09,.16,.24]:[.25,.42,.12,.21],r.records,["left","left","center","left","left"]);
      }
    }
    begin();
    if(overview){
      await reportOverview(overview);
      await finish();
      return doc.saveAsBase64();
    }
    await paragraph(JText("Отзыв по работам", "Assignment feedback"),15,ink,700,"center");
    y+=4;
    await paragraph(recipient.name,13,ink,700);
    if (recipient.group) await paragraph(JText("Группа: ", "Group: ") + recipient.group,11);
    for (const [i,work] of recipient.works.entries()) {
      y += 14;
      await space(70);
      await paragraph(`${i+1}. ${work.title}${work.semester ? " · "+work.semester : ""}`,14,ink,700);
      await paragraph(`${JText("Оценка:", "Grade:")} ${work.grade}`,12,ink,700);
      y += 4;
      for (const fix of work.fixes) {
        await paragraph("•  "+fix);
        y += 5;
      }
    }
    await finish();
    return doc.saveAsBase64();
  }

  /* @edition checking */
  async function feedback(rows) {
    if (window.BlindReview?.active()) return toast(JText("Сначала верните ФИО в ведомости.", "Show student names in the review list first."), "err");
    const selected = rows.filter(r => S.sel.has(r.id));
    const scoped = S.sel.size ? selected : rows;
    const ids = scoped.filter(r => r.grade != null).map(r => r.id);
    if (!ids.length) return toast(JText("Среди видимых и выбранных работ нет оценённых. Уточните фильтр или снимите выделение.", "No graded submissions are visible and selected. Check the filter."), "err");
    const trigger = $("#fbPdf");
    if (!trigger || trigger.disabled) return;
    trigger.disabled = true;
    let recipients;
    try { ({recipients} = await api("feedback_packet", {ids})); }
    catch(e) { toast(String(e), "err"); return; }
    finally { trigger.disabled = false; }
    if (!trigger.isConnected || window.BlindReview?.active() || S.view !== "report") return;
    if (selected.length !== rows.filter(r => S.sel.has(r.id)).length || selected.some(r => !S.sel.has(r.id))) {
      return toast(JText("Выбор работ изменился. Откройте отзывы ещё раз.", "Submission selection changed. Open the feedback list again."), "err");
    }
    const workPreview = (w,i) => `<div class="ji-review"><small>${JText("Исходная работа:", "Source submission:")} ${esc(w.source)}</small><b>${i+1}. ${esc(w.title)} ${JText("· Оценка:", "· Grade:")} ${esc(w.grade)}</b>
      ${w.semester ? `<small>${esc(w.semester)}</small>` : ""}
      <ul>${w.fixes.map(f=>`<li>${esc(f)}</li>`).join("")}</ul></div>`;
    const md = simpleModal(JText("Персональные отзывы · PDF", "Individual feedback · PDF"), `
      <div class="ji-info">${selected.length ? JText("Отмеченные", "Selected") : JText("Все видимые", "All visible")} ${JText("оценённые работы:", "graded submissions:")} ${ids.length}.
        ${JText("Один файл на студента в группе. Только сохранение в папку, без рассылки.", "One file per student within each group. Files are saved locally, not sent.")}
        <p class="muted small">${JText("Раскройте строки и сверьте получателей, оценки и текст. Имена из файлов без подтверждения нужно отметить вручную. Для другой выборки вернитесь к фильтрам ведомости.", "Expand the rows to verify recipients, grades and feedback before saving.")}</p></div>
      <div class="ji-packets">${recipients.map((r,i)=>`<div class="ji-packet">
        <input type="checkbox" class="cbx" data-recipient="${i}" ${r.known ? "checked" : ""} aria-label="${JText("Сохранить для", "Save for")} ${esc(r.name)}">
        <details><summary><b>${esc(r.name)}</b> · ${esc(r.group || JText("Без группы", "No group"))} ${JText("· работ:", "· submissions:")} ${r.works.length}
          · ${r.works.length === 1 ? JText("оценка", "grade") : JText("оценки", "grades")}: ${r.works.map(w => esc(w.grade)).join("; ")}
          ${!r.known ? `<span class="chip warn">${JText("Сверьте автора", "Check author")}</span>` : ""}
          <small>${esc(r.file)}</small></summary>${r.works.map(workPreview).join("")}</details></div>`).join("")}</div>`, {
      width:780, foot:`<label class="idea ji-verify"><input type="checkbox" class="cbx" id="jiVerified">${JText("Получатели, оценки, имена файлов и отзывы проверены", "I checked the recipients, grades, filenames and feedback.")}</label>
        <div id="jiStatus" role="status" class="small"></div><button class="btn primary" id="jiSave" disabled>${JText("Сохранить PDF…", "Save PDFs…")}</button>`});
    const root = md.el, boxes = $$("[data-recipient]", root);
    const verify = $("#jiVerified",root), save = $("#jiSave",root), status = $("#jiStatus",root);
    const chosen = () => boxes.filter(box=>box.checked && !box.dataset.saved);
    const refresh = () => {
      const n = chosen().length;
      verify.disabled = !n;
      save.disabled = !verify.checked || !n;
      save.textContent = `${JText("Сохранить PDF (", "Save PDFs (")}${n})…`;
    };
    boxes.forEach(b => b.onchange = () => { verify.checked = false; refresh(); });
    verify.onchange = refresh;
    refresh();
    save.onclick = async () => {
      const list = chosen();
      if (!verify.checked || !list.length) return;
      const closed = () => !root.classList.contains("on") || !!window.BlindReview?.active();
      for (const el of [...boxes, verify, save]) el.disabled = true;
      let saved = 0, dir = "";
      try {
        [dir] = await pickFiles({directory:true, multiple:false, title:JText("Локальная папка для персональных PDF", "Local folder for individual PDFs")});
        if (!dir || closed()) return;
        for (const b of list) {
          if (closed()) break;
          const person = recipients[+b.dataset.recipient];
          status.textContent = `${saved+1} ${JText("из", "of")} ${list.length}: ${person.name}`;
          const pdf = await renderPdf(person);
          if (closed()) break;
          await api("feedback_pdf", {ids, token:person.token, verified:true, dir, pdf});
          b.dataset.saved = "1";
          b.checked = false;
          b.closest(".ji-packet").querySelector("summary").append(JText(" ✓ Сохранено", " ✓ Saved"));
          saved++;
        }
        const msg = `${JText("Сохранено PDF:", "PDFs saved:")} ${saved} ${JText("из", "of")} ${list.length} · ${dir}`;
        status.textContent = msg;
        if (saved && !closed()) showSavedResult(JText("Персональные отзывы PDF", "Individual PDF feedback"), dir, msg, {folder:true, warning:saved !== list.length});
      } catch(e) {
        status.textContent = `${JText("Сохранено:", "Saved:")} ${saved} ${JText("из", "of")} ${list.length}. ${e.message || e}`;
        if (saved && !closed()) showSavedResult(JText("Персональные отзывы PDF", "Individual PDF feedback"), dir, status.textContent, {folder:true, warning:true});
        else toast(status.textContent,"err");
      } finally {
        boxes.forEach(b=>b.disabled=!!b.dataset.saved);
        verify.checked=false;
        refresh();
      }
    };
  }
  /* @end */
  return {matrix, options, renderPdf,
    /* @edition journal */
    rememberExport, refreshGrade, gradeButton, calculation, studentProfile,
    /* @end */
    /* @edition checking */
    feedback,
    /* @end */
  };
})();
