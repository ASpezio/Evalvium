"use strict";
// Real backend + Chromium against a disposable synthetic session. Date
// fixtures are serialized grading outcomes, not file modification dates.
const A=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-queue-filters-")),profile=path.join(tmp,"profile"),timezone="Asia/Yekaterinburg";
const localNow=new Date(Date.now()+5*3600*1000),localBase=Date.UTC(localNow.getUTCFullYear(),localNow.getUTCMonth(),localNow.getUTCDate())/1000;
const day=(offset,min)=>localBase+offset*86400+min*60-5*3600;
const minute=(offset,min)=>new Date((day(offset,min)+5*3600)*1000).toISOString().slice(0,16);
const fixtures=[
 {key:"a",file:"Отчёт-альфа.txt",name:"Ёлкин Артём",group:"QA 1",grade:4.5,date:day(0,1),status:"done",tags:["retake"]},
 {key:"b",file:"Ёлкин-файл.txt",name:"Антонов Иван",group:"QA 1",grade:5,date:day(-1,1439),status:"done"},
 {key:"c",file:"Гамма.txt",name:"Яковлев Борис",group:"QA 2",grade:3,date:day(-9,100),status:"done"},
 {key:"d",file:"Дельта.txt",name:"Борисова Нина",group:"QA 2",grade:null,date:0,status:"pending"},
 {key:"e",file:"Ёлкин неизвестный.txt",name:null,group:"QA 1",grade:null,date:0,status:"pending"},
 {key:"f",file:"Эпсилон.txt",name:"Смирнова Елена",group:"QA 2",grade:4.5,date:day(0,1),status:"done"},
 {key:"g",file:"Ошибка.txt",name:"Громов Алексей",group:"QA 1",grade:null,date:0,status:"error"},
 {key:"h",file:"Ручная оценка.txt",name:"Андреева Аня",group:"QA 1",grade:4.27,date:0,status:"pending"},
 {key:"i",file:"Йота.txt",name:"Жданова Анна",group:"QA 2",grade:2,date:day(-6,0),status:"done"},
 {key:"j",file:"Каппа.txt",name:"Абрамов Игорь",group:"QA 1",grade:2,date:day(0,2),status:"done",unassigned:true}
];
const legacy={name:"Старый фильтр",view:"check",status:"done",issue:"",tags:[],group:"QA 1",set:"__free",q:""};
const advanced={date:"range",from:minute(0,1),to:minute(0,1),search:"student",grade:"4.5",sort:"student-asc"};
async function seed(){
 let s=await pool.server(profile);
 await s.api("set_settings",{settings:{onboarded:true,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"},look_style:"precision",theme:"precision-light",journal_auto:false}});
 for(const f of fixtures){
   const file=path.join(tmp,f.file);
   fs.writeFileSync(file,"Unique synthetic coursework "+f.key+"\nNo actual student data.");
   // Deliberately unrelated mtime for every source file.
   fs.utimesSync(file,new Date("2000-01-01T00:00:00Z"),new Date("2000-01-01T00:00:00Z"));
   const result=await s.api("add_paths",{kind:"works",paths:[file],group:f.group,free_check:!f.unassigned});
   A.equal(result.added_ids.length,1);
   if(f.grade!==null)await s.api("set_override",{id:result.added_ids[0],grade:f.grade});
 }
 await s.api("review_preset",{action:"add",preset:legacy});
 await s.stop();
 const file=path.join(profile,"session.json"),session=JSON.parse(fs.readFileSync(file,"utf8"));
 for(const row of session.works){
   const f=fixtures.find(x=>x.file===path.basename(row.path));A.ok(f);
   if(f.name){row.student=f.name;row.confirmed_student=true;}else{delete row.student;delete row.confirmed_student;}
   if(f.tags)row.review_tags=f.tags;
   if(f.grade!==null||f.status==="error"){
     row.outcome={...(row.outcome||{}),status:f.status,checked_at:f.date,grade:f.grade,override_grade:f.grade,
       llm:f.status==="done"?{summary:"Synthetic completed grading.",grade:f.grade}:null,
       message:f.status==="error"?"Synthetic fixture error":"",
       override_comment:f.status==="error"?"Synthetic teacher note retaining this failed attempt":""};
     if(f.key==="f"){
       row.outcome.override_grade=null;row.outcome.review_confirmation="";
       row.outcome.review=["Synthetic reason to review this submission"];
     }
   }
 }
 fs.writeFileSync(file,JSON.stringify(session));
 return pool.server(profile);
}

(async()=>{
 let browser;try{
  let server=await seed();
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined});
  const ctx=await browser.newContext({viewport:{width:1480,height:1040},reducedMotion:"reduce",timezoneId:timezone}),p=await ctx.newPage();
  const errors=[],methods=[];p.on("pageerror",e=>errors.push(String(e)));p.on("request",r=>methods.push(new URL(r.url()).pathname));
  p.setDefaultTimeout(15000);
  const state=()=>server.api("state");
  const persisted=async()=>Object.fromEntries((await state()).works.map(w=>[w.name,[w.outcome.final_grade,w.outcome.status,w.outcome.checked_at,w.outcome.override_grade]]));
  const before=await persisted();
  for(const f of fixtures){A.equal(before[f.file][0],f.grade,f.file);A.equal(before[f.file][2],f.date,f.file);}
  let ids={};
  async function load(){
   await p.goto(server.base);await p.locator('[data-view="check"]').click();await p.locator("#qfQ").waitFor();
   ids=Object.fromEntries((await state()).works.map(w=>[fixtures.find(f=>f.file===w.name).key,w.id]));
  }
  const cap=key=>p.locator('[data-q-advanced="'+key+'"]');
  const open=async()=>{if(!await p.locator("#qAdvanced").evaluate(x=>x.open))await p.locator("#qAdvanced summary").click();};
  const reset=async()=>{await p.locator("[data-rv-reset]").click();await open();};
  const set=async(key,value)=>{await open();await cap(key).selectOption(value);};
  const query=async(q)=>p.locator("#qfQ").fill(q);
  const got=()=>p.locator("#queue .q-item").evaluateAll(els=>els.map(e=>e.dataset.id));
  const expectKeys=async(keys,ordered=false)=>{
    await p.waitForFunction(({wanted,order})=>{const found=[...document.querySelectorAll("#queue .q-item")].map(x=>x.dataset.id);return JSON.stringify(order?found:found.sort())===JSON.stringify(order?wanted:[...wanted].sort());},{wanted:keys.map(k=>ids[k]),order:ordered});
    A.match(await p.locator("#qfScopeNote").innerText(),new RegExp("(?:Показано|Showing) "+keys.length+" (?:из|of) "));
  };
  await load();
  const defaultOrder=await got(),rawOrder=(await state()).works.map(w=>w.id);A.equal(defaultOrder.length,fixtures.length);
  A.equal(await p.locator("#qAdvanced").evaluate(e=>e.open),false);
  await open();await set("date","today");await expectKeys(["a","f","j"]);
  await set("date","last7");await expectKeys(["a","b","f","i","j"]);
  await set("date","none");await expectKeys(["d","e","g","h"]);
  await set("date","range");await cap("from").fill(minute(0,1));await cap("to").fill(minute(0,1));await expectKeys(["a","f"]);
  await cap("from").fill(minute(0,2));await expectKeys([]);A.ok(await p.locator("#qAdvancedError").isVisible());
  await cap("from").fill(minute(0,1));await expectKeys(["a","f"]);
  await set("grade","4.5");await set("sort","student-asc");await set("search","student");await expectKeys(["a","f"],true);
  await query("  елКИН   артЁМ  ");await expectKeys(["a"],true);
  await query("");await set("date","all");await set("grade","all");
  await query("елкин");await expectKeys(["a"]); // not the unrelated filenames
  await set("search","file");await expectKeys(["b","e"]);
  await set("search","all");await expectKeys(["a","b","e"]);
  await query("");await set("grade","none");await expectKeys(["d","e","g"]);
  await set("grade","4.27");await expectKeys(["h"]);
  await set("grade","all");await set("sort","newest");
  const stable=fixtures.filter(f=>["a","f"].includes(f.key)).sort((x,y)=>rawOrder.indexOf(ids[x.key])-rawOrder.indexOf(ids[y.key])).map(f=>f.key);
  await expectKeys(["j",...stable,"b","i","c",...fixtures.filter(f=>!f.date).sort((x,y)=>rawOrder.indexOf(ids[x.key])-rawOrder.indexOf(ids[y.key])).map(f=>f.key)],true);
  await set("sort","oldest");A.equal((await got())[0],ids.c);
  await set("sort","grade-desc");A.equal((await got())[0],ids.b);A.ok([ids.d,ids.e,ids.g].includes((await got()).at(-1)));
  await set("sort","grade-asc");await expectKeys([...fixtures].sort((a,b)=>(a.grade??Infinity)-(b.grade??Infinity)||rawOrder.indexOf(ids[a.key])-rawOrder.indexOf(ids[b.key])).map(f=>f.key),true);
  await set("sort","student-desc");A.equal((await got())[0],ids.c);A.equal((await got()).at(-1),ids.e);
  await reset();A.deepEqual(await got(),defaultOrder);
  await p.locator('[data-qst="error"]').click();await expectKeys(["g"]);
  await p.locator('[data-qst="pending"]').click();await expectKeys(["d","e","g","h"]);
  await p.locator('[data-qst="look"]').click();await expectKeys(["f"]);
  await reset();
  // Date, final grade, explicit status, group, assignment and existing tags compose.
  await set("date","today");await set("grade","4.5");await p.locator('[data-qst="done"]').click();
  await p.locator("#qfGroup").selectOption("QA 1");await p.locator("#qfSet").selectOption("__free");
  await p.locator('[data-filter-tag="retake"]').click();await expectKeys(["a"]);
  A.match(await p.locator("#qfScopeNote").innerText(),/только список/);
  const runText=await p.locator("#runBtn").innerText();A.ok(runText.includes("QA 1")||runText.includes("оставшиеся"));
  // A filter does not automatically launch or change the selection of bulk actions.
  await p.locator("#runPick").click();await p.locator("#pickModal").waitFor();
  A.ok(await p.locator("#pkGo").innerText());await p.locator("#pkCancel").click();
  await p.locator("#pickModal").waitFor({state:"detached"});
  await reset();await set("date","range");await cap("from").fill(advanced.from);await cap("to").fill(advanced.to);
  await set("search","student");await set("grade","4.5");await set("sort","student-asc");await expectKeys(["a","f"],true);
  // Real filtered navigation, preserving local drafts, without changing grades.
  await p.locator('#queue .q-item[data-id="'+ids.a+'"] .q-name').click();
  await p.locator("#drawerBody h2").filter({hasText:"Ёлкин"}).waitFor();
  await p.locator("#reviewSkip").click();await p.locator("#drawerBody h2").filter({hasText:"Смирнова"}).waitFor();
  await p.locator("#reviewPrevious").click();await p.locator("#drawerBody h2").filter({hasText:"Ёлкин"}).waitFor();
  await p.locator("#drawerClose").click();
  // Save through actual UI and restart process: no browser-only fake persistence.
  await p.locator("[data-rv-save]").click();await p.locator("#atIn").fill("Две работы");await p.locator("#atOk").click();
  await p.locator('[data-rv-apply]').filter({hasText:"Две работы"}).waitFor();
  const stored=(await state()).review_presets.find(x=>x.name==="Две работы");
  A.deepEqual(stored.advanced,advanced);A.ok(!(await state()).review_presets.find(x=>x.name===legacy.name).advanced);
  await A.rejects(server.api("review_preset",{action:"add",preset:{...stored,name:"bad fixture",advanced:{...advanced,from:"2026-02-31T12:00"}}}));
  if(process.env.PV_QUEUE_CAPTURES){fs.mkdirSync(process.env.PV_QUEUE_CAPTURES,{recursive:true});await p.locator("#qFilters").scrollIntoViewIfNeeded();await p.screenshot({path:path.join(process.env.PV_QUEUE_CAPTURES,"queue-advanced-ru.png"),animations:"disabled"});}
  A.deepEqual(await persisted(),before,"Filters/navigation changed a grading outcome before restart");
  await p.goto("about:blank");await server.stop();server=await pool.server(profile);await load();
  await p.locator('[data-rv-apply]').filter({hasText:"Две работы"}).click();await expectKeys(["a","f"],true);A.equal(await cap("date").inputValue(),"range");
  await p.locator('[data-rv-apply]').filter({hasText:legacy.name}).click();await expectKeys(["a","b"]);await open();A.equal(await cap("sort").inputValue(),"default");A.equal(await cap("date").inputValue(),"all");
  await reset();
  await server.api("set_settings",{settings:{ui_language:"en"}});await load();await p.setViewportSize({width:390,height:800});
  await p.locator('[data-rv-apply]').filter({hasText:"Две работы"}).click();await expectKeys(["a","f"],true);
  A.match(await p.locator("#qAdvanced summary").innerText(),/Advanced filters/);
  A.match(await p.locator("#qfScopeNote").innerText(),/Queue filters affect the list only/);
  A.ok(await p.locator("#qAdvanced").evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  if(process.env.PV_QUEUE_CAPTURES){await p.locator("#qAdvanced").scrollIntoViewIfNeeded();await p.screenshot({path:path.join(process.env.PV_QUEUE_CAPTURES,"queue-advanced-mobile-en.png"),animations:"disabled"});}
  A.deepEqual(await persisted(),before,"Filters/navigation changed a grading outcome");
  A.deepEqual(errors,[]);
  A.ok(!methods.some(m=>/\/api\/(start_check|enqueue|set_override|doc_save|chat_send)$/.test(m)));
  console.log("PASS real queue: local inclusive dates, no date, final grades incl hundredths, normalized identity/file search, stable sorting, tags/group/assignment/status, previous/next, legacy/new presets persisted after restart, RU/EN mobile, no grade changes or launches.");
 }finally{await browser?.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
