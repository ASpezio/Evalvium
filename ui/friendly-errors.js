// Fixed bilingual troubleshooting descriptions. No original exception is saved or copied.
var PVFriendlyErrors = (()=>{
  const t=(ru,en)=>PVI18n.t(ru,en);
  const items = {
    access: ["Нет доступа к файлу или папке.","Проверьте права на чтение и запись; попробуйте выбрать свою папку.","Cannot access the file or folder.","Check read/write permissions or choose a folder you own."],
    missing: ["Файл не найден.","Файл мог быть перемещён или удалён. Верните его либо выберите заново.","File not found.","The file may have moved or been deleted. Restore it or select it again."],
    locked_file: ["Файл занят другой программой.","Закройте его в Excel, Word или другом приложении и повторите.","Another application is using the file.","Close the file in Excel, Word or the other application and try again."],
    disk: ["Недостаточно места для записи.","Освободите место на диске и повторите. Не удаляйте оригиналы и резервные копии.","Not enough storage space.","Free some disk space and try again. Keep your originals and backups."],
    pdf_task_no_text: ["В PDF задания не найден текст для проверки.","Добавьте распознанную копию PDF или DOCX с текстом задания. Без текста автоматическая проверка недоступна.","No text found in the assignment PDF.","Add a searchable copy of the PDF or a DOCX containing the assignment text. Automatic grading requires that text."],
    document: ["Не удалось прочитать документ.","Проверьте, что файл открывается в подходящей программе, имеет правильное расширение и не повреждён. Закройте его, пересохраните копию или попросите прислать файл заново.","Could not read the document.","Check that it opens in the appropriate application, has the correct extension and is not corrupted. Close it, save a fresh copy or request a new file."],
    model_connection: ["Не удалось связаться с моделью.","Убедитесь, что Ollama или другой выбранный сервер запущен, проверьте адрес и порт, затем выполните тест подключения.","Could not connect to the model.","Make sure Ollama or the selected server is running, verify the address and port, then test the connection."],
    model: ["Модель не смогла выполнить запрос.","Проверьте, что выбранная модель установлена и хватает оперативной памяти. Проверьте подключение в настройках модели.","The model could not complete the request.","Check that the selected model is installed and enough memory is available. Test the connection in model settings."],
    storage: ["Не удалось открыть или сохранить данные.","Не меняйте формат хранения и не удаляйте файлы вручную. Проверьте папку данных, свободное место и резервные копии. В журнале попробуйте повторить сохранение.","Could not open or save application data.","Do not change storage format or manually delete data. Check the data folder, available space and backups. Retry saving in the gradebook."],
    internal: ["Внутренняя ошибка приложения.","Повторите действие. Если ошибка сохраняется, откройте локальный отчёт об ошибке в настройках.","Internal application error.","Retry the action. If it persists, open the local error report in Settings."]
  };
  function details(code) {
    const row=items[code]||items.internal;
    return {title:t(row[0],row[2]),help:t(row[1],row[3])};
  }
  function classify(value) {
    const v=String(value||"").toLowerCase();
    const has=(...terms)=>terms.some(x=>v.includes(x));
    if(has("permission denied","access is denied","access denied","отказано в доступе","нет прав доступа","не хватает прав"))return "access";
    if(has("sharing violation","being used by another process","файл занят","используется другим процессом"))return "locked_file";
    if(has("no space left","disk full","not enough space","недостаточно места","нет места на диске"))return "disk";
    if(has("connection refused","failed to connect","не удалось подключиться","connection reset"))return "model_connection";
    if(has("model not found","модель не найдена","не удалось запустить модель","out of memory"))return "model";
    if(has("no such file","file not found","файл не найден","верните исходный файл"))return "missing";
    if(has("не удалось сохранить журнал","не удалось открыть журнал","не удалось восстановить сессию","не удалось сохранить сессию","сохранение сессии приостановлено","файл настроек повреждён","database is locked"))return "storage";
    if(v.replace(/^error:\s*/, "").startsWith("задание pdf без читаемого текстового слоя."))return "pdf_task_no_text";
    if(has("не удалось прочитать","не удалось открыть файл","не удалось открыть excel-файл","не удалось открыть презентацию","не является zip-архивом","повреждён","invalid pdf","неверный формат pdf","invalid zip","failed to read"))return "document";
    if(has("внутренняя ошибка","stack backtrace","thread panicked","traceback (most recent call last)"))return "internal";
    return "";
  }
  function message(value) {
    const code=classify(value); if(!code)return null;
    const d=details(code);return d.title+" "+d.help;
  }
  async function open() {
    const m=simpleModal(t("Журнал ошибок","Troubleshooting log"),`
      <p class="small muted">${esc(t("Последние 100 категорий ошибок текущего сеанса. Без путей, имён студентов, ключей и технических трассировок. Журнал очищается при блокировке профиля и перезапуске приложения.","The last 100 error categories in this session. No file paths, student names, keys or stack traces. This log is cleared on profile lock and app restart."))}</p>
      <div id="feRows" role="status">${esc(t("Загружаю…","Loading…"))}</div>`,
      {width:700,foot:`<button class="btn ghost" id="feClear">${esc(t("Очистить журнал","Clear log"))}</button><button class="btn" id="feRefresh">${esc(t("Обновить","Refresh"))}</button><button class="btn primary" id="feDone">${esc(t("Закрыть","Close"))}</button>`});
    m.el.querySelector(".modal").classList.add("fe-modal");
    const q=s=>m.el.querySelector(s);
    async function render(clear=false) {
      q("#feRefresh").disabled=q("#feClear").disabled=true;
      try{
        const data=await api(clear?"friendly_errors_clear":"friendly_errors_list",clear?{confirmed:true}:{});
        q("#feRows").innerHTML=(data.events||[]).map(e=>{
          const d=details(e.code);
          return `<article class="card" style="padding:12px;margin:8px 0"><div class="small muted">${esc(new Date(Number(e.time)*1000).toLocaleString(PVI18n.getLanguage()==="en"?"en-US":"ru-RU"))} · ${esc(t("Повторений: ","Occurrences: "))}${Number(e.count)}</div><b>${esc(d.title)}</b><p style="margin:5px 0 0">${esc(d.help)}</p></article>`;
        }).join("")||`<p class="muted">${esc(t("За текущий сеанс ошибки не зарегистрированы.","No errors recorded in this session."))}</p>`;
      }catch(e){q("#feRows").textContent=checkDisplayError(String(e));}
      finally{q("#feRefresh").disabled=q("#feClear").disabled=false;}
    }
    q("#feRefresh").onclick=()=>render();q("#feClear").onclick=async()=>{if(await askConfirm(t("Очистить записи текущего сеанса?","Clear this session’s records?")))await render(true);};q("#feDone").onclick=m.close;await render();
  }
  return {details,classify,message,open};
})();
