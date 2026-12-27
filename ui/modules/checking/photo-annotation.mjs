/* Teacher-only markup. It is never persisted in a submission, OCR cache,
   grading payload, or application profile. Only an explicit PNG export/copy
   flattens the in-memory vector marks onto the loaded photograph. */
const T=(ru,en)=>typeof PVI18n==="undefined"?ru:PVI18n.t(ru,en);
const MAX_SIDE=4096,MAX_PIXELS=12_000_000,MAX_BYTES=16*1024*1024,MAX_MARKS=200,MAX_POINTS=1600,MAX_HISTORY=100;
const clamp=(v,lo,hi)=>Math.max(lo,Math.min(hi,v));
const icon=(body)=>`<svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
const tools=[
 ['pen',icon('<path d="m4 20 4-1 12-12-3-3L5 16zM14 7l3 3"/>'),'Карандаш','Pen'],
 ['arrow',icon('<path d="M4 20 20 4m-9 0h9v9"/>'),'Стрелка','Arrow'],
 ['line',icon('<path d="M4 12h16"/>'),'Линия','Line'],
 ['rect',icon('<rect x="4" y="5" width="16" height="14" rx="1"/>'),'Прямоугольник','Rectangle'],
 ['ellipse',icon('<ellipse cx="12" cy="12" rx="9" ry="7"/>'),'Эллипс','Ellipse'],
 ['marker',icon('<path d="m6 15 9-9 5 5-9 9H5v-5zM12 9l5 5M3 22h12"/>'),'Маркер','Highlighter'],
 ['text',icon('<path d="M4 5h16M12 5v15M8 20h8"/>'),'Текст','Text'],
 ['pan',icon('<path d="M12 3v18M3 12h18M9 6l3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3"/>'),'Рука','Pan']
];
const colors=['#d92b39','#e09810','#267c48','#2947eb','#ffffff','#17191e'];
const dimensions=(w,h)=>{const scale=Math.min(1,MAX_SIDE/Math.max(w,h),Math.sqrt(MAX_PIXELS/(w*h)));return [Math.max(1,Math.floor(w*scale)),Math.max(1,Math.floor(h*scale))];};
// All marks live in the unrotated output coordinate system. Zoom is CSS-only.
export function annotationInverse(x,y,w,h,angle){switch(angle%4){case 1:return {x:y,y:h-x};case 2:return {x:w-x,y:h-y};case 3:return {x:w-y,y:x};default:return {x,y}}}
function transform(ctx,w,h,angle){switch(angle%4){case 1:ctx.translate(h,0);ctx.rotate(Math.PI/2);break;case 2:ctx.translate(w,h);ctx.rotate(Math.PI);break;case 3:ctx.translate(0,w);ctx.rotate(-Math.PI/2);break;}}
function drawMark(ctx,m,w,h){
  ctx.save();ctx.strokeStyle=m.color;ctx.fillStyle=m.color;ctx.lineWidth=m.width;ctx.lineCap='round';ctx.lineJoin='round';
  const a=m.points[0], b=m.points[m.points.length-1]; if(!a){ctx.restore();return;}
  if(m.kind==='text'){
    const n=parseInt(m.color.slice(1),16),l=.2126*(n>>16)+.7152*((n>>8)&255)+.0722*(n&255);
    ctx.font=`600 ${m.font}px Arial, sans-serif`;ctx.textBaseline='top';ctx.strokeStyle=l>155?'#17191e':'#ffffff';ctx.lineWidth=Math.max(1,m.font*.09);
    // The string is drawn as pixels, never HTML. Wrap without scaling glyphs.
    const lines=[];for(const row of m.text.split(/\r?\n/)){let line='';for(const ch of Array.from(row)){if(line&&ctx.measureText(line+ch).width>Math.max(m.font,w-a.x-2)){lines.push(line);line='';}line+=ch;}lines.push(line);}
    for(let i=0;i<lines.length&&a.y+i*m.font*1.25<h;i++){ctx.strokeText(lines[i],a.x,a.y+i*m.font*1.25);ctx.fillText(lines[i],a.x,a.y+i*m.font*1.25);}
  }else if(m.kind==='pen'||m.kind==='marker'){
    if(m.kind==='marker'){ctx.globalAlpha=.32;ctx.lineWidth=Math.max(9,m.width*4);ctx.lineCap='square';}
    ctx.beginPath();ctx.moveTo(a.x,a.y);for(const p of m.points.slice(1))ctx.lineTo(p.x,p.y);
    if(m.points.length===1){ctx.beginPath();ctx.arc(a.x,a.y,ctx.lineWidth/2,0,Math.PI*2);ctx.fill();}else ctx.stroke();
  }else if(b){
    const dx=b.x-a.x,dy=b.y-a.y;
    if(m.kind==='rect')ctx.strokeRect(Math.min(a.x,b.x),Math.min(a.y,b.y),Math.abs(dx),Math.abs(dy));
    else if(m.kind==='ellipse'&&Math.abs(dx)>0&&Math.abs(dy)>0){ctx.beginPath();ctx.ellipse((a.x+b.x)/2,(a.y+b.y)/2,Math.abs(dx)/2,Math.abs(dy)/2,0,0,Math.PI*2);ctx.stroke();}
    else if(m.kind==='line'||m.kind==='arrow'){
      ctx.beginPath();ctx.moveTo(a.x,a.y);ctx.lineTo(b.x,b.y);ctx.stroke();
      if(m.kind==='arrow'&&Math.hypot(dx,dy)>0){const t=Math.atan2(dy,dx),s=Math.min(Math.hypot(dx,dy)*.65,Math.max(12,m.width*4.2));ctx.beginPath();ctx.moveTo(b.x,b.y);ctx.lineTo(b.x-s*Math.cos(t-Math.PI/6),b.y-s*Math.sin(t-Math.PI/6));ctx.lineTo(b.x-s*Math.cos(t+Math.PI/6),b.y-s*Math.sin(t+Math.PI/6));ctx.closePath();ctx.fill();}
    }
  }ctx.restore();
}
const pngBlob=canvas=>new Promise((resolve,reject)=>canvas.toBlob(b=>b?resolve(b):reject(Error(T('Не удалось сформировать PNG.','Could not encode PNG.'))),'image/png'));
const blobUrl=blob=>new Promise((resolve,reject)=>{const reader=new FileReader();reader.onload=()=>resolve(String(reader.result));reader.onerror=()=>reject(Error(T('Не удалось прочитать PNG.','Could not read the PNG.')));reader.readAsDataURL(blob);});

export function createPhotoAnnotation({mountKeyboardDialog,askConfirm,pickSave,api,showSavedResult,toast,esc}){
  return function openPhotoAnnotation({image,pageNumber=1,rotation=0}){
    const sourceW=image instanceof HTMLCanvasElement?image.width:image?.naturalWidth,sourceH=image instanceof HTMLCanvasElement?image.height:image?.naturalHeight;
    if(document.querySelector('.pa-veil:not([inert])')||!sourceW||!sourceH)return;
    const [w,h]=dimensions(sourceW,sourceH),initialAngle=((Math.round(rotation/90)%4)+4)%4;
    const veil=document.createElement('div');veil.className='modal-veil pa-veil';
    veil.innerHTML=`<div class="modal pa-modal" role="dialog" aria-modal="true" aria-labelledby="paTitle">
      <header class="modal-head pa-head"><div><h2 id="paTitle">${T('Разметка фото','Image annotation')}</h2><p>${T('Только личные пометки. Ничего не отправляется ИИ, оригинал и оценки не меняются. Экспорт PNG — обычный файл вне защиты приложения.','Private markup only. Nothing is sent to AI; the original and grades stay unchanged. Exported PNG files are outside app protection.')}</p></div><button class="btn ghost sm" id="paClose" aria-label="${T('Закрыть','Close')}">×</button></header>
      <div class="pa-tools">
        <div class="pa-toolgroup" role="group" aria-label="${T('Инструменты рисования','Drawing tools')}">${tools.map(([id,icon,ru,en])=>`<button type="button" class="btn sm" data-pa-tool="${id}" aria-pressed="${id==='pen'}" title="${T(ru,en)}"><span aria-hidden="true">${icon}</span><span>${T(ru,en)}</span></button>`).join('')}</div>
        <div class="pa-options"><div class="pa-colors" role="group" aria-label="${T('Цвет разметки','Annotation color')}">${colors.map((c,i)=>`<button class="pa-swatch" type="button" style="--pa-color:${c}" data-pa-color="${c}" aria-label="${[T('Красный','Red'),T('Жёлтый','Yellow'),T('Зелёный','Green'),T('Синий','Blue'),T('Белый','White'),T('Чёрный','Black')][i]}" aria-pressed="${i===0}"></button>`).join('')}<label class="pa-colorlabel"><span>${T('Свой цвет','Custom color')}</span><input id="paColor" type="color" value="${colors[0]}"></label></div>
        <label class="pa-width"><span>${T('Толщина','Width')} <output id="paWidthValue">4 px</output></span><input id="paWidth" type="range" min="1" max="40" value="4" aria-label="${T('Толщина линии в пикселях','Line width in pixels')}"></label>
        <div class="pa-actions"><button class="btn sm" id="paUndo" aria-label="${T('Отменить действие','Undo action')}" title="Ctrl/⌘+Z" disabled>↶ ${T('Отменить','Undo')}</button><button class="btn sm" id="paRedo" aria-label="${T('Повторить действие','Redo action')}" title="Ctrl/⌘+Shift+Z" disabled>↷ ${T('Повторить','Redo')}</button><button class="btn ghost sm" id="paClear" disabled>${T('Очистить пометки','Clear marks')}</button></div></div>
        <div class="pa-text-options" id="paTextOptions" hidden><label class="field"><span>${T('Текст пометки','Annotation text')}</span><textarea id="paText" class="input" rows="2" maxlength="240" placeholder="${T('Напишите текст и щёлкните на фото','Type your text and click the image')}"></textarea></label><label class="field pa-size"><span>${T('Размер текста, px','Text size, px')}</span><input id="paFont" type="number" class="input" min="12" max="144" step="2" value="28"></label></div>
        <div class="pa-viewtools"><div class="pa-actions"><button class="btn ghost sm" id="paLess" aria-label="${T('Уменьшить','Zoom out')}">−</button><output id="paZoom" aria-live="polite">—</output><button class="btn ghost sm" id="paMore" aria-label="${T('Увеличить','Zoom in')}">+</button><button class="btn ghost sm" id="paFit" aria-pressed="true">${T('Вписать','Fit')}</button><button class="btn ghost sm" id="paActual" aria-label="${T('Натуральный размер','Actual size')}">100%</button><button class="btn ghost sm" id="paRotate" aria-label="${T('Повернуть на 90 градусов','Rotate 90 degrees')}">↻ 90°</button></div><span class="small muted" id="paDims"></span></div>
      </div>
      <div class="pa-stage" id="paStage" role="region" aria-label="${T('Фото для разметки','Image to annotate')}" tabindex="0"><div class="pa-board" id="paBoard"><canvas id="paBase" aria-hidden="true"></canvas><canvas id="paInk" tabindex="0" aria-label="${T('Полотно. Стрелки перемещают курсор, Enter начинает или завершает фигуру.','Canvas. Arrow keys move the cursor; Enter starts or finishes a shape.')}"></canvas></div></div>
      <footer class="modal-foot pa-foot"><div class="pa-status"><p id="paStatus" role="status" aria-live="polite"></p><span class="small muted">${T('Ctrl/⌘+Z — отмена · Ctrl/⌘+Shift+Z — повтор · стрелки и Enter — рисование с клавиатуры · Ctrl/⌘+колесо — масштаб','Ctrl/⌘+Z — undo · Ctrl/⌘+Shift+Z — redo · arrow keys and Enter — keyboard drawing · Ctrl/⌘+wheel — zoom')}</span></div><label class="pa-export"><span>${T('Размер PNG','PNG resolution')}</span><select id="paExportScale" class="input select"><option value="1">100%</option><option value="0.5">50%</option></select></label><button class="btn sm" id="paCopy" hidden>${T('Копировать PNG','Copy PNG')}</button><button class="btn primary" id="paSave">${T('Сохранить PNG…','Save PNG…')}</button></footer>
    </div>`;
    const q=s=>veil.querySelector(s),panel=q('.pa-modal'),base=q('#paBase'),ink=q('#paInk'),board=q('#paBoard'),stage=q('#paStage'),status=q('#paStatus');
    let history=[{angle:initialAngle,marks:[]}],at=0,saved=history[0],draft=null,activePointer=null,panDrag=null,tool='pen',color=colors[0],fit=true,zoom=1,frame=0,busy=false,confirming=false,dead=false,keys=false,notice='',cursor={x:w/2,y:h/2};
    const current=()=>history[at],changed=()=>current()!==saved;
    const rotated=()=>current().angle%2?[h,w]:[w,h];
    function update(message){
      if(message!==undefined)notice=message;
      q('#paUndo').disabled=busy||at===0;q('#paRedo').disabled=busy||at===history.length-1;q('#paClear').disabled=busy||current().marks.length===0;
      status.textContent=notice||`${T('Пометок','Marks')}: ${current().marks.length} · ${changed()?T('Не сохранено','Unsaved'):T('Исходное или сохранённое состояние','Original or saved state')}`;
      const [rw,rh]=rotated(),f=Number(q('#paExportScale').value),ow=Math.max(1,Math.round(rw*f)),oh=Math.max(1,Math.round(rh*f));
      q('#paDims').textContent=`PNG ${ow} × ${oh} px · ${current().angle*90}°`+(w!==sourceW||h!==sourceH?T(' · ограничено для памяти',' · bounded for memory'):'');
      q('#paZoom').textContent=Math.round(zoom*100)+'%';q('#paFit').setAttribute('aria-pressed',String(fit));
    }
    function renderBase(){const [rw,rh]=rotated();base.width=ink.width=rw;base.height=ink.height=rh;const c=base.getContext('2d');c.save();transform(c,w,h,current().angle);c.imageSmoothingQuality='high';c.drawImage(image,0,0,w,h);c.restore();paintInk();}
    function paintInk(){if(dead)return;const c=ink.getContext('2d');c.clearRect(0,0,ink.width,ink.height);c.save();transform(c,w,h,current().angle);for(const m of current().marks)drawMark(c,m,w,h);if(draft)drawMark(c,draft,w,h);
      if(keys&&tool!=='pan'){c.save();c.shadowColor='#fff';c.shadowBlur=2/zoom;c.strokeStyle='#17191e';c.lineWidth=1.5/zoom;c.beginPath();const r=9/zoom;c.moveTo(cursor.x-r,cursor.y);c.lineTo(cursor.x+r,cursor.y);c.moveTo(cursor.x,cursor.y-r);c.lineTo(cursor.x,cursor.y+r);c.stroke();c.restore();}c.restore();}
    function schedule(){if(!frame)frame=requestAnimationFrame(()=>{frame=0;paintInk()});}
    function layout(newZoom=zoom){const [rw,rh]=rotated(),k=Math.min(1,Math.max(.02,Math.min((stage.clientWidth-24)/rw,(stage.clientHeight-24)/rh)));zoom=fit?k:clamp(newZoom,Math.min(k,.1),4);board.style.width=Math.max(1,rw*zoom)+'px';board.style.height=Math.max(1,rh*zoom)+'px';update();schedule();}
    function stateCommit(next){history=history.slice(0,at+1);history.push(next);if(history.length>MAX_HISTORY)history.shift();at=history.length-1;update('');}
    function markCommit(m){if(current().marks.length>=MAX_MARKS){update(T('Достигнут предел 200 пометок. Сохраните копию или очистите часть пометок.','200-mark limit reached. Save a copy or clear marks.'));return;}stateCommit({...current(),marks:[...current().marks,m]});}
    function historyStep(delta){if(busy)return;draft=null;activePointer=null;panDrag=null;at=clamp(at+delta,0,history.length-1);notice='';renderBase();layout();}
    function selectTool(next){if(!tools.some(v=>v[0]===next)||busy)return;draft=null;activePointer=null;panDrag=null;tool=next;update('');for(const b of veil.querySelectorAll('[data-pa-tool]'))b.setAttribute('aria-pressed',String(b.dataset.paTool===tool));ink.dataset.tool=tool;q('#paTextOptions').hidden=tool!=='text';if(tool==='text')q('#paText').focus();schedule();}
    function point(e){const r=ink.getBoundingClientRect();const p=annotationInverse((e.clientX-r.left)*ink.width/r.width,(e.clientY-r.top)*ink.height/r.height,w,h,current().angle);return {x:clamp(p.x,0,w),y:clamp(p.y,0,h)};}
    function newMark(p){return {kind:tool,color,width:Number(q('#paWidth').value),font:clamp(Number(q('#paFont').value)||28,12,144),points:[p]};}
    function textAt(p){const text=q('#paText').value.trim().slice(0,240);if(!text){update(T('Сначала введите текст пометки.','Enter annotation text first.'));q('#paText').focus();return;}markCommit({...newMark(p),text});schedule();}
    function extend(p){if(!draft)return;if(draft.kind==='pen'||draft.kind==='marker'){const prev=draft.points[draft.points.length-1];if(Math.hypot(p.x-prev.x,p.y-prev.y)<1)return;if(draft.points.length<MAX_POINTS)draft.points.push(p);else draft.points[draft.points.length-1]=p;}else draft.points[1]=p;schedule();}
    function finish(p){if(!draft)return;extend(p);const next=draft;draft=null;const a=next.points[0],b=next.points[next.points.length-1];if(['pen','marker'].includes(next.kind)||Math.hypot(a.x-b.x,a.y-b.y)>1)markCommit(next);schedule();}
    function release(e,cancel=false){if(activePointer!==e.pointerId)return;activePointer=null;if(!panDrag&&!cancel)finish(point(e));else if(cancel){draft=null;schedule();}panDrag=null;if(ink.hasPointerCapture(e.pointerId))ink.releasePointerCapture(e.pointerId);}
    ink.onpointerdown=e=>{if(busy||e.button!==0||!e.isPrimary||activePointer!==null)return;keys=false;e.preventDefault();ink.focus({preventScroll:true});keys=false;cursor=point(e);if(tool==='text'){textAt(cursor);return;}activePointer=e.pointerId;ink.setPointerCapture(e.pointerId);if(tool==='pan'){panDrag={x:e.clientX+stage.scrollLeft,y:e.clientY+stage.scrollTop};return;}draft=newMark(cursor);schedule();};
    ink.onpointermove=e=>{if(activePointer!==e.pointerId)return;if(panDrag){stage.scrollLeft=panDrag.x-e.clientX;stage.scrollTop=panDrag.y-e.clientY;return;}extend(point(e));};
    ink.onpointerup=e=>release(e);ink.onpointercancel=e=>release(e,true);ink.onlostpointercapture=e=>{if(activePointer===e.pointerId){activePointer=null;panDrag=null;draft=null;schedule();}};
    ink.onfocus=()=>{keys=true;schedule();};ink.onblur=()=>{keys=false;schedule();};
    ink.onkeydown=e=>{if(busy||e.isComposing||e.ctrlKey||e.metaKey||e.altKey)return;const delta={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key];if(delta){e.preventDefault();e.stopPropagation();keys=true;const moves=[delta,[delta[1],-delta[0]],[-delta[0],-delta[1]],[-delta[1],delta[0]]][current().angle],step=e.shiftKey?40:8;cursor={x:clamp(cursor.x+moves[0]*step,0,w),y:clamp(cursor.y+moves[1]*step,0,h)};if(tool==='pan'){stage.scrollLeft+=delta[0]*step;stage.scrollTop+=delta[1]*step;}else if(draft)extend(cursor);schedule();return;}
      if((e.key==='Enter'||e.key===' ')&&!e.repeat&&tool!=='pan'){e.preventDefault();e.stopPropagation();keys=true;if(tool==='text')textAt(cursor);else if(draft)finish(cursor);else{draft=newMark(cursor);schedule();}}};
    panel.addEventListener('keydown',e=>{if(e.isComposing||!e.ctrlKey&&!e.metaKey||e.altKey||e.target.matches('input,textarea,select,[contenteditable=true]'))return;const k=e.key.toLowerCase();if(k==='z'||k==='y'){e.preventDefault();e.stopPropagation();historyStep(k==='y'||e.shiftKey?1:-1);}});
    const resize=new ResizeObserver(()=>layout());
    function cleanup(){dead=true;resize.disconnect();if(frame)cancelAnimationFrame(frame);close();}
    async function requestClose(cancelDraftOnly=false){if(busy||confirming)return;if(draft){draft=null;schedule();if(cancelDraftOnly)return;}if(changed()){confirming=true;try{if(!await askConfirm(T('Несохранённые пометки будут потеряны. Закрыть разметку?','Unsaved markup will be lost. Close the editor?'),{title:T('Закрыть разметку','Close annotation'),ok:T('Закрыть без сохранения','Discard and close')}))return;}finally{confirming=false;}}cleanup();}
    const close=mountKeyboardDialog(veil,{initial:'#paClose',onEscape:()=>requestClose(true),canEscape:()=>!busy});q('#paClose').onclick=()=>requestClose();veil.onclick=e=>{if(e.target===veil)requestClose()};
    resize.observe(stage);
    for(const b of veil.querySelectorAll('[data-pa-tool]'))b.onclick=()=>selectTool(b.dataset.paTool);
    function setColor(c){color=c;q('#paColor').value=c;for(const b of veil.querySelectorAll('[data-pa-color]'))b.setAttribute('aria-pressed',String(b.dataset.paColor===c));}
    for(const b of veil.querySelectorAll('[data-pa-color]'))b.onclick=()=>setColor(b.dataset.paColor);q('#paColor').oninput=e=>setColor(e.target.value);
    q('#paWidth').oninput=e=>q('#paWidthValue').textContent=e.target.value+' px';
    q('#paUndo').onclick=()=>historyStep(-1);q('#paRedo').onclick=()=>historyStep(1);
    q('#paClear').onclick=async()=>{if(busy||confirming||!current().marks.length)return;confirming=true;try{if(await askConfirm(T('Удалить все пометки на этой копии? Действие можно отменить.','Clear all marks on this copy? You can undo this.'),{title:T('Очистить разметку','Clear annotation'),ok:T('Очистить','Clear')})){draft=null;stateCommit({...current(),marks:[]});paintInk();}}finally{confirming=false;}};
    function zoomTo(z){if(busy)return;fit=false;layout(z);}
    q('#paLess').onclick=()=>zoomTo(zoom/1.25);q('#paMore').onclick=()=>zoomTo(zoom*1.25);q('#paActual').onclick=()=>zoomTo(1);q('#paFit').onclick=()=>{fit=true;layout();};q('#paRotate').onclick=()=>{if(busy)return;draft=null;stateCommit({...current(),angle:(current().angle+1)%4});renderBase();layout();};q('#paExportScale').onchange=()=>update('');
    stage.addEventListener('wheel',e=>{if(e.ctrlKey||e.metaKey){e.preventDefault();zoomTo(zoom*(e.deltaY<0?1.15:1/1.15));}},{passive:false});
    function flatten(){const [rw,rh]=rotated(),f=Number(q('#paExportScale').value);const c=document.createElement('canvas');c.width=Math.max(1,Math.round(rw*f));c.height=Math.max(1,Math.round(rh*f));const g=c.getContext('2d');g.scale(c.width/rw,c.height/rh);transform(g,w,h,current().angle);g.imageSmoothingQuality='high';g.drawImage(image,0,0,w,h);for(const m of current().marks)drawMark(g,m,w,h);return c;}
    async function withBusy(fn){if(busy)return;if(draft){finish(draft.points[draft.points.length-1]);}busy=true;const all=[...panel.querySelectorAll('button,input,textarea,select')],disabled=all.map(e=>e.disabled);all.forEach(e=>e.disabled=true);ink.setAttribute('aria-disabled','true');try{await fn();}catch(e){update(T('Не удалось сохранить: ','Could not save: ')+String(e));}finally{busy=false;all.forEach((e,i)=>e.disabled=disabled[i]);ink.removeAttribute('aria-disabled');q('#paUndo').disabled=at===0;q('#paRedo').disabled=at===history.length-1;q('#paClear').disabled=!current().marks.length;}}
    q('#paSave').onclick=()=>withBusy(async()=>{const path=await pickSave(T('Разметка_страница-','Annotation_page-')+pageNumber+'.png','png');if(!path){update(T('Сохранение отменено.','Save cancelled.'));return;}update(T('Формирую PNG…','Encoding PNG…'));const c=flatten(),blob=await pngBlob(c);c.width=c.height=1;if(blob.size>MAX_BYTES)throw Error(T('PNG больше 16 МиБ. Выберите размер 50% и повторите.','PNG exceeds 16 MiB. Choose 50% and retry.'));const result=await api('save_annotated_png',{path,data:await blobUrl(blob)});saved=current();update(T('PNG сохранён отдельным файлом.','PNG saved as a separate file.'));showSavedResult(T('Разметка фото · PNG','Image annotation · PNG'),result.path||path);});
    if(navigator.clipboard?.write&&typeof ClipboardItem!=='undefined'){const btn=q('#paCopy');btn.hidden=false;btn.onclick=()=>withBusy(async()=>{const c=flatten();try{await navigator.clipboard.write([new ClipboardItem({'image/png':pngBlob(c)})]);update(T('PNG скопирован в буфер обмена.','PNG copied to clipboard.'));}catch(_){update(T('Буфер обмена недоступен. Используйте «Сохранить PNG».','Clipboard unavailable. Use Save PNG instead.'));}finally{c.width=c.height=1;}});}
    selectTool('pen');renderBase();layout();requestAnimationFrame(()=>{if(!dead)layout();});
  };
}
