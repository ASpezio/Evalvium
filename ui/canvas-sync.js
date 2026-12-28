"use strict";
// Canvas URLs and tokens are session-only. No LMS contact takes place until a teacher clicks.
const CanvasSync=(()=>{
  const t=(ru,en)=>PVI18n.t(ru,en);
  function errorText(error){
    const raw=String(error).replace(/^Error: /,"");
    const descriptions=[
      [/HTTP (401|403)/, "Canvas не разрешил действие. Проверьте срок действия и права токена; не присылайте его в поддержку.", "Canvas denied this operation. Check token expiry and permissions; do not share the token with support."],
      [/HTTP 429/, "Canvas временно ограничил запросы. Подождите и обновите список; не повторяйте отправку оценки вслепую.", "Canvas is rate-limiting requests. Wait and refresh; verify before retrying a grade."],
      [/HTTP 404/, "Canvas не нашёл курс, задание или работу. Обновите список.", "Canvas could not find this course, assignment or submission. Refresh the list."],
      [/network request failed/, "Не удалось связаться с Canvas. Проверьте адрес и подключение.", "Could not reach Canvas. Check the origin and network connection."],
      [/HTTPS origin|access token|HTTPS-адрес/, "Укажите адрес вида https://canvas.example.edu без пути и действующий токен.", "Enter just the HTTPS Canvas origin and a valid access token."],
      [/preview expired|submission identity|Ambiguous/, "Получатель или оценка изменились либо не определены однозначно. Обновите список и подтвердите заново.", "The recipient or grade changed or could not be identified unambiguously. Refresh and review again."],
      [/point-graded|outside the Canvas/, "Выберите индивидуальное задание с числовой шкалой и балл в пределах максимума.", "Choose an individual points assignment and enter a grade within its scale."],
      [/file host|cross-site|redirect|HTTP 30[12378]/, "Canvas перенаправляет файл на другой узел. Токен туда не отправлен. Используйте архив LMS.", "Canvas redirects this file to another host. No token was forwarded; use an LMS archive instead."],
      [/exceeds|limit|At most/, "Достигнут лимит объёма или числа элементов. Уменьшите объём импорта.", "The size or item limit was reached. Use a smaller import."],
      [/no supported|format not supported/, "Поддерживаемого текста или вложений нет. Работа не добавлена.", "No supported submitted text or attachments. Nothing was imported."],
      [/Unconfirmed Canvas result|did not confirm/, "Canvas не подтвердил результат. Сначала сверьте оценку в LMS, затем решайте, нужна ли повторная отправка.", "Canvas did not confirm the result. Inspect the grade in Canvas before retrying."]
    ];const item=descriptions.find(x=>x[0].test(raw));return item?t(item[1],item[2]):raw;
  }
  function add(after){
    if(!after || !AppModules.full())return;
    const b=document.createElement("button");b.type="button";b.className="btn";b.textContent=t("Canvas: работы и оценки…","Canvas: submissions and grades…");b.onclick=open;after.after(b);
  }
  function open(){
    if(window.BlindReview?.active()){toast(t("Перед работой с именами Canvas выйдите из слепого режима.","Leave blind review before matching Canvas recipients."),"err");return;}
    const m=simpleModal("Canvas LMS",`
    <p>${t("Ключ используется только в этом окне. Отправки без подтверждения нет.","The token is used only in this window. Nothing is posted without confirmation.")}</p>
    <label class="field">${t("Адрес Canvas","Canvas origin")}<input class="input" type="url" data-site placeholder="https://canvas.example.edu" autocomplete="off"></label>
    <label class="field">${t("Токен доступа","Access token")}<input class="input" type="password" data-token autocomplete="off"></label>
    <button class="btn" data-connect>${t("Загрузить курсы","Load courses")}</button>
    <label class="field">${t("Курс","Course")}<select class="select input" data-course></select></label>
    <label class="field">${t("Задание Canvas","Canvas assignment")}<select class="select input" data-assignment></select></label>
    <label class="field">${t("Получатель Canvas (ФИО и ID)","Canvas recipient (name and ID)")}<select class="select input" data-user></select></label>
    <hr><label class="field">${t("Локальная группа","Local group")}<input class="input" data-group list="canvas-local-groups"><datalist id="canvas-local-groups">${groupsList().map(g=>'<option value="'+esc(g.name)+'">').join("")}</datalist></label>
    <label class="field">${t("Семестр","Semester")}<select class="select input" data-sem>${termOptions(S.workSemester)}</select></label>
    <label class="field">${t("Локальное задание","Local assignment")}<select class="select input" data-code>${assignmentOptions()}</select></label>
    <button class="btn" data-import>${t("Импортировать работу получателя","Import recipient’s submission")}</button>
    <hr><button class="btn" data-journal>${t("Выбрать оценку и отзыв из журнала","Choose a saved grade and comment")}</button>
    <select class="select input" data-local aria-label="${t("Запись журнала","Gradebook record")}"></select>
    <label class="field">${t("Балл на шкале Canvas (проверьте максимум)","Points on the Canvas scale (check maximum)")}<input type="number" step="any" min="0" class="input" data-points></label>
    <label class="field">${t("Комментарий для студента","Feedback for the student")}<textarea maxlength="5000" class="input" data-comment></textarea></label>
    <button class="btn" data-preview>${t("Предпросмотр отправки","Preview changes")}</button><p role="status" aria-live="polite" data-status></p>`,{width:640,foot:`<button class="btn primary" data-done>${t("Закрыть","Close")}</button>`});
    const el=m.el,q=k=>el.querySelector('[data-'+k+']'),v=k=>q(k).value,status=x=>{if(el.isConnected)q('status').textContent=x;};
    let busy=false,locals=[],submissionRows=[],assignments=[];
    const setOpts=(k,rows,fn)=>{const a=q(k);a.replaceChildren(new Option(t("Выберите…","Choose…"),""));for(const row of rows){const pair=fn(row);a.add(new Option(pair[1],String(pair[0])));}};
    const params=()=>({site:v('site').trim(),token:v('token'),course:v('course'),assignment:v('assignment'),user:v('user')});
    function task(fn){return async()=>{if(busy)return;busy=true;const elems=[...el.querySelectorAll("input,textarea,select,button")].filter(b=>b!==q('done') && !b.hasAttribute("data-close"));
      elems.forEach(b=>b.disabled=true);status(t("Загрузка…","Loading…"));try{await fn();}catch(e){status(errorText(e));}finally{busy=false;if(el.isConnected)elems.forEach(b=>b.disabled=false);}};}
    q('done').onclick=()=>{q('token').value="";m.close();};
    function clear(k){for(const x of k)setOpts(x,[],()=>[]);}
    function reset(){clear(['course','assignment','user']);assignments=[];submissionRows=[];}
    q('site').oninput=q('token').oninput=reset;
    q('connect').onclick=task(async()=>{reset();const rows=await api("canvas_courses",params());setOpts('course',rows,r=>[r.id,r.name||r.course_code||r.id]);status(t("Курсов: ","Courses: ")+rows.length);});
    q('course').onchange=task(async()=>{clear(['assignment','user']);if(!v('course'))return;assignments=await api("canvas_assignments",params());setOpts('assignment',assignments,r=>[r.id,r.name+' (#'+r.id+')']);status(t("Заданий: ","Assignments: ")+assignments.length);});
    q('assignment').onchange=task(async()=>{clear(['user']);if(!v('assignment'))return;submissionRows=await api("canvas_submissions",params());setOpts('user',submissionRows,r=>[r.user_id,r.name+' (#'+r.user_id+')']);const a=assignments.find(x=>String(x.id)===v('assignment'));status(t("Получателей: ","Recipients: ")+submissionRows.length+' · '+t("Максимум баллов: ","Maximum points: ")+(a?.points_possible??'–'));});
    q('sem').onchange=()=>{q('code').innerHTML=assignmentOptions(v('sem'),"");};
    q('group').oninput=()=>{locals=[];clear(['local']);};
    q('journal').onclick=task(async()=>{if(!v('group').trim())throw Error(t("Укажите группу","Choose a group"));locals=await api("canvas_local_rows",{group:v('group').trim()});setOpts('local',locals,(r)=>[locals.indexOf(r),r.student+' · '+r.code+' · '+r.grade]);status(t("Локальные записи не отправлены в Canvas.","These local records were not sent to Canvas."));});
    q('local').onchange=()=>{const r=v('local')!==""?locals[Number(v('local'))]:null;q('points').value=r?.grade??"";q('comment').value=r?.comment??"";};
    q('import').onclick=task(async()=>{const payload={...params(),group:v('group').trim(),semester:v('sem'),...workAssignment(v('code')),confirmed:true};
      if(!payload.user||!payload.group)throw Error(t("Выберите работу и группу","Choose a submission and local group"));
      if(!await askConfirm(t("Скопировать эту работу в локальную группу «","Copy this submission into local group “")+payload.group+'”?') || !el.isConnected){status(t("Отменено","Cancelled"));return;}
      S.state=await api("canvas_import",payload);updateRail();status(t("Работа импортирована. Проверка не запущена.","Submission imported. Grading was not started."));});
    q('preview').onclick=task(async()=>{if(!v('user')||v('points').trim()==="")throw Error(t("Выберите получателя и укажите балл.","Choose a recipient and enter a grade."));
      const payload={...params(),points:Number(v('points')),comment:v('comment')};const prev=await api("canvas_preview",payload);
      const local=v('local')!==''?locals[Number(v('local'))]:null;
      const preview=[v('site'),prev.assignment_name+' (#'+prev.assignment+')',t("Получатель: ","Recipient: ")+prev.name+' (#'+prev.user+')',local?t("Выбранная строка журнала: ","Chosen local grade: ")+local.student+' · '+local.code:'',t("Балл: ","Points: ")+(prev.old??'—')+' → '+prev.new+' / '+prev.max,t("Комментарий: ","Comment: ")+(prev.comment||'—')].filter(Boolean).join('\n');
      status(preview);
      if(!el.isConnected||!await askConfirm(preview+'\n\n'+t("Отправить именно этому студенту?","Send to this student?"),{ok:t("Отправить в Canvas","Send to Canvas")}) || !el.isConnected){status(t("Отменено; ничего не отправлено.","Cancelled; nothing was posted."));return;}
      const result=await api("canvas_apply",{...payload,ticket:prev.ticket,confirmed:true});
      status(result.comment_confirmed===false?t("Балл подтверждён, но новый комментарий не удалось сверить. Проверьте его в Canvas перед повторной отправкой.","Grade confirmed; the new comment could not be verified. Check it in Canvas before retrying."):result.comment_confirmed===true?t("Canvas подтвердил балл и новый комментарий.","Canvas confirmed the grade and new comment."):t("Canvas подтвердил балл.","Canvas confirmed the grade."));});
    reset();clear(['local']);
  }
  return {add};
})();
