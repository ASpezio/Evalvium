"use strict";

// Анализируем только модель просмотрщика. Здесь нет вычислителя формул:
// никаких макросов, переходов по ссылкам, сетевых запросов или записи книги.
const ExcelReview = (() => {
  const maxRows = 3000, maxCols = 150; // X_MAX_ROWS, X_MAX_COLS в docview.rs
  const toKey = ({r,c}) => (r - 1) * maxCols + c;
  const fromKey = key => xlRef(key % maxCols, 1 + Math.floor(key / maxCols));
  const short = (value, n = 64) => value.length <= n ? value : value.slice(0,n) + "…";
  const sheetKey = name => name.normalize("NFC").toLowerCase();
  function findSheet(book,name) {
    const key = sheetKey(name);
    let at = -1;
    for (let i=0; i<book.sheets.length; i++) {
      if (sheetKey(book.sheets[i].name) !== key) continue;
      if (at >= 0) return -1; // неоднозначное имя, не угадываем
      at = i;
    }
    return at;
  }

  function area(text) {
    const m = /^\s*(\$?[a-z]{1,3}\$?[1-9]\d{0,6})(?:\s*:\s*(\$?[a-z]{1,3}\$?[1-9]\d{0,6}))?\s*$/i.exec(text);
    if (!m) return null;
    const a=xlPos(m[1].replaceAll("$","")), b=m[2] ? xlPos(m[2].replaceAll("$","")) : a;
    if (Math.max(a.c,b.c)>=16384 || Math.max(a.r,b.r)>1048576) return null;
    return { top:Math.min(a.r,b.r), bottom:Math.max(a.r,b.r), left:Math.min(a.c,b.c), right:Math.max(a.c,b.c) };
  }

  // У формулы массива (и таблицы подстановки) запись <f> часто есть только
  // у верхней левой ячейки, остальные числа — результаты, а не константы.
  const arrayMaps = new WeakMap(), unknownArray=0xffffffff;
  function arrayMap(sheet) {
    if (!sheet.arrays?.length) return null;
    if (arrayMaps.has(sheet)) return arrayMaps.get(sheet);
    const rows=Math.min(maxRows,sheet.rows);
    const bits = new Uint32Array(rows * maxCols);
    let budget = bits.length * 2;
    for (const ref of sheet.arrays) {
      const box = area(ref);
      if (!box) { bits.fill(unknownArray); break; }
      const {top,left}=box, right=Math.min(box.right,maxCols-1), bottom=Math.min(box.bottom,rows);
      if (bottom < top || right < left) continue;
      budget -= (bottom-top+1)*(right-left+1);
      if (budget < 0) { bits.fill(unknownArray); break; }
      for (let r=top; r<=bottom; r++) bits.fill(toKey({r:top,c:left})+1,(r-1)*maxCols+left,(r-1)*maxCols+right+1);
    }
    arrayMaps.set(sheet,bits);
    return bits;
  }

  // Только прямые A1-ссылки, включая абсолютные адреса, диапазоны и имена
  // листов с экранированным апострофом. Не выдаём содержимое строк за ссылки.
  function sources(book, index, formula) {
    const refs=[], seen=new Set(), ranges=[];
    let scanned=0;
    let limited=false, unknown=false;
    const text=formula.slice(0,16384).replace(/"(?:[^"]|"")*(?:"|$)/g, '""');
    if (/[\[\]]/.test(text)) return {refs,note:uiTextExcelReview("Внешние и структурированные ссылки не раскрываются.", "External and structured references are not expanded.")};
    if (text.includes("#ССЫЛКА!") || text.includes("#REF!")) unknown=true;
    const token=/(?:^|[=+\-*/^&<>,:;%(\s@])(?:'((?:[^']|'')+)'!|([\p{L}\d_.]+)!)?(\$?[a-z]{1,3}\$?[1-9]\d{0,6}(?:\s*:\s*\$?[a-z]{1,3}\$?[1-9]\d{0,6})?)(?![\p{L}\d_.$!:]|\s*\()/giu;
    for (const match of text.matchAll(token)) {
      if (++scanned>64) { limited=true; break; }
      if (match[0][0] === ":") { unknown = true; continue; } // не интерпретируем 3D-ссылки
      const name = match[1]?.replaceAll("''","'") ?? match[2];
      const i = name == null ? index : findSheet(book,name);
      const box = area(match[3]);
      if (i<0 || !box) { unknown=true; continue; }
      if (refs.length===12 || ranges.length===12) { limited=true; break; }
      const {top,bottom,left,right}=box;
      if (top!==bottom || left!==right) ranges.push(match[3].replaceAll("$",""));
      let examined=0;
      next: for (let r=top; r<=bottom; r++) for (let c=left; c<=right; c++) {
        if (++examined>24 || refs.length===12) { limited=true; break next; }
        const ref=xlRef(c,r), key=i+":"+ref;
        if (!seen.has(key)) {
          refs.push({i,ref,c,r,label:(i===index?"":book.sheets[i].name+"!")+ref});
          seen.add(key);
        }
      }
    }
    const note = [limited || formula.length>16384 ? uiTextExcelReview("Показаны первые ссылки.", "Showing the first references.") : "",
      unknown ? uiTextExcelReview("Часть ссылок не распознана.", "Some references were not recognized.") : "",
      !refs.length && !unknown ? uiTextExcelReview("Прямых ссылок A1 не найдено.", "No direct A1 references found.") : ""].filter(Boolean).join(" ");
    return {refs,ranges,note};
  }

  const formulaText = cell => cell?.f && cell.raw?.startsWith("=") ? cell.raw : "";
  const result = cell => cell?.v ?? "";
  const display = cell => result(cell) || formulaText(cell) || (cell?.f ? "ƒx" : "");
  const hasNumber = cell => Number.isFinite(cell?.num);
  const numberText = cell => String(cell.num).replace(".",",");
  function inspect(book,index,ref,{drafts,go,back}={}) {
    const sheet=book.sheets[index], cell=sheet.cells[ref], draft=drafts?.[index]?.[ref];
    const raw = draft ?? formulaText(cell);
    const isFormula=draft!=null ? draft.startsWith("=") : !!cell?.f;
    const spill=arrayMap(sheet)?.[toKey(xlPos(ref))];
    const value = draft ?? result(cell);
    const kind = draft != null ? uiTextExcelReview("Правка", "Edit") : spill===unknownArray ? uiTextExcelReview("Значение", "Value") : spill ? uiTextExcelReview("Результат массива", "Array result") :
      !value ? uiTextExcelReview("Пустая ячейка", "Empty cell") : hasNumber(cell) ? uiTextExcelReview("Число", "Number") :
      ({boolean:uiTextExcelReview("Логическое значение", "Boolean"),error:uiTextExcelReview("Ошибка Excel", "Excel error"),date:uiTextExcelReview("Дата", "Date")})[cell.valueType] || uiTextExcelReview("Текст", "Text");
    const text = v => `<span class="xr-text" title="${esc(short(v,800))}">${esc(short(v,160))}</span>`;
    const parts = back ? [`<button type="button" class="btn sm" data-xr-back>${uiTextExcelReview("← Назад", "← Back")}</button>`] : [];
    if (!go) parts.push(`<b>${ref}</b>`);
    if (isFormula) {
      parts.push(`<strong>${cell?.shared && draft==null ? uiTextExcelReview("Общая формула", "Shared formula") : uiTextExcelReview("Формула", "Formula")}</strong>`);
      if (!go || !raw) parts.push(`<code>${esc(raw || uiTextExcelReview("Текст формулы недоступен", "Formula text unavailable"))}</code>`);
      parts.push(draft!=null ? uiTextExcelReview("Правка без пересчёта", "Edited without recalculation") :
        value ? uiTextExcelReview("Сохранённый результат: ", "Cached result: ") + text(value) : uiTextExcelReview("Нет сохранённого результата", "No cached result"));
    } else {
      parts.push(`<strong>${kind}</strong>`);
      if (value) parts.push(text(value));
      if (spill && spill!==unknownArray && draft==null) {
        const anchor=fromKey(spill-1), expr=formulaText(sheet.cells[anchor]);
        if (expr) parts.push(uiTextExcelReview("Источник: ", "Source: ")+text(anchor+" · "+expr));
      }
    }
    if (draft==null && hasNumber(cell) && numberText(cell)!==value) parts.push(uiTextExcelReview("Исходное число: ", "Original number: ")+text(numberText(cell)));
    if (isFormula && raw) {
      const {refs,ranges,note}=sources(book,index,raw);
      if (refs.length) parts.push(uiTextExcelReview("Источники", "Sources")+(ranges?.length?" ("+esc(ranges.join(", "))+")":"")+":");
      for (const {i,ref:addr,c,r,label} of refs) {
        const sh=book.sheets[i], source=sh.cells[addr];
        const outside=r>maxRows || c>=maxCols;
        const val=outside ? uiTextExcelReview("за пределами просмотра", "outside preview") :
          (drafts?.[i]?.[addr] ?? display(source)) || uiTextExcelReview("пусто", "empty");
        const caption=esc(short(label,65)+" · "+short(val,42));
        const title=esc(short(label+" · "+val,400));
        parts.push(go && !outside && r<=sh.rows && c<sh.cols && sh.heights[r]!==0 ?
          `<button type="button" class="xr-source" title="${title}" data-xr-sheet="${i}" data-xr-ref="${addr}">${caption}</button>` :
          `<span class="xr-source" title="${title}">${caption}</span>`);
      }
      if (note) parts.push(note);
    }
    return parts.join(" ");
  }

  function attach(body,st,drawSheet,attachOriginal) {
    const bar=$(".dv-fbar",body);
    bar.insertAdjacentHTML("beforeend",`<button type="button" class="btn sm lock-ok" id="xlCompare">${uiTextExcelReview("Сравнить Excel", "Compare Excel files")}</button>`);
    bar.insertAdjacentHTML("afterend",'<div class="xr-inspector" aria-live="polite"></div>');
    const info=$(".xr-inspector",body), history=(st.xlHistory ||= []);
    $("#xlCompare",bar).onclick = () => {
      if (Object.values(st.cells).some(ch=>Object.keys(ch).length))
        return toast(uiTextExcelReview("Сначала сохраните правки или откройте копию: сравниваются файлы с диска.", "Save your edits first or open a copy: the comparison uses files on disk."));
      openCompare(st.M,st.sheet,attachOriginal);
    };
    info.onclick = e => {
      const btn=e.target.closest("button");
      if (!btn) return;
      let target;
      if (btn.hasAttribute("data-xr-back")) target=history.pop();
      else if (btn.dataset.xrRef) {
        history.push({sheet:st.sheet,ref:st.sel});
        if (history.length>24) history.shift();
        target={sheet:+btn.dataset.xrSheet,ref:btn.dataset.xrRef};
      }
      if (!target || !st.M.sheets[target.sheet]) return;
      st.sheet=target.sheet;
      st.sel=target.ref;
      const sh=st.M.sheets[st.sheet];
      st.rowsShown=Math.min(sh.rows,Math.max(400,xlPos(st.sel).r));
      drawSheet();
      if (!$(".dv-grid td.on",body)) {
        const panel=$(".xr-inspector",body);
        panel.innerHTML=(history.length?`<button type="button" class="btn sm" data-xr-back>${uiTextExcelReview("← Назад", "← Back")}</button> `:"")+
          esc(st.sel)+uiTextExcelReview(" скрыта или входит в объединённую область.", " is hidden or belongs to a merged range.");
        st.sel=null;
      }
    };
    return ref => { info.innerHTML=inspect(st.M,st.sheet,ref,{drafts:st.cells,go:true,back:history.length>0}); };
  }

  const labels = () => ([uiTextExcelReview("Совпадает", "Match"), uiTextExcelReview("Разные значения", "Different values"), uiTextExcelReview("Разные формулы", "Different formulas"), uiTextExcelReview("Число вместо формулы из эталона", "Number instead of reference formula"),
    uiTextExcelReview("Нет в работе", "Missing from submission"), uiTextExcelReview("Нет в эталоне", "Missing from reference"), uiTextExcelReview("Разные типы ячеек", "Different cell types"), uiTextExcelReview("Разные сохранённые результаты", "Different cached results"),
    uiTextExcelReview("Разные типы значений", "Different value types"), uiTextExcelReview("Нельзя сверить текст формулы", "Cannot compare formula text"), uiTextExcelReview("В одной из книг нет сохранённого результата", "One workbook has no cached result")]);
  function difference(a,b,array) {
    const blank=c=>!c?.f && !result(c) && !hasNumber(c);
    if (blank(a)) return blank(b) ? 0 : 5;
    if (blank(b)) return 4;
    if (a.f && !b.f && hasNumber(b) && !array && formulaText(a)) return 3;
    if (!!a.f !== !!b.f) return 6;
    if (a.f && (!formulaText(a) || !formulaText(b))) return 9;
    if (a.f && a.raw !== b.raw) return 2;
    if (a.f && !!result(a)!==!!result(b)) return 10;
    if (a.valueType!==b.valueType || hasNumber(a)!==hasNumber(b)) return a.f ? 7 : 8;
    if (hasNumber(a) ? a.num!==b.num : result(a)!==result(b)) return a.f ? 7 : 1;
    return 0;
  }
  function differences(a,b,box) {
    const flags=new Uint8Array(maxRows*maxCols), keys=[], arrays=arrayMap(b);
    let numbers=0;
    for (const sheet of [a,b]) {
      for (const addr in sheet.cells) {
        if (sheet===b && Object.hasOwn(a.cells,addr)) continue;
        const p=xlPos(addr);
        if (p.r<box.top || p.r>box.bottom || p.c<box.left || p.c>box.right) continue;
        const k=toKey(p);
        const reason=difference(a.cells[addr],b.cells[addr],arrays?.[k]);
        if (reason) { flags[k]=reason; keys.push(k); if(reason===3) numbers++; }
      }
    }
    keys.sort((x,y)=>x-y);
    return {flags,keys,numbers};
  }

  // У обоих листов одно адресное пространство и одинаковая геометрия, даже
  // при разных ширинах колонок, объединениях и скрытых строках оригиналов.
  // В DOM попадает только окно просмотра с небольшим запасом по краям.
  function mountGrid(panes,books,indices,box,diff,modal) {
    const sheets=books.map((book,i)=>book.sheets[indices[i]]);
    const rows=Math.min(maxRows,Math.max(box.bottom,...sheets.map(s=>s.rows)));
    const cols=Math.min(maxCols,Math.max(box.right+1,...sheets.map(s=>s.cols)));
    const rowH=30, colW=132, gutter=48;
    const grids=panes.map(p=>$(".xr-scroll",p));
    const formulas=$("#xrFormulas",modal), status=$("#xrCurrent",modal);
    const prev=$("#xrPrev",modal), next=$("#xrNext",modal), numbers=$("#xrNumbers",modal);
    const [left,right]=grids;
    // scroll публикуется асинхронно. Запоздалое событие из второй панели
    // не должно отменять уже начавшееся движение в первой.
    const expected=new WeakMap();
    function position(g) { return g.scrollLeft+":"+g.scrollTop; }
    let selected="", frame=0;
    for (const grid of grids) {
      grid.setAttribute("aria-rowcount", rows);
      grid.setAttribute("aria-colcount", cols);
      grid.innerHTML=`<div class="xr-canvas" style="width:${cols*colW+gutter}px;height:${(rows+1)*rowH}px;--xr-h:${rowH}px;--xr-w:${colW}px;--xr-g:${gutter}px">
        <div class="xr-data"></div><div class="xr-columns"></div><div class="xr-rows"></div><div class="xr-corner"></div></div>`;
    }
    const last=["",""];
    function paint(force=false) {
      const differenceLabels=labels();
      grids.forEach((g,i)=>{
        const x=g.scrollLeft, y=g.scrollTop;
        const x0=Math.max(0,Math.floor(x/colW)-2), y0=Math.max(1,Math.floor(y/rowH)-1);
        const x1=Math.min(cols,Math.ceil((x+g.clientWidth)/colW)+2);
        const y1=Math.min(rows,Math.ceil((y+g.clientHeight)/rowH)+2);
        const head=$(".xr-columns",g), side=$(".xr-rows",g), data=$(".xr-data",g);
        head.style.transform=`translate(${gutter+x0*colW}px,${y}px)`;
        side.style.transform=`translate(${x}px,${y0*rowH}px)`;
        $(".xr-corner",g).style.transform=`translate(${x}px,${y}px)`;
        const stamp=[x0,y0,x1,y1].join("/");
        if (!force && stamp===last[i]) return;
        last[i]=stamp;
        let cells="", labelsX="", labelsY="";
        for (let c=x0;c<x1;c++) {
          const hidden=sheets[i].widths[c]===0;
          labelsX+=`<span role="columnheader">${xlCol(c)}${hidden?uiTextExcelReview(" · скрыт", " · hidden"):""}</span>`;
        }
        for (let r=y0;r<=y1;r++) {
          const hidden=sheets[i].heights[r]===0;
          labelsY+=`<span role="rowheader"${hidden?uiTextExcelReview(' title="Скрытая строка"', " title=\"Hidden row\""):""}>${r}${hidden?"*":""}</span>`;
          cells+=`<div role="row" aria-rowindex="${r}">`;
          for (let c=x0;c<x1;c++) {
            const ref=xlRef(c,r), cell=sheets[i].cells[ref];
            const reason=diff.flags[toKey({c,r})];
            const value=(formulas.checked && formulaText(cell)) || display(cell);
            const marker=reason===3 ? "!" : reason ? "≠" : "";
            const title=[ref, reason ? differenceLabels[reason] : "", cell?.f?uiTextExcelReview("Формула", "Formula"):"", short(value,360)].filter(Boolean).join(" · ");
            cells+=`<span role="gridcell" data-xr-cell="${ref}" aria-colindex="${c+1}" aria-selected="${ref===selected}"
              class="xr-cell${reason?" xr-diff":""}${reason===3?" xr-replaced":""}" title="${esc(title)}" aria-label="${esc(title)}">${marker?`<b>${marker}</b>`:""}${cell?.f?'<i>ƒx</i>':""}${esc(short(value,100))}</span>`;
          }
          cells+="</div>";
        }
        data.style.transform=`translate(${gutter+x0*colW}px,${y0*rowH}px)`;
        head.innerHTML=labelsX;
        side.innerHTML=labelsY;
        data.innerHTML=cells;
      });
    }
    function sync(source,programmatic=false) {
      if (!programmatic && expected.get(source)===position(source)) return;
      expected.set(source,position(source));
      const other=source===left ? right : left;
      if (Math.abs(source.scrollTop-other.scrollTop)>.5) other.scrollTop=source.scrollTop;
      if (Math.abs(source.scrollLeft-other.scrollLeft)>.5) other.scrollLeft=source.scrollLeft;
      expected.set(other,position(other));
      if (!frame) frame=requestAnimationFrame(()=>{frame=0;paint();});
    }
    function select(ref,jump=true) {
      const {r,c}=xlPos(ref);
      selected=ref;
      const reason=diff.flags[toKey({r,c})];
      const inRange=r>=box.top && r<=box.bottom && c>=box.left && c<=box.right;
      status.textContent=ref+" · "+(inRange?labels()[reason]:uiTextExcelReview("вне диапазона сравнения", "outside comparison range"));
      status.classList.toggle("xr-warn",reason===3);
      if (jump) {
        const x=c*colW, y=(r-1)*rowH;
        if (x<left.scrollLeft || x+colW+gutter>left.scrollLeft+left.clientWidth) left.scrollLeft=Math.max(0,x-colW,Math.min(x,x+colW+gutter-left.clientWidth));
        if (y<left.scrollTop || y+2*rowH>left.scrollTop+left.clientHeight) left.scrollTop=Math.max(0,y-rowH*2,Math.min(y,y+2*rowH-left.clientHeight));
        sync(left,true);
      }
      panes.forEach((pane,i)=>{
        const detail=$(".xr-detail",pane);
        detail.innerHTML=inspect(books[i],indices[i],ref);
        detail.scrollTop=0;
      });
      paint(true);
    }
    function change(offset,substitutions=false) {
      const key=toKey(xlPos(selected)), keys=diff.keys;
      if (!keys.length) return;
      let lo=0, hi=keys.length;
      while (lo<hi) {
        const mid=(lo+hi)>>1;
        if (keys[mid]<key || (keys[mid]===key && offset>0)) lo=mid+1; else hi=mid;
      }
      let i=lo+(offset<0?-1:0);
      for (let step=0;step<keys.length;step++,i+=offset) {
        const k=keys[(i+keys.length)%keys.length];
        if (!substitutions || diff.flags[k]===3) return select(fromKey(k));
      }
    }
    for (const g of grids) {
      g.onscroll=()=>sync(g);
      g.onclick=e=>{
        const target=e.target.closest("[data-xr-cell]");
        if (target) { g.focus({preventScroll:true}); select(target.dataset.xrCell,false); }
      };
      g.onkeydown=e=>{
        const p=xlPos(selected);
        if (e.key==="ArrowLeft") p.c--;
        else if (e.key==="ArrowRight") p.c++;
        else if (e.key==="ArrowUp") p.r--;
        else if (e.key==="ArrowDown") p.r++;
        else return;
        e.preventDefault();
        select(xlRef(Math.max(0,Math.min(cols-1,p.c)),Math.max(1,Math.min(rows,p.r))));
      };
    }
    formulas.onchange=()=>paint(true);
    prev.onclick=()=>change(-1); next.onclick=()=>change(1);
    numbers.onclick=()=>change(1,true);
    prev.disabled=next.disabled=!diff.keys.length;
    numbers.disabled=!diff.numbers;
    numbers.textContent=uiTextExcelReview("Числа вместо формул: ", "Numbers replacing formulas: ")+diff.numbers;
    select(diff.keys.length ? fromKey(diff.keys[0]) : xlRef(box.left,box.top));
    let width=left.clientWidth, height=left.clientHeight;
    const observer=new ResizeObserver(()=>{
      if (!modal.isConnected || (width===left.clientWidth && height===left.clientHeight)) return;
      const {r,c}=xlPos(selected);
      const oldX=c*colW-left.scrollLeft, oldY=(r-1)*rowH-left.scrollTop;
      const visible=oldX>=0 && oldX+colW+gutter<=width && oldY>=0 && oldY+2*rowH<=height;
      width=left.clientWidth; height=left.clientHeight;
      if (visible) select(selected);
      else { sync(left,true); paint(true); }
    });
    grids.forEach(g=>observer.observe(g));
    return ()=>{
      observer.disconnect();
      cancelAnimationFrame(frame);
      formulas.onchange=prev.onclick=next.onclick=numbers.onclick=null;
      for (const g of grids) {
        g.onscroll=g.onclick=g.onkeydown=null;
        g.replaceChildren();
      }
    };
  }

  function openCompare(opened,index,attachOriginal) {
    const fromTask=opened.task && !opened.work;
    const books=fromTask ? [opened,null] : [null,opened];
    const titles=[uiTextExcelReview("Эталон", "Reference"),uiTextExcelReview("Работа", "Submission")];
    const previous=document.activeElement, modal=document.createElement("div");
    modal.className="modal-veil xr-veil on";
    modal.innerHTML=`<section class="modal xr-modal" role="dialog" aria-modal="true" aria-labelledby="xrTitle">
      <div class="xr-header"><h2 id="xrTitle">${uiTextExcelReview("Сравнение Excel", "Excel comparison")}</h2><span class="small muted">${uiTextExcelReview("Только чтение · Синхронная прокрутка", "Read only · Synchronized scrolling")}</span>
        <button type="button" class="btn sm" id="xrClose">${uiTextExcelReview("Закрыть", "Close")}</button></div>
      <div class="xr-options">
        <label>${uiTextExcelReview("Диапазон", "Range")} <input class="input sm" id="xrRange" maxlength="28" placeholder="${uiTextExcelReview("Весь лист", "Entire sheet")}" spellcheck="false" aria-describedby="xrHint"></label>
        <button class="btn sm primary" type="button" id="xrApply">${uiTextExcelReview("Сравнить", "Compare")}</button>
        <label><input class="cbx" type="checkbox" id="xrFormulas"> ${uiTextExcelReview("Показывать формулы", "Show formulas")}</label>
        <label><input class="cbx" type="checkbox" id="xrManual"> ${uiTextExcelReview("Выбрать разные листы", "Choose different sheets")}</label>
      </div>
      <div class="xr-stage">${titles.map((title,i)=>`<section class="xr-pane" aria-label="${title}">
        <div class="xr-files"><b>${title}</b><span class="xr-name"></span>
          <button type="button" class="btn sm" id="xrFile${i}">${uiTextExcelReview("Выбрать файл", "Choose file")}</button>
          <div class="office-original-action xr-original"></div></div>
        <label class="xr-sheet">${uiTextExcelReview("Лист", "Sheet")} <select class="select input sm" id="xrSheet${i}"></select></label>
        <div class="xr-scroll" tabindex="0" role="grid" aria-label="${title} ${uiTextExcelReview("· ячейки", "· cells")}"></div>
        <div class="xr-detail" tabindex="0"></div>
      </section>`).join("")}</div>
      <p class="xr-notice" id="xrNotice" role="status"></p>
      <div class="xr-footer">
        <strong id="xrSummary"></strong>
        <button type="button" class="btn sm" id="xrPrev" title="${uiTextExcelReview("Предыдущее отличие", "Previous difference")}" aria-label="${uiTextExcelReview("Предыдущее отличие", "Previous difference")}">↑</button>
        <button type="button" class="btn sm" id="xrNext" title="${uiTextExcelReview("Следующее отличие", "Next difference")}" aria-label="${uiTextExcelReview("Следующее отличие", "Next difference")}">↓</button>
        <button type="button" class="btn sm" id="xrNumbers" title="${uiTextExcelReview("К следующему числу вместо формулы", "Next number replacing a formula")}">${uiTextExcelReview("Числа вместо формул", "Numbers replacing formulas")}</button>
        <span id="xrCurrent" aria-live="polite"></span>
      </div>
      <div id="xrHint" class="small muted">${uiTextExcelReview("Диапазон: например, B2:F20. Сравниваются значения, текст формул и сохранённые результаты, без пересчёта и оформления. Скрытые строки (*) и столбцы раскрыты.", "Example range: B2:F20. Compares values, formula text and cached results without recalculation or formatting. Hidden rows (*) and columns are expanded.")}</div>
    </section>`;
    document.body.append(modal);
    const get=sel=>$(sel,modal);
    const panes=$$(".xr-pane",modal), range=get("#xrRange"), notice=get("#xrNotice");
    const selectors=panes.map(p=>$("select",p)), manual=get("#xrManual");
    const buttons=panes.map(p=>$("button",p));
    let stop, lastSide=fromTask?0:1;
    const close=()=>{
      stop?.();
      window.removeEventListener("keydown",key,true);
      modal.remove();
      previous?.focus({preventScroll:true});
    };
    function key(e) {
      if (modal.inert || document.querySelector(".ask-veil:not([inert])")) return;
      if (e.key==="Escape") { e.preventDefault(); e.stopPropagation(); close(); }
      if ((e.ctrlKey || e.metaKey) && /^(s|ы)$/i.test(e.key)) { e.stopPropagation(); e.preventDefault(); }
      if (e.key!=="Tab") return;
      const targets=$$('button:enabled,input:enabled,select:enabled,[tabindex="0"]',modal);
      const first=targets[0], last=targets.at(-1);
      if (e.shiftKey && e.target===first) { e.preventDefault(); last.focus(); }
      if (!e.shiftKey && e.target===last) { e.preventDefault(); first.focus(); }
    }
    get("#xrClose").onclick=close;
    modal.onmousedown=e=>{ if (e.target===modal) close(); };
    window.addEventListener("keydown",key,true);

    function clear(message="") {
      stop?.(); stop=null;
      notice.textContent=message;
      get("#xrCurrent").textContent="";
      get("#xrSummary").textContent="";
      get("#xrPrev").disabled=get("#xrNext").disabled=get("#xrNumbers").disabled=true;
      get("#xrNumbers").textContent=uiTextExcelReview("Числа вместо формул", "Numbers replacing formulas");
      for (const pane of panes) {
        $(".xr-detail",pane).replaceChildren();
        $(".xr-scroll",pane).tabIndex=-1;
      }
    }
    function refresh() {
      clear();
      range.removeAttribute("aria-invalid");
      if (!books[0] || !books[1]) return clear(books[0] ? uiTextExcelReview("Выберите файл работы справа.", "Select the submission file on the right.") : uiTextExcelReview("Выберите файл эталона слева.", "Select the reference file on the left."));
      const indices=selectors.map(s=>+s.value);
      if (indices.includes(-1)) return clear(manual.checked ? uiTextExcelReview("Выберите лист в каждой книге.", "Choose a sheet in each workbook.") :
        uiTextExcelReview("Однозначного совпадения по имени нет. Выберите другой лист или отметьте «Выбрать разные листы» и укажите пару вручную.", "No unique match by name. Choose another sheet or enable Choose different sheets and select the pair manually."));
      const [a,b]=books.map((book,i)=>book.sheets[indices[i]]);
      const box=range.value.trim() ? area(range.value) :
        {top:1,left:0,bottom:Math.max(a.rows,b.rows),right:Math.max(a.cols,b.cols)-1};
      if (!box || box.bottom>maxRows || box.right>=maxCols) {
        range.setAttribute("aria-invalid","true");
        return clear(uiTextExcelReview("Укажите ячейку или прямоугольный диапазон от A1 до ", "Enter a cell or rectangular range from A1 to ")+xlRef(maxCols-1,maxRows)+uiTextExcelReview(", например B2:D12.", ", e.g. B2:D12."));
      }
      if (a.truncated || b.truncated) notice.textContent=uiTextExcelReview("Сравниваем только область просмотра до ", "Preview comparison stops at ")+xlRef(maxCols-1,maxRows)+uiTextExcelReview(". В книге есть данные за её пределами.", ". The workbook contains data beyond this limit.");
      const diff=differences(a,b,box);
      get("#xrSummary").textContent=uiTextExcelReview("Отличий: ", "Differences: ")+diff.keys.length;
      for (const pane of panes) $(".xr-scroll",pane).tabIndex=0;
      stop=mountGrid(panes,books,indices,box,diff,modal);
    }
    function align(i) {
      const other=1-i;
      const sheet=books[i]?.sheets[+selectors[i].value];
      if (!sheet) return refresh();
      lastSide=i;
      if (!manual.checked && books[other]) selectors[other].value=String(findSheet(books[other],sheet.name));
      refresh();
    }
    manual.onchange=()=>align(lastSide);
    range.oninput=()=>{ range.removeAttribute("aria-invalid"); clear(uiTextExcelReview("Нажмите «Сравнить» или Enter, чтобы применить диапазон.", "Click Compare or press Enter to apply the range.")); };
    range.onkeydown=e=>{ if(e.key==="Enter") { e.preventDefault(); refresh(); } };
    get("#xrApply").onclick=refresh;

    function showFile(i,chosen) {
      const book=books[i], select=selectors[i], label=$(".xr-name",panes[i]);
      const name=window.BlindReview?.active() ? uiTextExcelReview("Файл выбран", "File selected") : book?.name || uiTextExcelReview("Книга Excel", "Excel workbook");
      label.textContent=book ? name : uiTextExcelReview("Нет файла", "No file");
      label.title=label.textContent;
      const original=$(".xr-original",panes[i]); original.replaceChildren();
      if (book && attachOriginal) attachOriginal(original,book,()=>modal.isConnected && book===books[i]);
      buttons[i].textContent=book ? uiTextExcelReview("Изменить", "Edit") : uiTextExcelReview("Выбрать файл", "Choose file");
      select.innerHTML=`<option disabled value="-1">${uiTextExcelReview("Нет пары", "No match")}</option>`+(book?.sheets || []).map((s,k)=>
        `<option value="${k}">${esc(s.name)}${s.hidden?uiTextExcelReview(" (скрыт)", " (hidden)"):""}</option>`).join("");
      select.disabled=!book;
      select.value=String(book ? chosen : -1);
      select.onchange=()=>align(i);
    }
    for (const i of [0,1]) {
      showFile(i,index);
      buttons[i].onclick=async()=>{
        const other=1-i;
        try {
          buttons.forEach(b=>b.disabled=true);
          const [path]=await pickFiles({multiple:false,title:titles[i]+" · Excel",
            only:[{name:uiTextExcelReview("Книга Excel", "Excel workbook"),extensions:["xlsx","xlsm","xltx"]}]});
          if (!path || !modal.isConnected) return;
          if (!/\.(xlsx|xlsm|xltx)$/i.test(path)) throw Error(uiTextExcelReview("Выберите .xlsx, .xlsm или .xltx.", "Choose an .xlsx, .xlsm or .xltx file."));
          if (path===books[other]?.path) throw Error(uiTextExcelReview("Выберите другую книгу: этот файл уже открыт в соседней панели.", "Choose another workbook: this file is already open in the other panel."));
          buttons[i].textContent=uiTextExcelReview("Читаю книгу…", "Reading workbook…");
          buttons[i].setAttribute("aria-busy","true");
          const book=await api("doc_view",{path});
          if (!modal.isConnected) return;
          if (book.kind!=="xlsx" || !book.sheets?.length) throw Error(uiTextExcelReview("В этой книге нет доступных листов.", "No sheets available in this workbook."));
          books[i]=book;
          showFile(i,0);
          align(books[other] && +selectors[other].value>=0 ? other : i);
        } catch(e) {
          if (modal.isConnected) notice.textContent=uiTextExcelReview("Не удалось выбрать книгу. ", "Could not select the workbook. ")+(window.BlindReview?.active() ? uiTextExcelReview("Проверьте файл Excel.", "Check the Excel file.") : String(e));
        } finally {
          buttons[i].removeAttribute("aria-busy");
          buttons[i].textContent=books[i] ? uiTextExcelReview("Изменить", "Edit") : uiTextExcelReview("Выбрать файл", "Choose file");
          buttons.forEach(b=>b.disabled=false);
        }
      };
    }
    refresh();
    buttons[1-lastSide].focus();
  }
  return {attach};
})();

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextExcelReview(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
