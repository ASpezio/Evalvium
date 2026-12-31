// Экран выбора модели. Панели поставщика не запускают тесты соединения при отрисовке.
/** @param {{
 * checkingText:(ru:string,en:string)=>string, ICON:{refresh:string}, quick:ReadonlyArray<{id:string,label:string}>, esc:(s:string)=>string,
 * fold:(id:string,title:string,subtitle:string,body:string)=>string, trialDefault:number,
 * st:{concurrency?:number,max_work_chars?:number,reuse_copies?:boolean,answer_style?:string,learn?:{enabled?:boolean},perf?:{warn?:boolean}}
 * }} props */
export function model({checkingText, ICON, quick, esc, fold, trialDefault, st}) {
  return `
    <div class="page-head model-page-head"><div>
      <h1 class="page-title"><span data-basic-only>${checkingText("Подключение нейросети","Connect a model")}</span><span data-professional-only>${checkingText("Нейросеть и MCP", "AI and MCP")}</span></h1>
      <p class="page-lead">${checkingText("Выберите, кто будет проверять. Локальные модели работают без интернета: запустите LM Studio, Ollama или llama-server и нажмите «Найти модели». Облачные подключаются по ключу API.", "Choose a grading model. To work offline, start LM Studio, Ollama or llama-server, then choose Find models. Cloud providers require an API key.")}</p>
    </div><div class="head-actions"><button class="btn" data-professional-only id="caOpen">${checkingText("Помощник проверки", "Grading assistant")}</button><button class="btn" id="modelSetup">${checkingText("Мастер подключения", "Connection wizard")}</button><button class="btn" id="detectBtn">${ICON.refresh}${checkingText("Найти локальные", "Find local models")}</button></div></div>
    <div class="quick-bar" data-professional-only id="quickBar" role="toolbar" aria-label="${checkingText("Подключение в один клик", "Quick connection")}">
      <span class="qb-label">${checkingText("В один клик:", "Quick connect:")}</span>
      ${quick.map((q) => `<button class="qb" data-q="${q.id}" aria-expanded="false"><span class="qb-dot" data-qdot="${q.id}"></span>${esc(q.label)}</button>`).join("")}
    </div>
    <div data-professional-only id="quickPanel" class="quick-panel"></div>
    <div class="providers" id="provs"></div>
    <div id="provEdit"></div>
    ${fold("dc", checkingText("Проверка несколькими моделями", "Multiple-model grading"), checkingText("Каждая модель проходит всю свою очередь, затем управление переходит к следующей", "Each model processes its entire queue before the next model starts."), `<div class="card pad" id="dcBox"></div>`)}
    ${fold("ctxz", checkingText("Приватность и отправка работ", "Privacy and sharing"), checkingText("Маскировка текста, изображения и предпросмотр отправки", "Text masking, images and a preview before sending"), `<div class="card pad" id="ctxzBox"></div>`)}
    ${fold("mode", checkingText("Как модель работает с MCP", "How the model uses MCP"), checkingText("Прямой или агентный режим, сколько работ одновременно", "Direct or agent mode and the number of concurrent submissions"), `<div class="card pad">
      <div class="mode-tabs" id="modeTabs"><span class="knob"></span>
        <button data-mode="direct">${checkingText("Прямой режим", "Direct mode")}</button><button data-mode="agent">${checkingText("Агентный режим", "Agent mode")}</button></div>
      <p class="small" id="modeHelp" style="margin:12px 0 0;max-width:80ch"></p>
      <div class="grid3" style="margin-top:16px;max-width:760px">
        <label class="field"><span>${checkingText("Работ одновременно", "Concurrent submissions")}</span><input class="input" type="number" min="1" max="8" id="conc" value="${st.concurrency || 1}"></label>
        <label class="field"><span>${checkingText("Максимум символов работы", "Maximum characters per submission")}</span><input class="input" type="number" min="2000" step="1000" id="maxChars" value="${st.max_work_chars || 16000}"></label>
      </div>
      <p class="small muted" style="margin:8px 0 0">${checkingText("Локальная модель обычно обрабатывает работы по одной; для облака можно 3–4. Если работа не помещается в контекст модели, приложение само сократит запрос — как именно, выбирается в разделе «Длинные работы и приватность».", "Local models generally process one submission at a time; cloud services may handle 3–4. Submissions that exceed the context window are shortened.")}</p>
      <label class="switch" style="margin-top:14px"><input type="checkbox" id="reuseCopies" ${st.reuse_copies !== false ? "checked" : ""}><span class="track"></span><span class="lbl"><b>${checkingText("Копии не проверять заново", "Skip regrading duplicates")}</b><small>${checkingText("Если работа почти целиком совпадает с уже проверенной (то же задание и вариант, те же картинки, текст совпадает на 90 % и больше), она получает её разбор без запроса к нейросети. Оценку приложение пересчитывает для каждой работы: списывание, срок сдачи, признаки ИИ — как обычно.", "For near-identical submissions (same assignment, variant and images; at least 90% matching text), reuse the previous analysis rather than calling the model again. The app still applies its grading rules.")}</small></span></label>
      <div class="grid3" style="margin-top:16px;max-width:760px">
        <label class="field"><span>${checkingText("Ответ модели", "Model response")}</span><select class="select input" id="ansStyle">
          <option value="full" ${(st.answer_style || "full") === "full" ? "selected" : ""}>${checkingText("Подробный разбор", "Detailed analysis")}</option>
          <option value="short" ${st.answer_style === "short" ? "selected" : ""}>${checkingText("Короткий — примерно вдвое быстрее", "Short answer (roughly twice as fast)")}</option></select></label>
      </div>
      <p class="small muted" style="margin:8px 0 0">${checkingText("Короткий ответ: до 5 главных ошибок, по каждому заданию — статус и одна фраза, итог в 1–2 предложения. Основное время модель тратит на то, что пишет, поэтому проверка идёт примерно вдвое быстрее. Строгость оценки та же.", "Return up to five main errors, a status and one sentence per task, and a one- or two-sentence summary. Shorter responses generate faster.")}</p>
      <label class="switch" style="margin-top:14px"><input type="checkbox" id="learnOn" ${st.learn?.enabled !== false ? "checked" : ""}><span class="track"></span><span class="lbl"><b>${checkingText("Учиться на моих исправлениях", "Learn from my corrections")}</b><small>${checkingText("Когда вы ставите свою оценку вместо оценки проверки, приложение запоминает это. В следующих проверках того же задания нейросеть видит 2–3 похожих случая: что поставила она, что вы и почему. Так она привыкает к вашей строгости. Текст работ не хранится — только отпечаток для поиска похожих, итог модели и ваш комментарий.", "If you override a grade, the app remembers the correction. Future runs on the same assignment can show the model two or three similar decisions and your reasons.")} <span id="learnInfo"></span></small></span></label>
      <label class="switch" style="margin-top:14px"><input type="checkbox" id="perfWarn" ${st.perf?.warn !== false ? "checked" : ""}><span class="track"></span><span class="lbl"><b>${checkingText("Предупреждать о падении скорости", "Warn when performance drops")}</b><small>${checkingText("Если модель вдруг стала отвечать в 3 раза медленнее обычного или перед проверкой почти заполнена видеопамять, приложение подскажет, в чём может быть дело. Скорость и видеопамять по-прежнему видны на шаге «Проверка».", "Alerts you when the model responds three times more slowly than usual or GPU memory is nearly full before grading.")}</small></span></label>
    </div>`)}
    ${fold("validation", checkingText("Научно-методическая валидация", "Model validation"), checkingText("Золотой набор, паспорт модели, экзамен и A/B-тест", "Gold set, model profile, exam and A/B test"), '<div class="card pad lab" id="validationLab"><div class="spinner"></div></div>')}
    ${fold("trial", checkingText("Пробный прогон", "Trial run"), checkingText("Можно ли доверять модели — до проверки всей группы", "Compare the model with previous grades before grading the whole group."), `<div class="card pad">
      <p class="small" style="margin:0 0 12px;max-width:80ch">${checkingText("Сменили модель или движок LM Studio? Пробный прогон заново проверит несколько уже оценённых работ текущей моделью и покажет, где она ставит иначе. Сначала берутся работы, которым вы сами поставили оценку, и работы с разными оценками. Сохранённые результаты не меняются.", "Regrade a few previously graded submissions with the current model and see where it differs. Useful after changing the model or inference engine.")}</p>
      <div style="display:flex;gap:10px;align-items:center;flex-wrap:wrap">
        <select class="select input" id="trialN" style="width:auto">${[1, 3, 5, 8].map((n) => `<option value="${n}" ${n === trialDefault ? "selected" : ""}>${n} ${checkingText("работ", "submissions")}</option>`).join("")}</select>
        <button class="btn primary" id="trialBtn">${checkingText("Запустить пробный прогон", "Start trial run")}</button></div>
      <div id="trialOut" style="margin-top:12px"></div></div>`)}
    ${fold("mcp", checkingText("MCP-сервер приложения", "Application MCP server"), checkingText("Подключить инструменты проверки к LM Studio, Claude Desktop, Cursor", "Connect grading tools to LM Studio, Claude Desktop or Cursor"), `<div class="card pad" id="mcpBox"><div class="spinner"></div></div>`)}`;
}
