/* Статический просмотр: никакой автоматизации Access, HTML из документов
 * или выполнения VBA, событий, выражений и сохранённых запросов. */
"use strict";

const accessPreview = (() => {
  // SaveAsText: координаты заданы в твипах. Читаем только геометрию,
  // подпись и имя поля внутри секций, не блоки стилей по умолчанию.
  function readForm(text) {
    if (!text || text.length > 4_000_000) throw Error(uiTextAccessPreview("Нужен текстовый макет формы SaveAsText до 4 млн знаков.", "Form layout must be exported using SaveAsText and contain no more than 4 million characters."));
    const sections = [], stack = [];
    const kinds = new Set(["Label", "TextBox", "ComboBox", "ListBox", "CommandButton", "CheckBox",
      "OptionButton", "ToggleButton", "Subform", "Image", "TabCtl", "Rectangle"]);
    let count = 0, form = false;
    for (const raw of text.split(/\r\n?|\n/)) {
      const line = raw.trim();
      if (/^CodeBehindForm\b/i.test(line)) break;
      const block = line.match(/^(?:\w+\s*=\s*)?Begin(?:\s+(\w+))?$/i);
      if (block) {
        if (stack.length > 100) throw Error(uiTextAccessPreview("Слишком глубокая вложенность в макете.", "The layout is nested too deeply."));
        const type = block[1] || "";
        const item = { type };
        if (type === "Form" && !stack.length) form = true;
        if (form && /^(Section|FormHeader|FormFooter|PageHeader|PageFooter|BreakHeader|BreakFooter)$/.test(type)) {
          if (sections.length >= 100) throw Error(uiTextAccessPreview("В форме больше 100 секций.", "The form contains more than 100 sections."));
          item.controls = [];
          sections.push(item);
        } else if (form && kinds.has(type)) {
          const section = stack.findLast(x => x.controls);
          if (section) {
            if (++count > 1200) throw Error(uiTextAccessPreview("В форме больше 1200 элементов.", "The form contains more than 1,200 controls."));
            section.controls.push(item);
          }
        }
        stack.push(item);
        continue;
      }
      if (/^End$/i.test(line)) {
        stack.pop();
        if (form && !stack.length) break;
        continue;
      }
      const node = stack.at(-1);
      if (!node) continue;
      const box = line.match(/^(Left|Top|Width|Height)\s*=\s*(-?\d+)$/i);
      if (box) node[box[1].toLowerCase()] = Math.min(3000, Math.max(0, Math.round(Number(box[2]) / 15)));
      const label = line.match(/^(Name|Caption|ControlSource)\s*=\s*"(.{0,1024})"$/i);
      if (label) node[label[1].toLowerCase()] = label[2].replace(/""|\\"/g, '"');
    }
    if (!count) throw Error(uiTextAccessPreview("В TXT не найден макет формы. Нужен экспорт формы Access через SaveAsText или PDF.", "No form layout found in this TXT file. Export the Access form using SaveAsText, or use a PDF."));
    return sections.filter(s => s.controls.length);
  }

  // Только обычные DOM-элементы. Даже формула, путь к картинке, имя
  // макроса или HTML из БД никогда не становятся кодом, ссылкой или src.
  function drawLayout(target, model, report, title) {
    const box = document.createElement("div");
    box.className = "db-layout";
    const sheet = document.createElement("div");
    sheet.className = report ? "db-sheet db-report" : "db-sheet";
    if (model.width) sheet.style.minWidth = model.width + "px";
    if (title) {
      const heading = document.createElement("div");
      heading.className = "db-object-title";
      heading.textContent = model.caption || title;
      sheet.append(heading);
      if (model.recordsource) {
        const source = document.createElement("div");
        source.className = "db-source";
        source.textContent = uiTextAccessPreview("Источник записей: ", "Record source: ") + model.recordsource;
        sheet.append(source);
      }
    }
    const descriptions = [uiTextAccessPreview("Область данных", "Detail"), uiTextAccessPreview("Заголовок", "Header"), uiTextAccessPreview("Примечание", "Footer"), uiTextAccessPreview("Верхний колонтитул", "Page header"),
      uiTextAccessPreview("Нижний колонтитул", "Page footer"), uiTextAccessPreview("Заголовок группы", "Group header"), uiTextAccessPreview("Примечание группы", "Group footer")];
    const placeholder = { Image:"▧", Subform:report ? uiTextAccessPreview("Подотчёт", "Subreport") : uiTextAccessPreview("Подформа", "Subform"),
      Unsupported:uiTextAccessPreview("Неподдерживаемый элемент", "Unsupported control"), Page:uiTextAccessPreview("Страница", "Page") };
    let count = 0, partial = 0;
    for (const section of model.sections) {
      if (!section.controls.length && !section.height && model.sections.length > 1) continue;
      const caption = document.createElement("h4");
      caption.textContent = descriptions[section.section - 152] || section.name || uiTextAccessPreview("Область формы", "Form section");
      if (section.name) caption.title = section.name;
      const grid = document.createElement("div");
      grid.className = "db-section";
      if (section.background) grid.style.backgroundColor = section.background;
      let bottom = section.height || 0, right = model.width || 0;
      for (const item of section.controls) {
        const {left = 0, top = 0, width = 110, height = 22, type} = item;
        const el = document.createElement("span");
        el.className = "db-control db-" + type;
        const name = item.caption || item.controlsource || item.name;
        const fallback = placeholder[type];
        if (fallback) ++partial;
        ++count;
        el.title = [item.name, item.caption, item.controlsource].filter(Boolean).join(" · ");
        const prefix = type === "CheckBox" ? "☐ " : type === "OptionButton" ? "○ " : "";
        if (!["Line","Rectangle","TabCtl","OptionGroup"].includes(type)) {
          el.textContent = prefix + (fallback ? [fallback,name].filter(Boolean).join(": ") : name || uiTextAccessPreview("Поле", "Field"));
        }
        Object.assign(el.style, {left:left+"px", top:top+"px", width:Math.max(width,1)+"px", height:Math.max(height,1)+"px"});
        if (item.fontSize) el.style.fontSize = item.fontSize + "pt";
        if (type === "Image") {
          el.title = uiTextAccessPreview("Изображение: ", "Image: ") + el.title;
          el.textContent = "▧";
        }
        if (item.bold) el.style.fontWeight = "700";
        if (item.background && type !== "Label") el.style.backgroundColor = item.background;
        if (item.color) el.style.color = item.color;
        grid.append(el);
        bottom = Math.max(bottom, top + height);
        right = Math.max(right, left + width);
      }
      grid.style.height = Math.max(8, bottom) + "px";
      grid.style.minWidth = right + "px";
      sheet.append(caption, grid);
    }
    box.append(sheet);
    target.replaceChildren(box);
    // Шрифт Access может отсутствовать в системе. Умещаем короткие
    // подписи в их ячейках, полное название доступно и по наведению.
    const fit = [];
    for (const el of sheet.querySelectorAll(".db-Label, .db-CommandButton")) {
      if (el.clientWidth && el.scrollWidth > el.clientWidth) {
        const size = parseFloat(getComputedStyle(el).fontSize);
        fit.push([el, Math.max(10, Math.floor(size * el.clientWidth / el.scrollWidth))]);
      }
    }
    for (const [el, size] of fit) el.style.fontSize = size + "px";
    return count ? uiTextAccessPreview("Элементов: ", "Controls: ") + count + (partial ? uiTextAccessPreview(", показаны условно: ", ", shown approximately: ") + partial : "") + "." : uiTextAccessPreview("В секциях нет элементов.", "No controls in the sections.");
  }

  function open(root, db, form, selectedName) {
    const kind = form ? "forms" : "reports", names = db[kind];
    const owner = db.path && works().find(w => w.path === db.path || w.source_paths?.includes(db.path));
    const valid = path => (form ? /\.(pdf|txt)$/i : /\.pdf$/i).test(path);
    const paths = owner ? [owner.path, ...(owner.source_paths || [])].filter(valid) : [];
    const base = path => path.split(/[\\/]/).pop();
    const label = form ? uiTextAccessPreview("формы", "form") : uiTextAccessPreview("отчёта", "report");
    const text = form
      ? uiTextAccessPreview("Если нужен печатный вид или не читается макет, откройте PDF либо экспорт формы Access в TXT (SaveAsText).", "For a print view or an unreadable layout, open a PDF or export the Access form to TXT (SaveAsText).")
      : uiTextAccessPreview("Для точного печатного вида с данными откройте готовый PDF отчёта.", "For the exact print layout with data, open the exported report PDF.");
    const available = Array.isArray(names) && names.length;
    root.innerHTML = '<div class="db-preview">' +
      '<div data-db-names class="section-actions db-names"></div>' +
      '<div class="small" role="status" data-db-status></div><div data-db-view></div>' +
      '<details class="db-fallback"' + (available ? "" : " open") + `><summary>${uiTextAccessPreview("Открыть готовую выгрузку", "Open an exported file")}</summary>` +
      '<p class="small muted">' + text + '</p>' +
      `<div class="section-actions"><button class="btn sm" data-db-file>${uiTextAccessPreview("Выбрать", "Choose")} ` + (form ? uiTextAccessPreview('TXT или PDF', "TXT or PDF") : 'PDF') + ' ' + label + '</button>' +
      (paths.length ? `<select class="input select sm" aria-label="${uiTextAccessPreview("Выгрузки в работе", "Exports in submission")}" data-db-sources><option value="">${uiTextAccessPreview("Из файлов работы…", "From submission files…")}</option>` +
        paths.map((p,i) => '<option value="' + i + '">' + esc(base(p)) + '</option>').join("") + '</select>' : "") +
      '</div></details></div>';
    const panel = $(".db-preview", root), q = s => $(s,panel);
    const status = q("[data-db-status]"), view = q("[data-db-view]");
    const list = q("[data-db-names]");
    if (available) {
      for (const name of names) {
        const button = document.createElement("button");
        button.className = "btn sm";
        button.textContent = name;
        button.setAttribute("aria-pressed", "false");
        button.onclick = () => showObject(button, name);
        list.append(button);
      }
      status.textContent = form ? uiTextAccessPreview("Выберите форму, чтобы увидеть её макет из базы.", "Select a form to see its layout from the database.") : uiTextAccessPreview("Выберите отчёт, чтобы увидеть его макет из базы.", "Select a report to see its layout from the database.");
    } else {
      list.textContent = db.layout_error || (Array.isArray(names) ? uiTextAccessPreview("В этом разделе объектов нет.", "No objects in this section.") : uiTextAccessPreview("Список объектов недоступен.", "The object list is unavailable."));
    }
    function select(active) {
      for (const b of list.children) {
        b.setAttribute("aria-pressed", String(b === active));
        b.classList.toggle("primary", b === active);
      }
    }
    async function showObject(button, name) {
      stop();
      const seq = version;
      select(button);
      if (q("[data-db-sources]")) q("[data-db-sources]").value = "";
      view.replaceChildren();
      status.textContent = uiTextAccessPreview("Читаю макет из базы…", "Reading layout from database…");
      try {
        const model = await api("doc_view", {path:db.path, access_object:{kind, name}});
        if (version !== seq || !panel.isConnected) return;
        const result = drawLayout(view, model, !form, name);
        status.textContent = uiTextAccessPreview("Макет из базы. ", "Layout from database. ") + result + uiTextAccessPreview(" Поля показаны по именам, без выполнения запросов и макросов.", " Fields are shown by name. Queries and macros are not executed.");
        q(".db-fallback").open = false;
      } catch (e) {
        if (version !== seq || !panel.isConnected) return;
        status.textContent = "«" + name + "»: " + String(e);
        q(".db-fallback").open = true;
      }
    }

    let loading, render, version = 0;
    function stop() {
      version++;
      render?.cancel();
      loading?.destroy().catch(() => {});
      render = loading = null;
    }
    async function show(path) {
      if (!path || !panel.isConnected) return;
      stop();
      const seq = version, current = () => seq === version && panel.isConnected;
      view.replaceChildren();
      select(null);
      status.textContent = uiTextAccessPreview("Открываю выгрузку…", "Opening export…");
      try {
        if (!valid(path)) throw Error(uiTextAccessPreview("Выберите ", "Select ") + (form ? uiTextAccessPreview("TXT или PDF.", "TXT or PDF.") : "PDF."));
        const file = await api("doc_view", {path});
        if (!current()) return;
        if (form && /\.txt$/i.test(path)) {
          drawLayout(view, {sections:readForm(file.text)}, false);
          status.textContent = base(path) + uiTextAccessPreview(" · схема, не точная копия. Поведение элементов не проверялось.", " · schematic view, not an exact copy. Control behavior has not been tested.");
          return;
        }
        if (file.kind !== "pdf") throw Error(uiTextAccessPreview("Нужен файл PDF.", "Select a PDF file."));
        const lib = await import("./vendor/pdf.min.js");
        if (!current()) return;
        lib.GlobalWorkerOptions.workerSrc = "./vendor/pdf.worker.min.js";
        loading = lib.getDocument({data:b64ToBytes(file.b64), isEvalSupported:false, enableXfa:false, useWorkerFetch:false, disableAutoFetch:true});
        const doc = await loading.promise;
        if (!current()) return;
        status.textContent = base(path) + uiTextAccessPreview(" · выгрузка PDF, только просмотр. Соответствие базе проверьте по содержанию.", " · read-only PDF export. Check the content against the database.");
        view.innerHTML = `<div class="section-actions db-pages"><button class="btn sm" data-prev>${uiTextAccessPreview("Назад", "Back")}</button>` +
          `<span aria-live="polite"></span><button class="btn sm" data-next>${uiTextAccessPreview("Далее", "Next")}</button></div><div class="db-page"></div>`;
        const prev = q("[data-prev]"), next = q("[data-next]"), page = q(".db-page");
        let index = 1;
        async function draw(n) {
          prev.disabled = next.disabled = true;
          try {
            const pg = await doc.getPage(n);
            if (!current()) return;
            const size = pg.getViewport({scale:1});
            const scale = Math.min(2, 3600 / Math.max(size.width, size.height));
            const viewport = pg.getViewport({scale});
            const canvas = document.createElement("canvas");
            canvas.width = Math.ceil(viewport.width);
            canvas.height = Math.ceil(viewport.height);
            canvas.setAttribute("aria-label", uiTextAccessPreview("Страница ", "Page ") + n);
            render = pg.render({canvasContext:canvas.getContext("2d"), viewport});
            await render.promise;
            if (!current()) return;
            render = null;
            page.replaceChildren(canvas);
            index = n;
            q(".db-pages span").textContent = uiTextAccessPreview("Страница ", "Page ") + n + uiTextAccessPreview(" из ", " of ") + doc.numPages;
          } catch (e) {
            if (current()) status.textContent = uiTextAccessPreview("Не удалось показать страницу ", "Could not display page ") + n + ": " + String(e);
          } finally {
            if (current()) {
              prev.disabled = index <= 1;
              next.disabled = index >= doc.numPages;
            }
          }
        }
        prev.onclick = () => draw(index - 1);
        next.onclick = () => draw(index + 1);
        await draw(1);
      } catch (e) {
        if (current()) { stop(); status.textContent = String(e); }
      }
    }
    q("[data-db-file]").onclick = async () => {
      try {
        const [file] = await pickFiles({multiple:false, title:uiTextAccessPreview("Статическая выгрузка ", "Static export ")+label,
          only:[{name:uiTextAccessPreview("Выгрузка Access", "Access export"), extensions:form ? ["txt","pdf"] : ["pdf"]}]});
        if (file) { if (q("[data-db-sources]")) q("[data-db-sources]").value = ""; await show(file); }
      } catch (e) { status.textContent = String(e); }
    };
    q("[data-db-sources]")?.addEventListener("change", e => {
      if (e.target.value !== "") show(paths[+e.target.value]);
      else { stop(); status.textContent = ""; view.replaceChildren(); }
    });
    if (selectedName) {
      const match = [...list.children].find(button => button.textContent === selectedName);
      if (match) showObject(match,selectedName);
    }
    return stop;
  }
  return {open};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextAccessPreview(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
