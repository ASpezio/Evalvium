// The viewer's rotate button only moves the view. This editor deliberately
// produces a separate, bounded OCR input. No camera, remote URL or upload here.
async function openWorkPhotoEditor(work) {
  const pages=work.page_list.filter(p=>p.editable);
  if(!pages.length)return;
  const md=simpleModal(uiTextPhotoEditor("Подготовить фото для модели", "Prepare photo for the model"),`
    <label class="field"><span>${uiTextPhotoEditor("Страница работы", "Submission page")}</span><select id="pePage" class="input select">${pages.map(p=>'<option value="'+p.i+'">'+(p.i+1)+'. '+esc(p.name)+(p.prepared?uiTextPhotoEditor(' · есть копия', " · copy exists"):'')+'</option>').join("")}</select></label>
    <p class="small muted">${uiTextPhotoEditor("Начните с оригинала. Изменения попадут только в копию для распознавания. Файл студента и оценки в журнале не меняются.", "Start from the original. Changes apply only to the copy used for recognition. The student’s file and gradebook remain unchanged.")}</p>
    <figure class="pe-figure"><canvas id="peView" aria-label="${uiTextPhotoEditor("Предпросмотр копии для модели", "Preview model copy")}"></canvas><figcaption class="small" id="peSize"></figcaption></figure>
    <fieldset id="peTools"><legend>${uiTextPhotoEditor("Обрезать от края, %", "Crop from edge, %")}</legend><div class="pe-grid">${[["left",uiTextPhotoEditor("Слева", "Left")],["right",uiTextPhotoEditor("Справа", "Right")],["top",uiTextPhotoEditor("Сверху", "Top")],["bottom",uiTextPhotoEditor("Снизу", "Bottom")]].map(([key,title])=>'<label class="field"><span>'+title+'</span><input class="input" type="number" step="1" min="0" max="95" data-edge="'+key+'" value="0"></label>').join("")}</div></fieldset>
    <div class="section-actions"><button type="button" class="btn" id="peRotate">${uiTextPhotoEditor("Поворот ↻ 90°", "Rotate ↻ 90°")}</button><label class="field"><span>${uiTextPhotoEditor("Контраст:", "Contrast:")} <output id="peFactor">100%</output></span><input type="range" min="50" max="200" value="100" step="5" id="peContrast"></label></div>
    <p class="small" id="peMessage" role="status"></p>`,{width:720,foot:`<button class="btn ghost" id="peReset">${uiTextPhotoEditor("Вернуть оригинал для модели", "Use original for the model")}</button><span style="flex:1"></span><button class="btn primary" id="peSave" disabled>${uiTextPhotoEditor("Сохранить копию", "Save copy")}</button>`});
  const q=s=>md.el.querySelector(s), canvas=q("#peView"), save=q("#peSave"),reset=q("#peReset"),page=q("#pePage"),note=q("#peMessage");
  const edges=Array.from(md.el.querySelectorAll("[data-edge]"));let angle=0,source=null,load=0,img=null,busy=false;
  function paint(){
    if(!img||busy)return;
    const rect={};for(const input of edges)rect[input.dataset.edge]=input.valueAsNumber;
    save.disabled=true;const c=q("#peContrast").valueAsNumber;q("#peFactor").textContent=c+"%";
    if(Object.values(rect).some(x=>!Number.isFinite(x)||x<0||x>95)||rect.left+rect.right>=100||rect.top+rect.bottom>=100){
      note.textContent=uiTextPhotoEditor("Оставьте хотя бы часть листа: сумма двух противоположных полей должна быть меньше 100%.", "Keep part of the page: two opposite margins must add up to less than 100%.");return;
    }
    const sw=img.naturalWidth,sh=img.naturalHeight,x=Math.floor(sw*rect.left/100),y=Math.floor(sh*rect.top/100);
    const cw=Math.max(1,Math.round(sw*(100-rect.left-rect.right)/100)),ch=Math.max(1,Math.round(sh*(100-rect.top-rect.bottom)/100));
    // Match the model's max-side preference without allocating source-sized canvases.
    const maxSide=Math.min(2048,Number(settings().media?.max_side ?? 1600)||2048),k=Math.min(1,maxSide/Math.max(cw,ch));
    const w=Math.max(1,Math.round(cw*k)),h=Math.max(1,Math.round(ch*k));
    canvas.width=angle%2?h:w;canvas.height=angle%2?w:h;
    const ctx=canvas.getContext("2d");ctx.fillStyle="#fff";ctx.fillRect(0,0,canvas.width,canvas.height);ctx.translate(canvas.width/2,canvas.height/2);ctx.rotate(angle*Math.PI/2);
    ctx.imageSmoothingQuality="high";ctx.filter='contrast('+c+'%)';ctx.drawImage(img,x,y,cw,ch,-w/2,-h/2,w,h);
    q("#peSize").textContent=uiTextPhotoEditor("Копия для распознавания · ", "Recognition copy · ")+canvas.width+" × "+canvas.height+uiTextPhotoEditor(" px · поворот ", " px · rotation ")+angle*90+"°";
    note.textContent=source.prepared?uiTextPhotoEditor("У этой страницы уже есть копия. Сохранение заменит её; исходное фото останется без изменений.", "A copy already exists for this page. Saving replaces the copy; the original photo stays unchanged."):uiTextPhotoEditor("Копия ещё не сохранена. Открытие редактора ничего не отправляет.", "The copy has not been saved. Opening the editor sends nothing.");
    save.disabled=false;
  }
  async function show(){
    const t=++load;img=null;source=null;angle=0;save.disabled=reset.disabled=true;canvas.width=canvas.height=1;q("#peSize").textContent="";
    edges.forEach(e=>e.value="0");q("#peContrast").value=100;note.textContent=uiTextPhotoEditor("Читаю оригинал…", "Reading original…");
    try{
      const data=await api("edit_photo_source",{id:work.id,page:Number(page.value)});const im=new Image();im.src=data.src;await im.decode();
      if(t!==load||!md.el.isConnected)return;source={revision:data.revision,page_key:data.page_key,prepared:data.prepared};img=im;reset.disabled=!data.prepared;paint();
    }catch(e){if(t===load)note.textContent=String(e);}
  }
  async function apply(restore){
    if(busy||!source||(!restore&&save.disabled))return;
    try{
      busy=true;save.disabled=reset.disabled=page.disabled=true;
      const data={id:work.id,page:Number(page.value),revision:source.revision,page_key:source.page_key,reset:restore};
      if(!restore){data.b64=canvas.toDataURL("image/jpeg",.92).split(",")[1];if(data.b64.length>(3<<20)*4/3)throw Error(uiTextPhotoEditor("Копия превышает 3 МиБ. Обрежьте ненужные поля.", "Copy exceeds 3 MiB. Crop unused margins."));}
      await api("edit_photo_page",data);md.close();toast(restore?uiTextPhotoEditor("Для модели возвращён оригинал", "Original restored for the model"):uiTextPhotoEditor("Копия сохранена для распознавания", "Copy saved for recognition"));await refresh();await openWork(work.id);
    }catch(e){note.textContent=String(e);page.disabled=false;save.disabled=false;reset.disabled=!source.prepared;}
    finally{busy=false;}
  }
  q("#peRotate").onclick=()=>{angle=(angle+1)%4;paint();};edges.forEach(e=>e.oninput=paint);q("#peContrast").oninput=paint;page.onchange=show;reset.onclick=()=>apply(true);save.onclick=()=>apply(false);await show();
}

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextPhotoEditor(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
