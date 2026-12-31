"use strict";
// Actual Evalvium screens, synthetic grading data, localhost-only model fixture.
// Run from project root with CARGO_TARGET_DIR/PV_BUILD/CHROMIUM as for capture_precision.js.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),http=require("node:http"),assert=require("node:assert/strict");
const {once}=require("node:events"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-checking-capture-")),output=path.resolve(process.argv[2]||"docs/screenshots");
const group="Учебная группа 101",semester="1 семестр 2026/27";
const names=["Антонова Анна","Белов Максим","Васильева Софья","Абрамов Тихон","Громов Илья","Дмитриева Мария","Егоров Артём","Орлова Полина"];
const phrase="Объём выборки составляет 50 наблюдений",missing="Скидка сорок пять процентов";
const rubric={enabled:true,items:[{name:"Расчёт и исходные данные",max:4,desc:"Корректный расчёт по указанным исходным значениям."},{name:"Обоснование решения",max:3,desc:"Обоснованный выбор метода и пояснение результата."},{name:"Оформление отчёта",max:3,desc:"Единицы измерения, подписи и аккуратное оформление."}],scale:{5:85,4:70,3:50}};
const bounds={};let requests=0;
function response(input){
 const special=input.includes("СИНТЕТИЧЕСКАЯ ЗАПИСЬ 04"),compact=input.includes("СИНТЕТИЧЕСКАЯ ЗАПИСЬ 06");
 const i=Math.max(0,Number(/СИНТЕТИЧЕСКАЯ ЗАПИСЬ (\d+)/u.exec(input)?.[1]||1)-1);
 const score=[10,8,7.5,10,9,7,5,8][i]||8;
 const tasks=compact?[
   {n:"Введение, исходные данные",status:"верно",comment:"Цель работы обозначена. В отчёте указан объём выборки и перечень исходных данных."},
   {n:"2",status:"частично",comment:"Размер выборки указан, но способ отбора не описан.",quote:phrase},
   {n:"3",status:"частично",comment:"Есть итог расчёта, но не объяснён выбор формулы."},
   {n:"4",status:"верно",comment:"Единицы измерения подписаны."},
   {n:"5",status:"верно",comment:"Итог сверён с исходной таблицей."},
   {n:"6",status:"не выполнено",comment:"Нет сведений о дате сбора данных."},
   {n:"7",status:"не выполнено",comment:"Ссылка на приложение не подтверждена.",quote:"Приложение с расчётами"},
 ]:[
   {n:"1",status:"верно",comment:"Исходные данные приведены."},
   {n:"2",status:"верно",comment:"Итог рассчитан по формуле."}
 ];
 const rr=special?[{name:rubric.items[0].name,points:4,comment:"Исходные данные приведены."},{name:rubric.items[1].name,points:3,comment:"Метод объяснён."}]:rubric.items.map((r,j)=>({name:r.name,points:r.max*score/10,comment:j===0?"Данные приведены, расчёт выполнен.":j===1?"Пояснение по методу.":"Оформление проверено."}));
 const grade=score>=8.5?5:score>=7.75?4.5:score>=7?4:score>=6?3.5:3;
 const errors=special?[{type:"фактическая",topic:"Скидки и проценты",description:"Указана ошибочная ставка скидки.",quote:missing,deduction:0.5}]:grade<5?[{type:"фактическая",topic:"Методика выборки",description:"Не объяснён способ проверки исходных данных.",quote:"До начала расчёта проверяем исходные данные.",deduction:5-grade,criterion:rubric.items[1].name,points_lost:Math.round((3-3*score/10)*100)/100}]:[];
 return {variant:"1",grade:special?4.5:grade,completeness:special?100:Math.round(score*10),tasks,ai_detected:false,ai_confidence:0,ai_evidence:[],errors,rubric:rr,summary:special?"Учебный пример: спорное замечание требует сверки с источником.":compact?"Расчёт выполнен. Следует пояснить метод отбора и дополнить отчёт.":"Решение проверено. Исходные данные и расчёт сопоставлены."};
}
const fake=http.createServer(async(req,res)=>{
 res.setHeader("Content-Type","application/json");res.setHeader("Connection","close");
 if(req.method!=="POST")return res.end(JSON.stringify({data:[{id:"synthetic-checker"}],default_generation_settings:{n_ctx:24000}}));
 let raw="";for await(const chunk of req)raw+=chunk;
 const p=raw?JSON.parse(raw):{},input=JSON.stringify(p.messages||[]);requests++;
 await new Promise(r=>setTimeout(r,150));
 res.end(JSON.stringify({choices:[{message:{content:JSON.stringify(response(input))},finish_reason:"stop"}],usage:{prompt_tokens:1200,completion_tokens:220}}));
});
async function makeWorksheet(page,file){
 const encoded=await page.evaluate(()=>{
  // Synthetic worksheet, rotated as a camera capture. No student documents or images.
  const sheet=document.createElement("canvas");sheet.width=900;sheet.height=600;const g=sheet.getContext("2d");
  g.fillStyle="#d7d2ca";g.fillRect(0,0,900,600);g.fillStyle="#faf8ef";g.fillRect(18,16,864,568);
  g.strokeStyle="#dbe1dc";g.lineWidth=1;g.beginPath();for(let x=28;x<874;x+=22){g.moveTo(x,24);g.lineTo(x,578);}for(let y=32;y<578;y+=22){g.moveTo(24,y);g.lineTo(876,y);}g.stroke();
  g.fillStyle="#354254";g.font="bold 33px sans-serif";g.fillText("Практическая работа",65,97);g.font="19px sans-serif";g.fillText("Геометрия   /   Площадь прямоугольного треугольника",65,138);
  g.strokeStyle="#2e456f";g.lineWidth=4;g.lineJoin="round";g.lineCap="round";g.beginPath();g.moveTo(120,432);g.lineTo(122,225);g.lineTo(385,430);g.closePath();g.stroke();
  g.lineWidth=2;g.strokeRect(121,410,20,20);g.fillStyle="#28446b";g.font="italic 29px serif";g.fillText("A",94,462);g.fillText("B",105,211);g.fillText("C",395,440);g.fillText("6 см",49,335);g.fillText("8 см",225,470);
  g.font="italic 32px serif";g.fillText("S = ½ · a · b",470,276);g.fillText("S = ½ · 6 · 8",470,349);g.fillText("S = 24 см²",470,424);g.strokeStyle="#ad6357";g.lineWidth=2;g.beginPath();g.moveTo(474,438);g.quadraticCurveTo(562,441,648,436);g.stroke();
  g.fillStyle="#52626a";g.font="18px sans-serif";g.fillText("Учебный пример · персональных данных нет",67,547);
  const c=document.createElement("canvas");c.width=600;c.height=900;const r=c.getContext("2d");r.translate(0,900);r.rotate(-Math.PI/2);r.drawImage(sheet,0,0);return c.toDataURL("image/png").split(",")[1];
 });
 fs.writeFileSync(file,Buffer.from(encoded,"base64"));
}
(async()=>{let browser;try{
 fs.mkdirSync(output,{recursive:true});fake.listen(0,"127.0.0.1");await once(fake,"listening");
 const {base,api}=await pool.server(path.join(temp,"profile"));
 const providerUrl=`http://127.0.0.1:${fake.address().port}/v1`;
 await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"},active_provider:"fixture",providers:[{id:"fixture",name:"Учебная локальная модель",kind:"llamacpp",base_url:providerUrl,model:"synthetic-checker",structured:false,num_ctx:24000,retries:0}],concurrency:2,cache_results:false,reuse_copies:false,learn:{enabled:false},mode:"direct",links:{enabled:false},double_check:{enabled:false},journal_auto:false,ai_assist:{economy:false,ab:false,style:"neutral"}}});
 await api("group_save",{name:group,program:"СПО-9"});await api("journal_roster",{group,names});
 const files=path.join(temp,"fixtures");fs.mkdirSync(files);
 const task=path.join(files,"ПР1.txt"),key=path.join(files,"ПР1 Ответы.txt");
 fs.writeFileSync(task,"Практическая работа 1. Электронные таблицы\nВариант 1\n1. Опишите назначение формулы СУММ.\n2. Обоснуйте выбор метода.\n3. Рассчитайте итог по исходным данным.\nВариант 2\n1. Объясните назначение формулы СРЗНАЧ.\n2. Рассчитайте среднее значение.\n3. Оформите вывод.");
 fs.writeFileSync(key,"Вариант 1\n1. СУММ складывает числовые значения.\n2. Исходные данные проверены.\n3. 12 + 15 + 18 = 45.\nВариант 2\n1. СРЗНАЧ вычисляет среднее.\n2. 45 / 3 = 15.\n3. Вывод оформлен.");
 const imported=await api("add_paths",{kind:"tasks",paths:[task,key],scope:group,semester}),set=imported.sets.find(x=>x.code==="ПР1")||imported.sets[0];assert.ok(set);
 await api("rubric_set",{set:set.id,rubric});
 const ids=[];
 for(let i=0;i<names.length;i++){
  const file=path.join(files,names[i]+" Вариант 1.txt");
  fs.writeFileSync(file,`Практическая работа 1. Электронные таблицы\nВариант 1\nСИНТЕТИЧЕСКАЯ ЗАПИСЬ ${String(i+1).padStart(2,"0")}\n${phrase}.\nФормула СУММ складывает числовые значения выбранных ячеек.\nПример расчёта: 12 + 15 + 18 = 45.\nДо начала расчёта проверяем исходные данные.\nИтог: проверка исходных данных помогает избежать ошибок.`);
  const s=await api("add_paths",{kind:"works",paths:[file],group,semester,assignment:set.id,code:set.id});
  const w=s.works.find(w=>w.path===file);assert.ok(w);ids.push(w.id);
 }
 browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
 const page=await browser.newPage({viewport:{width:1440,height:1100},deviceScaleFactor:1,reducedMotion:"reduce",colorScheme:"light"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));page.setDefaultTimeout(15000);
 await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
 await page.goto(base);await page.locator('#app[data-style="precision"] .page-head').waitFor();
 const go=async view=>{await page.locator('[data-view="'+view+'"]').click();await page.locator('.step[data-view="'+view+'"][aria-current="page"]').waitFor();await page.evaluate(()=>document.fonts.ready);};
 const clear=async()=>{await page.evaluate(()=>document.activeElement?.blur());await page.waitForFunction(()=>!document.querySelector("#toasts")?.childElementCount,{},{timeout:20000}).catch(()=>{});await page.waitForTimeout(220);};
 const shot=async label=>{await clear();await page.screenshot({path:path.join(output,label+".png"),animations:"disabled",type:"png"});console.log("captured",label)};
 const record=async (label,selectors)=>{
  const rec={};for(const [k,s] of Object.entries(selectors)){const obj=page.locator(s).first();if(await obj.count())rec[k]={box:await obj.boundingBox(),text:(await obj.innerText()).slice(0,500)}}
  bounds[label]=rec;
 };
 await go("tasks");await page.locator("[data-rubric]").first().waitFor();await shot("tasks");
 await page.click("#genAllBtn");await page.waitForSelector("#gnCount");await page.fill("#gnCount","8");await page.fill("#gnStart","3");await page.locator("label.switch").filter({has:page.locator("#gnSemantic")}).click();
 await page.fill("#gnWish","Сохранить уровень сложности. Использовать другие исходные числа, добавить проверяемые расчёты и эталонные ответы.");
 await shot("generator");await page.click("#gnClose");
 await page.click("#photoTaskBtn");await page.waitForSelector("#teTask");await page.fill("#teCode","ПР2");await page.fill("#teTitle","Доли и проценты");await page.fill("#teSubj","Информатика");
 await page.fill("#teTask","Вариант 1\n1. Найдите 20 % от 150.\n2. Рассчитайте итоговую стоимость после скидки 15 %.\n\nВариант 2\n1. Найдите 30 % от 240.\n2. Объясните порядок вычислений.");
 await page.fill("#teKey","Вариант 1\n1. 30.\n2. Исходная цена × 0,85.\n\nВариант 2\n1. 72.\n2. Умножить число на долю процента.");
 await shot("task-photo");await page.click("#teNo");
 await go("check");
 const plan=await api("check_privacy",{action:"start_check",ids});await api("start_check",{ids,privacy_proof:plan.proof});
 let st;
 for(let i=0;i<250;i++){st=await api("state");if(st.works.filter(w=>ids.includes(w.id)).every(w=>["done","error"].includes(w.outcome.status)))break;await page.waitForTimeout(150);}
 assert(st.works.filter(w=>ids.includes(w.id)).every(w=>w.outcome.status==="done"),JSON.stringify(st.works.map(w=>[w.id,w.outcome.status,w.outcome.message])));
 console.log("graded",JSON.stringify(st.works.map(w=>({id:w.id,name:w.name,grade:w.outcome.grade,review:w.outcome.manual_review,halluc:w.outcome.llm?.hallucinations}))));
 await page.waitForTimeout(700);await shot("check");
 await go("works");await page.locator("tr.row").first().waitFor();await shot("works");
 await go("report");await page.locator("#repBody table tbody tr").first().waitFor();
 await page.setViewportSize({width:1520,height:1200});
 await page.locator(`#repBody tr[data-id="${ids[3]}"]`).waitFor();
 await shot("report");
 await record("report",{row:`#repBody tr[data-id="${ids[3]}"]`,table:"#repBody .report-table"});
 // Capture the actual incomplete rubric and unsupported quote in dark mode.
 await api("set_settings",{settings:{theme:"precision-dark"}});await page.reload();await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("report");
 await page.locator(`#repBody tr[data-id="${ids[3]}"] .item-title`).click();await page.locator("#drawer.on #wkGrade").waitFor();
 await page.locator("#wkCriteria").first().evaluate(e=>e.scrollIntoView({block:"start"}));
 const errorHeading=page.locator("#drawer h3").filter({hasText:"Ошибки"}).first();
 await errorHeading.waitFor();
 await shot("report-dark");
 await record("report-dark",{rubric:"#wkCriteria",errors:"#drawer .wk-source",error:"#drawer .wk-details li",grade:"#wkGrade"});
 await page.click("#drawerClose");
 await api("set_settings",{settings:{theme:"precision-light"}});await page.reload();await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("report");
 await page.locator(`#repBody tr[data-id="${ids[0]}"] .item-title`).click();await page.locator("#wkGrade").waitFor();
 await page.locator("#wkGrade").evaluate(e=>e.scrollIntoView({block:"center"}));await shot("report-teacher");
 await record("report-teacher",{heading:"#wkGrade",controls:"#ovr",grade:"#ovrAny",save:"#ovrSave"});
 await page.click("#drawerClose");
 await go("works");await page.locator(`tr[data-id="${ids[5]}"] .item-title`).click();await page.locator(".wk-tasks .task-row").first().waitFor();
 const title=page.locator("#drawer h3[data-wk-remarks]").filter({hasText:"Разбор по заданиям"}).first();
 await title.evaluate(e=>e.scrollIntoView({block:"start"}));await clear();
 const hb=await title.boundingBox(),tb=await page.locator(".wk-tasks").boundingBox();
 const clip={x:Math.floor(Math.min(hb.x,tb.x)),y:Math.floor(hb.y),width:Math.ceil(Math.max(hb.x+hb.width,tb.x+tb.width)-Math.min(hb.x,tb.x)),height:Math.ceil(tb.y+tb.height-hb.y)};
 await page.screenshot({path:path.join(output,"review-compact.png"),clip,animations:"disabled",type:"png"});console.log("captured review-compact");
 await record("review-compact",{tasks:".wk-tasks"});await page.click("#drawerClose");
 // The photo editor uses a separately invented geometry worksheet.
 const pic=path.join(files,"Учебный лист.png");await makeWorksheet(page,pic);
 await api("add_paths",{kind:"works",paths:[pic],free_check:true,group});
 await page.setViewportSize({width:1440,height:1100});await page.reload();await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("works");
 await page.locator("tr.row").filter({hasText:"Учебный лист"}).locator(".item-title").click();
 await page.click("#prepareWorkPhoto");await page.waitForFunction(()=>document.querySelector("#peSave")?.disabled===false);
 await page.locator('[data-edge="left"]').fill("3");await page.locator('[data-edge="right"]').fill("3");await page.locator("#peContrast").fill("115");await page.click("#peRotate");
 await clear();await page.locator(".modal-veil.on .modal").last().screenshot({path:path.join(output,"handwritten-photo-editor.png"),animations:"disabled",type:"png"});console.log("captured handwritten-photo-editor");
 assert(requests>0);assert.deepEqual(errors,[]);
 console.log("bounds",JSON.stringify(bounds));console.log("PASS: real Evalvium checking screens, synthetic local model and synthetic worksheet; browser external requests blocked.");
 }finally{if(browser)await browser.close();await pool.close();await new Promise(r=>fake.close(r));fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
