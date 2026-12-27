"use strict";
// Содержимое обеих вкладок приходит от того же построителя, что записывает OOXML.
function journalPreview(form, readOptions, closeForm) {
  const panel = document.createElement("div");
  panel.className = "modal-veil jp";
  const find = (s) => $(s, panel);
  const fields = [
    ["attendance", JText("Показывать посещаемость", "Show attendance"), '[data-jp="attendance"]'],
    ["competencies", JText("Включить аналитику компетенций", "Include competency analysis"), "#jeSkills"],
    ["round_average", JText("Округлять средний балл", "Round average grade"), "#jeRoundAvg"],
  ];
  panel.innerHTML = `<section class="modal" role="dialog" aria-modal="true" aria-label="${JText("Предпросмотр выгрузки", "Export preview")}">
    <div class="modal-head"><h2>${JText("Предпросмотр выгрузки", "Export preview")}</h2><button class="btn ghost sm" id="jpOptions">${JText("Все параметры", "All options")}</button></div>
    <div class="jp-opts">${fields.map(([id,label,selector])=>`<label class="idea"><input class="cbx" id="jp-${id}" type="checkbox" ${$(selector,form).checked?"checked":""}>${label}</label>`).join("")}</div>
    <div class="jp-nav"><button class="btn sm" data-layout="xlsx">${JText("Макет Excel (.xlsx)", "Excel layout (.xlsx)")}</button>
      <button class="btn sm" data-layout="docx">${JText("Макет Word (.docx)", "Word layout (.docx)")}</button>
      <select class="select input sm" id="jpSheet" aria-label="${JText("Лист или страница", "Sheet or page")}"></select></div>
    <div class="jp-scroll" tabindex="0"></div>
    <div class="modal-foot"><small id="jpInfo" class="muted" role="status"></small><button class="btn ghost" id="jpClose">${JText("Закрыть", "Close")}</button>
      <button class="btn primary" data-save-layout="xlsx">${JText("Скачать .xlsx", "Save .xlsx")}</button><button class="btn primary" data-save-layout="docx">${JText("Скачать .docx", "Save .docx")}</button></div>
  </section>`;
  document.body.appendChild(panel);
  const sheet = find("#jpSheet"), area = find(".jp-scroll"), info = find("#jpInfo");
  const tabs = $$("[data-layout]",panel), saves = $$("[data-save-layout]",panel);
  let fmt = form.dataset.format, generation = 0, layouts = {}, payload, loading = false, saving = false, focusableSave = null;
  // Нативный disabled снимает фокус в Chromium до открытия окна сохранения.
  // Активированная кнопка остаётся фокусируемой, но недоступной для повторного
  // действия до завершения записи и обновления журнала. Остальные — disabled.
  function syncSaveAvailability() {
    saves.forEach(b => {
      const blocked = loading || saving || !layouts[b.dataset.saveLayout];
      const soft = blocked && b === focusableSave;
      b.disabled = blocked && !soft;
      if (soft) b.setAttribute("aria-disabled", "true");
      else b.removeAttribute("aria-disabled");
    });
  }
  function restorePickerFocus(btn) {
    if (!panel.isConnected || S.view !== "journal" ||
        ![document.body, document.documentElement].includes(document.activeElement)) return;
    const layer = el => Number(getComputedStyle(el).zIndex) || 0;
    const top = $$(".modal-veil.on, .modal-veil[data-opening]").reduce((best, el) =>
      !el.inert && (!best || layer(el) >= layer(best)) ? el : best, null);
    if (top === panel) btn.focus({preventScroll:true});
  }
  requestAnimationFrame(() => { panel.classList.add("on"); find("#jpClose").focus(); });
  const close = (both) => { ++generation; panel.remove(); if (both) closeForm(); else $("#jePreview",form).focus(); };
  find("#jpOptions").onclick = () => close(false);
  find("#jpClose").onclick = () => close(true);
  panel.onkeydown = e => { if(e.key==="Escape"){e.stopPropagation();close(true);} };
  const column = i => { let s=""; for(let n=i+1;n;n=Math.floor((n-1)/26)) s=String.fromCharCode(65+(n-1)%26)+s; return s; };
  function render() {
    const doc = fmt === "docx";
    const p = layouts[fmt]?.pages[+sheet.value];
    area.replaceChildren();
    if (!p) return;
    let row = 0;
    const line = (html, fields = false) => `<tr${fields && !doc ? ' class="jp-fields"' : ""}>${doc?"":`<th scope="row">${++row}</th>`}${html}</tr>`;
    // На одном листе у оценок, посещаемости и компетенций могут быть разные шапки.
    // Закрепляем до столбца с именем включительно, учитывая необязательный «№».
    const names = b => b.heads[0] === "№" ? 2 : 1;
    const lead = b => b.lead ?? names(b);
    const pin = (b,j,css="") => doc || j >= lead(b) ? (css ? ` style="${css}"` : "") :
      ` class="jp-fixed${j === names(b)-1 ? " jp-name" : ""}" style="${css};--jp-left:${54 + p.widths.slice(0,j).reduce((sum,w)=>sum+w*7+6,0)}px"`;
    const table = (b, index) => {
      const width = b.width || b.heads.length;
      const merged = (content, cls, height) => line(`<td class="${cls}" colspan="${width}" style="height:${height}pt">${esc(content)}</td>`);
      const blank = index ? merged("", "jp-gap", 8) : "";
      const bands = !doc && (b.bands || []);
      const period = bands?.length ? line(bands.map((x,i) => {
        const gap = i ? x.first - bands[i-1].last - 1 : x.first;
        return (gap ? `<td class="jp-gap" colspan="${gap}"></td>` : "") +
          `<td class="jp-semester" colspan="${x.last-x.first+1}" style="height:18pt">${esc(x.label)}</td>`;
      }).join("")) : !doc && b.period ? merged(b.period, "jp-semester", 18) : "";
      const title = !doc && b.title ? merged(b.title, "jp-title", 20) : "";
      const heads = line(b.heads.map((h,j)=>`<th scope="col"${pin(b,j,!doc?`height:${b.header_height??24}pt`:"")}>${esc(h)}</th>`).join(""), true);
      const rows = b.rows.map((r,i)=>line(r.map((v,j)=>{
        const fill = b.fills[i][j], formula = b.formulas?.[i+":"+j];
        const color = fill==="HEAD"?"D9E1F2":fill==="E2F0D9"&&!doc?"C6EFCE":fill;
        const style = (/^[0-9A-F]{6}$/.test(color)?`background:#${color};font-weight:bold;`:"") +
          (doc ? (j && p.widths[j]<3000?"text-align:center":"text-align:left") : j >= lead(b) || b.heads[j] === "№" ? "text-align:center" : "text-align:left");
        const label = doc ? "" : `${column(j)}${row+1} · ${b.heads[j]}: ${v}${formula?" ="+formula:""}`;
        return `<td${pin(b,j,style)} ${doc?"":`tabindex="0" data-cell="${esc(label)}" title="${esc(label)}"`}>${esc(v)}</td>`;
      }).join(""))).join("");
      const notes = !doc && b.notes?.length ? merged("", "jp-gap", 5) +
        b.notes.map(n => merged(n.text, "jp-note", n.height)).join("") : "";
      return blank+period+title+heads+rows+notes;
    };
    const total = p.widths.reduce((sum,n)=>sum+n,0);
    const cols = p.widths.map(w=>`<col style="width:${doc?w*100/total+"%":w*7+6+"px"}">`).join("");
    area.innerHTML = doc ?
      `<article class="jp-a4"><strong>${esc(p.title)}</strong><b>${esc(p.meta)}</b><div>${esc(p.legend)}</div>
       <table><colgroup>${cols}</colgroup><tbody>${table(p,0)}</tbody></table>
       ${p.stats?`<p>${esc(p.stats)}</p>`:""}${p.footer?`<p style="text-align:center"><b>${esc(p.footer)}</b></p>`:""}<p>${esc(p.signature)}</p></article>` :
      `<table class="jp-grid" style="width:${total*7+p.widths.length*6+54}px"><colgroup><col style="width:54px">${cols}</colgroup>
       <thead><tr><th scope="row"></th>${p.widths.map((_,i)=>`<th${pin(p.blocks[0],i)}>${column(i)}</th>`).join("")}</tr></thead>
       ${p.blocks.map((b,i)=>`<tbody>${table(b,i)}</tbody>`).join("")}</table>`;
    info.textContent = doc ? JText("А4 · альбомная ориентация. Переносы зависят от шрифтов Word.", "A4, landscape. Line breaks depend on the fonts available in Word.") : JText("Выберите ячейку, чтобы увидеть значение или формулу.", "Select a cell to see its value or formula.");
    area.scrollTo(0,0);
  }
  area.onfocusin = e => { if (e.target.dataset.cell) info.textContent=e.target.dataset.cell; };
  sheet.onchange = render;
  function select(key) {
    fmt=key;
    tabs.forEach(b=>{b.classList.toggle("primary",key===b.dataset.layout); b.setAttribute("aria-pressed",String(key===b.dataset.layout));});
    sheet.replaceChildren(...(layouts[key]?.pages || []).map((p,i)=>new Option(p.name || `${JText("Лист", "Sheet")} ${i+1} · ${p.title}`,i)));
    render();
    if (loading) {
      info.textContent = JText("Формирую таблицы…", "Preparing tables…");
      area.innerHTML = `<div class="thinking" role="status"><div class="spinner" aria-hidden="true"></div>${JText("Формирую макет", "Preparing layout")} ${key === "docx" ? "Word" : "Excel"}…</div>`;
    }
  }
  tabs.forEach(b=>b.onclick=()=>select(b.dataset.layout));
  async function refresh() {
    const ticket=++generation;
    loading = true;
    area.setAttribute("aria-busy","true");
    layouts={}; syncSaveAvailability(); select(fmt);
    try {
      payload=readOptions();
      const responses=await Promise.all(["xlsx","docx"].map(format=>api("journal_preview",{...payload,format})));
      if(ticket!==generation)return;
      layouts={xlsx:responses[0],docx:responses[1]};
      loading = false;
      select(fmt); syncSaveAvailability();
    } catch(e) {
      if(ticket!==generation)return;
      loading = false;
      info.textContent=String(e);
      area.innerHTML = `<button class="btn" type="button" id="jpRetry">${JText("Повторить предпросмотр", "Retry preview")}</button>`;
      find("#jpRetry").onclick = refresh;
    } finally { if (ticket===generation) { area.removeAttribute("aria-busy"); syncSaveAvailability(); } }
  }
  for(const [id,,selector] of fields) find("#jp-"+id).onchange=e=>{
    const f=$(selector,form); f.checked=e.target.checked; f.dispatchEvent(new Event("change")); refresh();
  };
  saves.forEach(btn=>btn.onclick=async()=>{
    if (loading || saving || btn.disabled || btn.getAttribute("aria-disabled") === "true" || !layouts[btn.dataset.saveLayout]) return;
    const format=btn.dataset.saveLayout, options={...payload,format,snapshot:layouts[format].snapshot};
    saving = true;
    focusableSave = btn;
    syncSaveAvailability();
    btn.focus({preventScroll:true});
    let progressOpened = false;
    try {
      const path=await pickSave(`${JText("Журнал_", "Gradebook_")}${(options.group||JText("все группы", "all groups")).replace(/[\\/:*?"<>|]/g,"")}.${format}`,format);
      if(!path || !panel.isConnected)return;
      progressOpened = true;
      const saved = await withProgress(`${JText("Журнал в", "Gradebook in")} ${format === "docx" ? "Word" : "Excel"}`,
        step => { step(JText("Записываю файл журнала…", "Writing gradebook file…"), null); return api("journal_export",{...options,path}); }, path, {opener:btn});
      if (saved) await JournalInsights.refreshGrade(options);
      else if (panel.isConnected) await refresh();
    } catch(e){if (panel.isConnected) { await refresh(); info.textContent=String(e); }}
    finally {
      saving = false;
      if (panel.isConnected) {
        syncSaveAvailability();
        if (!progressOpened) restorePickerFocus(btn);
      }
    }
  });
  refresh();
}
