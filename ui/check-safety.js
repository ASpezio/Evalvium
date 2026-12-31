"use strict";

// Маршрут рассчитывает ядро по тем же настройкам, что реально применятся
// при запуске. Чтение плана не обращается к модели или к ссылкам работы.
const CheckSafety = (() => {
  let nextLocal=null;
  const request = (action, params) => api("check_privacy", { ...params, action });
  const imageLabel = p => !p.images ? uiTextCheckSafety("Без отправки изображений", "No images will be sent")
    : !p.image_access ? uiTextCheckSafety("Исходные изображения не отправятся", "Original images will not be sent")
    : p.routes[0].masked ? uiTextCheckSafety("Разрешены изображения без маскировки", "Unmasked images allowed") : uiTextCheckSafety("Изображения для основной модели", "Images for the primary model");
  function title(p) {
    if (p.routes.some(r => r.cloud_hint)) return uiTextCheckSafety("Модель с пометкой cloud", "Model marked as cloud");
    if (p.routes.some(r => r.place === "external")) {
      return p.routes.some(r => r.place !== "external") ? uiTextCheckSafety("Локально и в облаке", "Local and cloud") : uiTextCheckSafety("Облако или внешний сервер", "Cloud or external server");
    }
    if (p.off_device) return uiTextCheckSafety("Локальная сеть", "Local network");
    return uiTextCheckSafety("На этом компьютере", "On this computer");
  }
  function hint(p) {
    // Это действующий план ядра, а не значения скрытых элементов формы.
    const models=p.routes.map(r=>r.model).join(" → ");
    const chain=p.routes.length>1 ? uiTextCheckSafety("Моделей по плану: ","Models in plan: ")+p.routes.length+" ("+models+")" : models;
    const external=p.routes.some(r=>r.place==="external"||r.cloud_hint);
    return [title(p), chain, p.economy && uiTextCheckSafety("черновая и итоговая модели","draft and final models"),
      p.ab && uiTextCheckSafety("сравнение A/B","A/B comparison"),
      !p.economy&&!p.ab&&p.routes.length>1&&p.only_disputed && uiTextCheckSafety("повторная проверка только спорных работ","second review for disputed work only"),
      p.agent && uiTextCheckSafety("агентный режим: возможны дополнительные запросы","agent mode: may make additional requests"),
      external && uiTextCheckSafety("провайдер может брать плату за запросы","provider charges may apply"), p.files.length + uiTextCheckSafety(" раб.", " subm."), p.masked ? (p.routes.every(r => r.masked) ? uiTextCheckSafety("маскировка текста", "text masking") : uiTextCheckSafety("маскировка только для части моделей", "text masked for some models only")) : uiTextCheckSafety("текст без маскировки", "unmasked text"),
      p.images && imageLabel(p), p.links && uiTextCheckSafety("открытие ссылок", "opening links"), p.plugin && uiTextCheckSafety("MCP-плагин", "MCP plugin")].filter(Boolean).join(" · ");
  }
  function routeLabel(p,r,i) {
    const role = p.economy ? (i===0?uiTextCheckSafety("Черновая", "Draft"):uiTextCheckSafety("Итоговая", "Final")) : p.ab ? (i===0?"A":"B") : i === 0 ? uiTextCheckSafety("Основная", "Primary") : uiTextCheckSafety("Перепроверка", "Second review") + (p.only_disputed ? uiTextCheckSafety(" только спорных", " disputed only") : "");
    const where = { device: uiTextCheckSafety("этот компьютер", "this computer"), lan: uiTextCheckSafety("локальная сеть", "local network"), external: uiTextCheckSafety("внешний сервер", "external server") }[r.place];
    return '<li><b>' + role + ' · ' + esc(r.model) + '</b><div>' + esc(r.address) + ' (' + where + ') · ' +
      (r.masked ? uiTextCheckSafety('текст с маскировкой', "masked text") : uiTextCheckSafety('текст как есть', "text as is")) +
      ((p.economy ? i===1:i===0) && p.images ? ' · ' + imageLabel(p) : uiTextCheckSafety(' · только текст', " · text only")) +
      (r.cloud_hint ? `<br>${uiTextCheckSafety("Модель может передавать данные дальше в облако.", "The model may forward data to the cloud.")}` : '') + '</div></li>';
  }
  function fileLabel(p, f) {
    const alias = window.BlindReview?.label(f.id) || "";
    const blind = !!window.BlindReview?.active();
    const names = blind ? (alias || uiTextCheckSafety("Работа без имени", "Unnamed submission")) + " · " +
      f.names.map(n => (/\.[a-z\d]{1,6}$/i.exec(n)?.[0] || uiTextCheckSafety("файл", "file"))).join(", ") : f.names.join(" + ");
    const extra = [f.free ? uiTextCheckSafety("Без задания", "No assignment") : uiTextCheckSafety("С заданием", "With assignment"), f.pages && uiTextCheckSafety("изображений: ", "images: ") + f.pages,
      f.links && uiTextCheckSafety("ссылок: ", "links: ") + f.links, f.plugin && uiTextCheckSafety("возможен MCP", "MCP possible")].filter(Boolean);
    const masked = !blind && f.masked_names && (f.masked_names.join(" + ") + (f.masked_group ? " · " + f.masked_group : ""));
    return '<li><b>' + esc(names) + '</b><div>' + extra.join(" · ") +
      (masked ? `<br>${uiTextCheckSafety("После маскировки:", "After masking:")} ` + esc(masked) : '') + '</div></li>';
  }
  function budgetFields(p,confirm){
    if(!confirm||!["start_check","resume_check"].includes(p.action))return "";
    const T=uiTextCheckSafety, m=p.action==="resume_check"?S.state?.checkpoint?.meter||{}:{};
    const control=(key,label,value,step,max)=>'<label class="field">'+label+'<input class="input" type="number" min="0" step="'+step+'" max="'+max+'" data-meter="'+key+'" value="'+esc(String(value))+'"></label>';
    return '<details><summary>'+T("Смета и история запросов","Cost estimate and request history")+'</summary><p>'+T("Работ: ","Submissions: ")+p.files.length+T(". Базовый сценарий: по одному запросу на работу и модель; кэш, инструменты и повторы меняют итог. Лимиты касаются только внешних запросов моделей очереди.",". Baseline: one request per submission and model; caching, tools and retries change the total. Limits cover external queue model requests only.")+'</p>'+
      control("calls",T("Предельное число внешних запросов (0 — без ограничения)","Maximum external requests (0 = unlimited)"),m.limit_calls||0,1,1000000)+
      control("cap",T("Бюджет на очередь в вашей валюте (0 — не задан)","Queue budget in your currency (0 = unset)"),(m.cap_micros||0)/1e6,0.000001,1000000)+
      control("reserve",T("Верхняя цена одного запроса по вашему тарифу, в той же валюте","Maximum price per request under your tariff, same currency"),(m.reserve_micros||0)/1e6,0.000001,1000000)+
      control("rate_in",T("Справочный единый тариф: 1 млн входных токенов","Reference flat rate: per 1M input tokens"),(m.input_rate_micros||0)/1e6,0.000001,1000000)+
      control("rate_out",T("За 1 млн выходных токенов; оставьте оба тарифа 0, если они неизвестны или различаются между моделями","Per 1M output tokens; leave both at 0 if rates differ between models or are unknown"),(m.output_rate_micros||0)/1e6,0.000001,1000000)+
      '<p class="small muted">'+T("Полный резерв расходуется до каждой попытки, даже если ответ потерялся. Это не счёт провайдера. Если верхняя цена неизвестна, ограничьте число запросов.","The full allowance is reserved before every attempt, even if a response is lost. This is not a provider invoice. If the maximum price is unknown, cap the request count.")+'</p><p data-budget-est role="status"></p>'+
      '<label><input type="checkbox" data-meter="fragments" '+(m.fragments?'checked':'')+'>'+T("Сохранять локально отрывки отправленного текста (могут содержать данные студента)","Store excerpts of transmitted text locally (may include student data)")+'</label></details>';
  }
  function explain(p, confirm) {
    const blind = window.BlindReview?.active();
    const foot = '<button type="button" class="btn ghost lock-ok" data-safety-cancel>' + (confirm ? uiTextCheckSafety("Отмена", "Cancel") : uiTextCheckSafety("Закрыть", "Close")) +
      '</button>' + (confirm ? '<button type="button" class="btn primary lock-ok" data-safety-go>' +
      (confirm==="setup"?uiTextCheckSafety("Применить к запуску","Apply to this run"):p.action === "enqueue" ? uiTextCheckSafety("Добавить в очередь", "Add to queue") : p.action === "resume_check" ? uiTextCheckSafety("Продолжить проверку", "Continue grading") :
      p.action === "trial_start" ? uiTextCheckSafety("Начать пробный прогон", "Start trial run") : uiTextCheckSafety("Начать проверку", "Start grading")) + '</button>' : '');
    const lines = [
      uiTextCheckSafety("Приложение читает файлы локально. Модели могут получить извлечённый текст, таблицы и формулы, имена файлов, группу, вариант, результаты автопроверок и критерии. Документы целиком как вложения не передаются.", "The app reads files locally. Models may receive extracted text, tables and formulas, file names, group, variant, automated check results and grading criteria. Entire documents are not sent as attachments."),
      p.files.some(f => !f.free) && uiTextCheckSafety("Для работ с заданием передаются также условие, эталон, ловушки и примеры правок, если они есть.", "For submissions with an assignment, the prompt, reference answer, traps and editing examples, if present, are also sent."),
      p.files.some(f => f.free) && uiTextCheckSafety("В свободной проверке вместо эталона и ловушек передаётся пожелание преподавателя, если указано.", "Free grading sends the instructor’s optional notes instead of the reference answer and traps."),
      p.masked && uiTextCheckSafety("На маршрутах с маскировкой найденные ФИО, телефоны и почта заменяются метками. Маскировка не гарантирует удаление всех личных данных. Имена файлов и группа тоже могут содержать личные данные.", "When masking is enabled, detected names, phone numbers and emails are replaced with placeholders. Masking does not guarantee removal of all personal information. File and group names may also contain personal information."),
      blind && uiTextCheckSafety("Режим без имён скрывает имена только в интерфейсе. На передачу данных влияют настройки каждой модели.", "Anonymous mode hides names on screen only. Each model’s settings determine what is sent."),
      p.images && uiTextCheckSafety("Фото и сканы может получить только основная модель. Текст из распознавания, в том числе из кэша, может попасть и к проверяющим.", "Only the primary model can receive photos and scans. Reviewers may receive recognized text, including cached text.") +
        (p.image_access ? uiTextCheckSafety(" Изображения не обезличиваются.", " Images are not anonymized.") : uiTextCheckSafety(" Новые изображения без разрешения не отправятся.", " New images will not be sent without permission.")),
      p.links && uiTextCheckSafety("Приложение может обращаться к сайтам по ссылкам из работ, включая найденные при распознавании. Сайт видит исходный адрес без маскировки. Содержимое ссылок может попасть в запрос модели.", "The app may visit links in submissions, including links found by OCR. Sites see the original, unmasked URL. Linked content may be included in the model request."),
      p.plugin && uiTextCheckSafety("Предметная проверка может передать текст или схему базы и эталон локальному MCP-плагину без маскировки. Дальнейшие обращения плагина приложение не контролирует.", "A subject check may send unmasked text or a database schema and reference answer to a local MCP plugin. The app does not control any subsequent requests by the plugin."),
      p.agent && uiTextCheckSafety("Если инструменты недоступны, прямой запрос пойдёт к той же модели. Автоматического перехода на другую модель нет.", "If tools are unavailable, a direct request goes to the same model. The app will not switch models automatically."),
      p.ignored && (uiTextCheckSafety("Не участвуют повторяющиеся или ненастроенные проверяющие: ", "Duplicate or unconfigured reviewers are excluded: ") + p.ignored + "."),
      uiTextCheckSafety("Указаны возможные адресаты. Если подходит сохранённый результат, запрос не нужен. Серверы могут пересылать запросы дальше.", "Potential recipients are listed. No request is needed if a saved result is suitable. Servers may forward requests.")
    ].filter(Boolean);
    const body = '<div class="safety-details"><b>' + esc(hint(p)) + '</b><ul>' +
      p.routes.map((r,i) => routeLabel(p,r,i)).join("") + '</ul>' +
      (p.course_materials ? '<p>'+uiTextCheckSafety("В запрос включаются выбранные отрывки учебных материалов. Только локальные модели; оценка требует ручной проверки.", "Selected course excerpts are included. Local models only; the grade requires manual review.")+'</p>' : "") +
      (p.economy ? '<p>'+uiTextCheckSafety("Черновая модель только предлагает возможные недочёты; итог даёт основная.", "The draft model only suggests possible gaps; the final model provides the grade.")+'</p>' : "") +
      lines.map(line => "<p>" + esc(line) + "</p>").join("") + budgetFields(p,confirm) +
      `<h3>${uiTextCheckSafety("Состав проверки", "Grading request")}</h3><ol>` + p.files.map(f => fileLabel(p,f)).join("") + '</ol></div>';
    return new Promise(resolve => {
      const md = simpleModal(uiTextCheckSafety("Конфиденциальность перед проверкой", "Privacy before grading"),body,{ width:760, foot });
      let closed = false;
      const close = answer => {
        if (closed) return;
        closed = true;
        document.removeEventListener("keydown", cancel, true);
        md.close();
        resolve(answer);
      };
      const cancel = e => { if (e.key === "Escape") close(false); };
      document.addEventListener("keydown", cancel, true);
      md.el.onclick = e => { if (e.target === md.el) close(false); };
      $("[data-close]",md.el).onclick = () => close(false);
      const back = $("[data-safety-cancel]",md.el);
      back.onclick = () => close(false);
      back.focus();
      const yes = $("[data-safety-go]",md.el);
      if (yes) {
        const get=k=>md.el.querySelector('[data-meter="'+k+'"]');
        const read=()=>({limit_calls:Number(get("calls").value),cap_micros:Math.round(Number(get("cap").value)*1e6),reserve_micros:Math.round(Number(get("reserve").value)*1e6),fragments:get("fragments").checked,...((+get("rate_in").value||+get("rate_out").value)?{input_rate_micros:Math.round(+get("rate_in").value*1e6),output_rate_micros:Math.round(+get("rate_out").value*1e6)}:{})});
        if(get("calls")){
          const routeCount=p.routes.filter(r=>r.place==="external"||r.cloud_hint||r.masked).length;
          const render=()=>{const v=read(),n=p.files.length*routeCount;
            const valid=["calls","cap","reserve","rate_in","rate_out"].every(k=>get(k).checkValidity())&&((!v.cap_micros&&!v.reserve_micros)||(v.reserve_micros>0&&v.cap_micros>=v.reserve_micros));yes.disabled=!valid;
            const used=p.action==="resume_check"?(S.state?.checkpoint?.meter?.attempts||0):0;
            const duration=p.baseline_seconds_serial==null?uiTextCheckSafety("Время: пока мало завершённых проверок этой моделью.","Time: too few completed reviews with this model."):uiTextCheckSafety("Последовательно, ориентир по прошлым работам: ","Serial estimate from past reviews: ")+Math.ceil(p.baseline_seconds_serial/60)+uiTextCheckSafety(" мин."," min.");
            md.el.querySelector("[data-budget-est]").textContent=uiTextCheckSafety("Базовый сценарий, внешних запросов: ","Baseline external requests: ")+n+". "+duration+" "+uiTextCheckSafety("Уже зарезервировано попыток: ","Attempts already reserved: ")+used+(v.reserve_micros?uiTextCheckSafety(". Резерв по сценарию: ",". Baseline allowance: ")+(n*v.reserve_micros/1e6).toLocaleString():"");

          };
          ["calls","cap","reserve","rate_in","rate_out"].forEach(k=>get(k).oninput=render);render();
          yes.onclick=()=>close(read());
        } else yes.onclick=()=>close(true);
      }
    });
  }

  async function show(root, action, params = {}) {
    const panel = document.createElement("div");
    panel.className = "safety-strip small";
    panel.textContent = uiTextCheckSafety("Определяю маршрут проверки…", "Determining where the request will go…");
    panel.setAttribute("role","status");
    root.appendChild(panel);
    try {
      const p = await request(action, params);
      if (!panel.isConnected) return;
      panel.dataset.proof = p.proof;
      panel.classList.toggle("attention",p.confirm);
      panel.innerHTML = '<b>' + esc(hint(p)) + `</b><button type="button" class="btn sm ghost lock-ok">${uiTextCheckSafety("Файлы и конфиденциальность", "Files and privacy")}</button>`;
      if(action==="start_check"&&!p.confirm){
        const opt=document.createElement("button");opt.type="button";opt.className="btn sm ghost lock-ok";opt.textContent=uiTextCheckSafety("Настроить историю и лимиты","History and limits");
        opt.onclick=async()=>{try{const current=await request(action,params);const value=await explain(current,"setup");if(value&&typeof value==="object")nextLocal={proof:current.proof,value};}catch(e){toast(String(e),"err");}};panel.appendChild(opt);
      }
      $("button",panel).onclick = () => withPendingAction("check-privacy", uiTextCheckSafety("Загружаю сведения о конфиденциальности…", "Loading privacy details…"), async () => {
        try {
          const details = await request(action,params);
          if (!panel.isConnected) return;
          pendingAction("check-privacy", "");
          await explain(details, false);
        } catch(e) { toast(String(e),"err"); }
      });
    } catch (e) {
      panel.textContent = String(e);
    }
  }

  // Один щелчок для полностью локальной проверки с уже видимым планом.
  // Внешний адресат, добавление, выбор вне шага 4 и изменение плана
  // требуют просмотра до API запуска. Ничего не включаем в настройках.
  async function launch(action, params, showStage) {
    const p = await request(action,params);
    const shown = $("#runBtnWrap .safety-strip")?.dataset.proof === p.proof;
    let meter=nextLocal?.proof===p.proof?nextLocal.value:undefined;nextLocal=null;
    if (p.confirm || !shown || action==="resume_check") {
      showStage?.(""); // теперь виден диалог, но повторный запуск ещё запрещён
      const decision=await explain(p,true); if(!decision)return null; if(typeof decision==="object")meter=decision;
    }
    showStage?.(uiTextCheckSafety("Запускаю проверку…", "Starting grading…"));
    return api(action, { ...params, privacy_proof:p.proof, ...(meter?{review_budget:meter}:{}) });
  }

  function recovery(root, paused) {
    const ck = S.state?.checkpoint;
    if (!paused.length && !ck) return false;
    const run_id = S.run.id;
    const first = paused[0];
    const label = first ? window.BlindReview?.label(first) || works().find(w=>w.id===first)?.name || "" : "";
    /* @edition full */
    const finish = !paused.length && !ck?.missing && ck?.completed && settings().journal_auto && !settings().blind_review;
    /* @end */
    const title = ck?.missing ? uiTextCheckSafety("Не все файлы очереди восстановлены.", "Some queue files could not be restored.") :
      !paused.length ? uiTextCheckSafety("Проверка прервалась при сохранении.", "Grading interrupted while saving.") :
      ({ budget:uiTextCheckSafety("Исчерпан бюджет очереди или недоступна запись резерва. Проверьте лимиты перед продолжением.","Queue budget exhausted or allowance could not be saved. Check limits before resuming."), network:uiTextCheckSafety("Потеряна связь с моделью.", "Lost connection to the model."), storage:uiTextCheckSafety("Не удалось сохранить очередь.", "Could not save the queue."), worker:uiTextCheckSafety("Проверка прервана.", "Grading interrupted."),
        active:uiTextCheckSafety("Найдена незавершённая проверка.", "Unfinished grading session found.") })[ck?.reason] || uiTextCheckSafety("Проверка на паузе.", "Grading paused.");
    const note = ck?.missing ? uiTextCheckSafety("Верните исходные файлы и перезапустите приложение или сбросьте очередь.", "Restore the original files and restart the app, or reset the queue.") :
      paused.length ? (uiTextCheckSafety("Уже готовы: ", "Completed: ") + (ck?.completed || 0) + uiTextCheckSafety(". Осталось: ", ". Remaining: ") + paused.length + uiTextCheckSafety(". Продолжить с ", ". Resume at ") +
        (label ? "«" + label + "»" : uiTextCheckSafety("первой незавершённой работы", "the first unfinished submission")) + ".") :
      /* @edition full */
      finish ? uiTextCheckSafety("Все оценки сохранены. Завершите запись в журнал без повторной проверки.", "All grades are saved. Finish updating the gradebook without grading again.") :
      /* @end */
        uiTextCheckSafety("Сохранённые оценки доступны в ведомости. Очередь можно сбросить.", "Saved grades are available in the grade sheet. You can reset the queue.");
    root.innerHTML = '<div class="paused-box"><b>' + esc(title) + '</b><div class="safety-message">' +
      esc(note) + '</div><div class="safety-actions">' +
      (!ck?.missing && paused.length ? `<button class="run-btn" id="runResume">${uiTextCheckSafety("Продолжить проверку", "Continue grading")}</button>` : '') +
      /* @edition full */
      (finish ? `<button class="btn primary" id="runFinish">${uiTextCheckSafety("Завершить запись в журнал", "Finish updating the gradebook")}</button>` : '') +
      /* @end */
      `<button class="btn ghost" id="runDiscard">${uiTextCheckSafety("Сбросить очередь", "Reset queue")}</button></div></div>`;
    if ($("#runResume",root)) {
      $("#runResume",root).onclick = resumeCheck;
      show(root,"resume_check",{run_id});
    }
    async function clear(method) {
      try {
        S.state = await api(method, {run_id});
        renderRunBtn();
        if (VIEWS[S.view]) VIEWS[S.view]($("#view"));
      } catch(e) { toast(String(e),"err"); }
    }
    /* @edition full */
    $("#runFinish",root)?.addEventListener("click", () => clear("finish_checkpoint"));
    /* @end */
    $("#runDiscard",root).onclick = async () => {
      if (await askConfirm(uiTextCheckSafety("Забыть сохранённую очередь? Готовые оценки останутся в ведомости. Ничего не будет запущено автоматически.", "Forget the saved queue? Completed grades will remain in the grade sheet. Nothing will start automatically."), {ok:uiTextCheckSafety("Сбросить", "Reset")})) {
        await clear("pause_discard");
      }
    };
    return true;
  }
  return { show, launch, recovery };
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextCheckSafety(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
