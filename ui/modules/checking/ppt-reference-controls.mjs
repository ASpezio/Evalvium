import {inspectExport,validateExport} from "./ppt-reference.mjs";

// Контроллер одного окна/одной ревизии: освобождает временный URL; никакого
// выбора файлов, запуска Office или запроса к модели при перелистывании.
export function createPptReference({root,body,st,esc,api,askConfirm,b64ToBytes,draw,hasNativePowerPoint=()=>false}) {
  let imported=[],native=null, mode=false, opened=false,busy=false,message="",ticket=0,url="",shown=null,disposed=false;
  const revoke=()=>{if(url)URL.revokeObjectURL(url);url="";shown=null;};
  const reset=()=>{++ticket;revoke();imported=[];native=null;opened=mode=busy=false;message="";};
  const invalidate=()=>{++ticket;busy=false;message="";};
  const current=()=>native?.index===st.slide?native.blob:imported[st.slide]||null;
  const image=()=>mode&&!st.edit&&!st.pptText&&current();
  const canNative=()=>hasNativePowerPoint()&&!!((st.M.work||st.M.task)&&st.M.path&&/^[a-f0-9]{64}$/i.test(st.M.source_revision||""));
  const active=(id,model,slide)=>!disposed&&!st.disposed&&root.isConnected&&id===ticket&&st.M===model&&st.slide===slide&&!st.edit;
  function bar() {
    return '<button type="button" class="btn sm ghost lock-ok" data-ppt-reference aria-expanded="'+opened+`">${uiText("Вид PowerPoint", "PowerPoint view")}</button>`;
  }
  function panel(){
    if(!opened&&!message)return "";
    return `<section class="dv-reference-panel" aria-label="${uiText("Вид PowerPoint", "PowerPoint view")}">`+(opened?
      `<p><b>${uiText("Статический вид слайда.", "Static slide view.")}</b> ${uiText("Программа не открывает презентацию в Office и не отправляет снимок модели.", "The app does not open the presentation in Office or send the snapshot to the model.")}</p>`+
      '<div class="dv-reference-actions">'+(canNative()?'<button type="button" class="btn sm lock-ok" data-ppt-native '+(busy?'disabled':'')+`>${uiText("Из открытого PowerPoint · слайд", "From open PowerPoint · slide")} `+(st.slide+1)+'</button>':'')+
      '<button type="button" class="btn sm lock-ok" data-ppt-files '+(busy?'disabled':'')+`>${uiText("Выбрать PNG…", "Choose PNGs…")}</button>`+
      (current()?'<button type="button" class="btn sm ghost lock-ok" data-ppt-toggle>'+(mode?uiText('Встроенный макет', "Built-in layout"):uiText('Показать снимок', "Show snapshot"))+'</button>':'')+
      `</div><p class="small muted">${uiText("Для PNG: в PowerPoint сохраните эту презентацию как PNG, выберите «Все слайды», затем здесь выберите весь набор. Нумерацию и пропорции проверим; соответствие содержимого подтверждаете вы. Снимки доступны до закрытия просмотра, без анимации.", "In PowerPoint, export this presentation as PNG and select All Slides. Choose the entire set here. The app checks numbering and proportions; you confirm the content. Snapshots remain available until you close the preview, without animations.")}</p>`:'')+
      '<span role="status">'+esc(message)+'</span></section>';
  }
  function label(){
    if(!image())return uiText("Встроенный макет", "Built-in layout");
    return native?.index===st.slide?uiText("Снимок из открытого PowerPoint", "Snapshot from open PowerPoint"):uiText("PNG выбранного экспорта", "PNG from selected export");
  }
  function src(){
    const file=image();
    if(file!==shown){revoke();if(file){url=URL.createObjectURL(file);shown=file;}}
    return url;
  }
  const focus=selector=>body.querySelector(selector)?.focus({preventScroll:true});
  async function accept(files){
    if(!files.length || busy || disposed)return;
    const model=st.M,slide=st.slide,id=++ticket;
    busy=true;message=uiText("Проверяю PNG…", "Checking PNGs…");draw();
    try{
      const data=await validateExport(files,model.slides.length,model.ratio,()=>active(id,model,slide));
      if(!active(id,model,slide))return;
      message="";
      if(!await askConfirm(uiText('Выбрано слайдов: ', "Slides selected: ")+data.length+uiText('. Показать эти PNG как изображения презентации «', ". Use these PNGs as images of the presentation “")+(model.name||uiText("текущий файл", "current file"))+uiText('»? Исходный документ и результат проверки не изменятся.', "”? The source document and grading result will not change."),{title:uiText("Сверьте презентацию", "Verify the presentation"),ok:uiText("Показать PNG", "Show PNGs")}))return;
      if(!active(id,model,slide))return;
      imported=data;native=null;mode=true;opened=false;st.pptText=false;
    } catch(e){if(active(id,model,slide))message=String(e?.message||e);}
    finally{if(active(id,model,slide)){busy=false;draw();focus(opened?"[data-ppt-files]":"[data-ppt-reference]");}}
  }
  async function exportSlide(){
    if(busy||!canNative()||disposed)return;
    const model=st.M,slide=st.slide,id=++ticket;
    busy=true;message="";draw();
    try{
      const ok=await askConfirm(uiText('Получить изображение слайда ', "Get slide image ")+(slide+1)+uiText(' из уже открытой сохранённой презентации «', " from the already open and saved presentation “")+model.name+uiText('»? Программа не откроет документ, не отключит защиту и не передаст снимок модели.', "”? The app will not open the document, disable protection or send the image to the model."),{title:uiText("Снимок из PowerPoint", "PowerPoint snapshot"),ok:uiText("Получить слайд", "Get slide")});
      if(!ok||!active(id,model,slide))return;
      message=uiText("Получаю снимок из PowerPoint…", "Getting snapshot from PowerPoint…");draw();
      const p=await api("ppt_native_slide",{path:model.path,slide:slide+1,expected_slide_count:model.slides.length,source_revision:model.source_revision,confirmed:true});
      if(!active(id,model,slide))return;
      if(p?.slide!==slide+1 || p.count!==model.slides.length || typeof p.b64!=="string" || p.b64.length>22_369_624)throw Error(uiText("Ответ не соответствует слайду.", "Response does not match the slide."));
      const blob=new Blob([b64ToBytes(p.b64)],{type:"image/png"});
      const {width,height}=await inspectExport(blob,model.ratio);
      if(width!==p.width||height!==p.height)throw Error(uiText("Размер снимка не подтверждён.", "Snapshot size could not be verified."));
      if(!active(id,model,slide))return;
      native={index:slide,blob};mode=true;st.pptText=false;message="";opened=false;
    }catch(e){if(active(id,model,slide))message=String(e?.message||e)+uiText(" Можно выбрать PNG, экспортированные вручную.", " You can select manually exported PNGs.");}
    finally{if(active(id,model,slide)){busy=false;draw();focus(opened?"[data-ppt-native]":"[data-ppt-reference]");}}
  }
  // Нативный выбор файлов только после явного нажатия. Обработчик привязан к этой
  // модели до открытия системного диалога, в том числе если окно закроется раньше.
  function pick(){
    if(busy)return;
    const model=st.M,slide=st.slide,id=ticket;
    const input=document.createElement("input");input.type="file";input.multiple=true;input.accept="image/png,.png";
    input.onchange=()=>{if(active(id,model,slide))void accept(Array.from(input.files||[]));};
    input.click();
  }
  function bind(){
    const on=(sel,fn)=>{const b=body.querySelector(sel);if(b)b.onclick=fn;};
    on("[data-ppt-reference]",()=>{opened=!opened;draw();focus("[data-ppt-reference]");});
    on("[data-ppt-files]",pick);on("[data-ppt-native]",exportSlide);
    on("[data-ppt-toggle]",()=>{mode=!mode;st.pptText=false;opened=false;draw();focus("[data-ppt-reference]");});
  }
  return {bar,panel,label,src,image,bind,invalidate,reset,dispose(){disposed=true;reset();}};
}

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiText(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
