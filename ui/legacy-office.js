"use strict";

// Модель приходит от локального парсера. Всё, что пришло из файла (даже если
// выглядит как HTML, формула или URL), вставляется только как текст.
const LegacyOfficeView = (() => {
  function elem(tag, cls, value) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (value != null) node.textContent = value;
    return node;
  }
  function button(label, title) {
    const b = elem("button","btn sm ghost lock-ok",label);
    b.type = "button";
    if (title) { b.title = title; b.setAttribute("aria-label",title); }
    return b;
  }
  const byKind = () => ({"legacy-doc":uiTextLegacyOffice("Документ Word (.doc)", "Word document (.doc)"),"legacy-ppt":uiTextLegacyOffice("Презентация PowerPoint (.ppt)", "PowerPoint presentation (.ppt)")});
  function active(model) { return model?.legacy === true || Object.hasOwn(byKind(), model?.kind); }
  function label(model) {
    return byKind()[model.kind] || ({docx:uiTextLegacyOffice("Документ Word", "Word document"),pptx:uiTextLegacyOffice("Презентация PowerPoint", "PowerPoint presentation"),xlsx:uiTextLegacyOffice("Книга Excel", "Excel workbook")})[model.kind] || uiTextLegacyOffice("Документ", "Document");
  }
  function docParts(model) {
    if (Array.isArray(model.blocks) && model.blocks.length) {
      const parts=[]; let part=[],length=0;
      const add=(block,size)=>{if(part.length && (part.length>=60 || length+size>7000)){parts.push(part);part=[];length=0;}part.push(block);length+=size;};
      for(const block of model.blocks){
        if(!Array.isArray(block.rows)){const p=String(block.paragraph??"");add(p,p.length);continue;}
        // Split large tables only between rows. Do not copy student text into HTML.
        let rows=[],chars=0;
        for(const row of block.rows){
          const n=row.reduce((acc,cell)=>acc+String(cell).length,0);
          if(rows.length && (rows.length>=50 || chars+n>7000)){add({rows},chars);rows=[];chars=0;}
          rows.push(row);chars+=n;
        }
        if(rows.length)add({rows},chars);
      }
      if(part.length)parts.push(part);return parts;
    }
    const paragraphs = model.paragraphs?.length ? model.paragraphs : String(model.text || "").split(/\r?\n/u);
    const parts = [];
    let part = [], size = 0;
    for (const p of paragraphs) {
      // Не называем эти фрагменты страницами: пагинация Word здесь неизвестна.
      if (part.length && (part.length >= 60 || size + p.length > 7000)) {
        parts.push(part); part = []; size = 0;
      }
      part.push(String(p)); size += p.length;
    }
    if (part.length) parts.push(part);
    return parts;
  }
  function draw(body,st) {
    const view = st.legacyView ||= {index:0,doc:docParts(st.M)};
    const items = view.doc;
    const el = elem("section","lo-view");
    el.style.setProperty("--lo-size", String(st.zoom));
    const bar = elem("nav","lo-toolbar");
    bar.setAttribute("aria-label",uiTextLegacyOffice("Части документа", "Document sections"));
    const previous = button("←",uiTextLegacyOffice("Предыдущий фрагмент", "Previous excerpt"));
    const next = button("→",uiTextLegacyOffice("Следующий фрагмент", "Next excerpt"));
    const count = elem("span","lo-count");
    const selector = elem("select","select input sm lock-ok lo-select");
    selector.setAttribute("aria-label",uiTextLegacyOffice("Перейти к фрагменту", "Go to excerpt"));
    items.forEach((v,i) => {
      const opt = elem("option","",uiTextLegacyOffice("Фрагмент ", "Excerpt ")+(i+1));
      opt.value = String(i); selector.append(opt);
    });
    const deck = elem("div","lo-pages");
    deck.append(previous,selector,next);
    const target = elem("div","lo-target");
    bar.append(deck,count);
    el.append(bar,target);
    body.replaceChildren(el);
    function drawPart() {
      const index = view.index, item = items[index];
      selector.value = String(index);
      previous.disabled = !index;
      next.disabled = index+1 >= items.length;
      count.textContent = items.length>1 ? (index+1)+" / "+items.length+uiTextLegacyOffice(" · по объёму текста", " · by text length") : "";
      bar.hidden = items.length<=1;
      target.replaceChildren();
      const page = elem("article","lo-paper dv-page");
      page.setAttribute("aria-label",uiTextLegacyOffice("Текст документа", "Document text"));
      for (const block of item || []) {
        if(typeof block==="string"){page.append(elem("p","lo-para",block));continue;}
        const wrap=elem("div","lo-table-wrap"), table=elem("table","lo-table"), rows=elem("tbody");
        table.setAttribute("aria-label",uiTextLegacyOffice("Таблица документа Word","Word document table"));
        for(const cells of block.rows){const tr=elem("tr");for(const value of cells)tr.append(elem("td","",value));rows.append(tr);}
        table.append(rows);wrap.append(table);page.append(wrap);
      }
      if (!item?.some(p=>typeof p==="string"?p.trim():p.rows?.length)) page.append(elem("p","muted",uiTextLegacyOffice("Текста в документе не найдено.", "No text found in the document.")));
      target.append(page);
    }
    function go(i) {
      if (!Number.isInteger(i) || i < 0 || i >= items.length) return;
      const focused = document.activeElement;
      view.index = i; drawPart(); body.scrollTop = 0;
      if (focused?.disabled) selector.focus({preventScroll:true});
    }
    previous.onclick = () => go(view.index-1);
    next.onclick = () => go(view.index+1);
    selector.onchange = () => go(Number(selector.value));
    drawPart();
  }
  return {active,label,draw};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextLegacyOffice(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
