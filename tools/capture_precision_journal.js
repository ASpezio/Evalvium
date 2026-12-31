"use strict";
// Screenshots for the docs, using the current app/engine, no real data, internet,
// model requests or system file dialogs. A fresh throwaway profile is mandatory.
// CARGO_TARGET_DIR=... PLAYWRIGHT_BROWSERS_PATH=... node tools/capture_precision_journal.js OUTPUT_DIR
const fs = require("node:fs"), os = require("node:os"), path = require("node:path"), assert = require("node:assert/strict");
const {execFileSync} = require("node:child_process");
const {chromium} = require("playwright"), pool = require("./audit_smoke_server")();
const out = path.resolve(process.argv[2] || "docs/screenshots");
const group="ИС-21", subject="Информатика", semester="1 семестр 2026/27";
const students=["Громобоева Таисия","Лесовиков Мирон","Медовикова Соня","Пряничков Тихон","Рябинкина Марфа","Синичкин Елисей","Ягодкина Ульяна","Черничкин Федот"];
// Reproduce the familiar fictitious documentation dataset, including fractional
// and low grades. The second sample (practical assignment chart) illustrates an
// earlier grading state of the same classroom, with four completed submissions.
const grades=[[5,3,5,4,4,5],[4.5,5,4,4,5,4],[3,4,5,3,3,5],[5,5,4,4,5,4],[4.5,4,4,5,4,5],[2,5,3,3,5,4],[5,4,4,5,4,4],[4.5,4,5,4,5,3]];
const competencyPoints=[[2,4,4],[0,4,4],[0,4,1],[2,4,4],[1,4,3],[0,4,0],[2,4,4],[0,4,4]];
const competencyCodes=["ОК-01","ПК-1","ПК-2"], maxPoints=[2,4,4], criteria=["Объяснение метода","Точность вычислений","Проверка результата"];
const codes=Array.from({length:6},(_,i)=>"ПР"+(i+1));
const dates=["2026-09-02","2026-09-04","2026-09-06","2026-09-08","2026-09-10","2026-09-12"];
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"Evalvium-demo-")), profile=path.join(temp,"profile");
const manifest={fixture:{group,subject,semester,students,grades,competencyPoints,dates},screens:{}};
(async()=>{
 let browser;
 try {
  fs.mkdirSync(out,{recursive:true});
  let server=await pool.server(profile);
  await server.api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
  await server.api("group_save",{name:group,program:"СПО-9"});
  await server.api("journal_roster",{group,names:students});
  await server.api("journal_semester_periods",{periods:[{name:semester,start:"2026-09-01",end:"2027-01-31",groups:[group]}]});
  for(let i=0;i<codes.length;i++){
   const code=codes[i], issued=dates[i];
   await server.api("journal_topic",{group,code,topic:{kind:"work",title:code,subject,semester,issued}});
   await server.api("journal_lesson",{group,subject,date:issued,note:"Практика"});
   const marks=students.map((student,n)=>({student,date:issued,mark:(n+i*2)%9===3?"н":(n*2+i)%11===2?"у":(n+i)%6===1?"+-":"+"}));
   await server.api("journal_marks",{group,marks});
   for(let n=0;n<students.length;n++)await server.api("journal_set",{group,student:students[n],code,grade:grades[n][i]});
  }
  // Synthetic saved-journal evidence, written while the demo server is stopped.
  // The actual Rust parser, matrix calculation and renderer read this fixture;
  // do not simulate the response or alter the displayed DOM.
  await server.stop();
  const journal=path.join(profile,"journal.json"),doc=JSON.parse(fs.readFileSync(journal,"utf8"));
  for(const entry of doc.entries){
   const n=students.indexOf(entry.student), i=codes.indexOf(entry.code);
   if(entry.group!==group||n<0||i<0)continue;
   entry.date=Date.parse(dates[i]+"T13:00:00Z")/1000;
   if(i===0)entry.learning={scores:competencyCodes.map((code,k)=>({code,criterion:criteria[k],points:competencyPoints[n][k],max:maxPoints[k]}))};
  }
  fs.writeFileSync(journal,JSON.stringify(doc));
  server=await pool.server(profile);
  browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM ||undefined});
  const page=await browser.newPage({viewport:{width:1480,height:1240},deviceScaleFactor:1,reducedMotion:"reduce",colorScheme:"light"});
  const errors=[];page.on("pageerror",e=>errors.push(String(e)));page.setDefaultTimeout(30000);
  await page.route("**/*",route=>{const url=route.request().url();return new URL(url).origin===server.base||url.startsWith("data:")||url.startsWith("blob:")?route.continue():route.abort();});
  const load=async()=>{await page.goto(server.base,{waitUntil:"domcontentloaded",timeout:45000});await page.locator('#app[data-style="precision"] .page-head').waitFor();await page.evaluate(()=>document.fonts.ready);};
  const go=async view=>{await page.locator('[data-view="'+view+'"]').click();await page.locator('.step[data-view="'+view+'"][aria-current="page"]').waitFor();};
  const idle=async()=>{await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));await page.mouse.move(1,1);};
  // Record current bounding boxes for documentation's responsive close-ups.
  // Coordinates use output-image pixels, not browser window coordinates.
  const shot=async(name,selectors={},crop=null,metadata={})=>{
   const element=crop?page.locator(crop).first():null;
   if(element)await element.scrollIntoViewIfNeeded();
   await idle();
   const filename=path.join(out,name), raw=name.endsWith(".webp")?filename+".png":filename;
   if(element)await element.screenshot({path:raw,animations:"disabled"});else await page.screenshot({path:raw,animations:"disabled"});
   const origin=element?await element.boundingBox():{x:0,y:0,width:page.viewportSize().width,height:page.viewportSize().height};
   assert.ok(origin);
   const boxData=await page.evaluate(({selectors,origin})=>Object.fromEntries(Object.entries(selectors).map(([name,selector])=>{
    const e=document.querySelector(selector);if(!e)return [name,null];const r=e.getBoundingClientRect();return[name,{x:Math.round(r.x-origin.x),y:Math.round(r.y-origin.y),w:Math.round(r.width),h:Math.round(r.height),text:e.innerText?.trim().slice(0,1200)||e.getAttribute("aria-label")||""}];
   })),{selectors,origin});
   if(name.endsWith(".webp")){execFileSync("convert",[raw,"-define","webp:lossless=true",filename]);fs.unlinkSync(raw);}
   manifest.screens[name]={size:execFileSync("identify",["-format","%wx%h",filename],{encoding:"utf8"}),boxes:boxData,...metadata};
   console.log(name,manifest.screens[name].size);
  };
  await load();await go("journal");
  await page.locator("#jBody .jt td.cell").first().waitFor();
  assert.equal(await page.locator("#jBody .jt tbody tr").count(),students.length);
  await shot("journal.png",{head:".page-head",semester:"#jfSem",subject:"#jfSub",mode:"#jMode",practice:"#jPractice",search:"#jwQuery",table:"#jBody .jt",headers:"#jBody .jt thead",firstCell:".jt td.cell",example:'td.cell[data-s="Громобоева Таисия"][data-c="ПР4"]',allGrades:'.jt tbody',legend:'.j-legend'});
  await page.locator('#jMode [data-m="att"]').click();await page.locator(".jt.att td.acell").first().waitFor();
  for(const c of ["+","+-","н","у"])assert.ok((await page.locator(".jt.att td.acell").allTextContents()).some(t=>t.trim()===c));
  await shot("attendance.png",{mode:"#jMode",table:'.jt.att',dateHeaders:'.jt.att thead',rows:'.jt.att tbody',legend:'.a-help',present:'.jt.att td.acell.a-in',late:'.jt.att td.acell.a-late',absent:'.jt.att td.acell.a-out',excused:'.jt.att td.acell.a-exc',firstClass:'.jt.att [data-lesson="0"]'});
  await page.locator('#jMode [data-m="grades"]').click();
  await page.setViewportSize({width:1480,height:1040});await page.locator("#jAn").click();await page.locator(".js-kpi").waitFor();
  const statistics=await page.locator(".js-kpi").innerText();
  assert.match(statistics,/48\s+оценок/u);
  // Hide the optional narrative using the real chart picker. This leaves
  // both requested graphs and their explanations fully visible in one frame.
  await page.locator("#jsPick").click();
  await page.locator('[data-ps="insights"]').uncheck();
  await page.locator("#pkOk").click();await page.locator("#pkOk").waitFor({state:"detached"});
  await shot("stats.png",{modal:'.js-modal',filters:'.an-filters',kpi:'.js-kpi',dist:'.js-chart:has([data-png="dist"])',debts:'.js-chart:has([data-png="debts"])',profile:'[data-ji-profile]'},null,{statistics});
  await page.locator("[data-ji-student]").selectOption(students[0]);
  assert.equal(await page.locator("[data-ji-profile-result] tbody tr").count(),codes.length);
  await shot("journal-student.png",{head:'.ji-profile-head',student:'[data-ji-student]',topic:'[data-ji-topic]',rows:'[data-ji-profile-result] tbody',firstRow:'[data-ji-profile-result] tbody tr',legend:'[data-ji-profile-result] > p:last-child'},'[data-ji-profile]');
  await page.click("#jsClose");await page.locator(".js-modal").waitFor({state:"detached"});
  // The actual matrix scroll area is capped at 36vh. A taller screenshot
  // viewport permits a complete modal crop, rather than cutting off its totals.
  await page.setViewportSize({width:1480,height:1880});
  await page.locator("#jFgos").click();await page.locator(".ji-matrix tbody tr").first().waitFor();
  const matrix=await server.api("learning",{group});assert.deepEqual(matrix.codes,competencyCodes);assert.equal(matrix.total.cells[2].points,24);assert.equal(matrix.total.cells[2].max,32);
  await shot("competencies.png",{head:'.modal:has(#fgOut) .modal-head',scope:'#fgGroup',table:'.ji-matrix table',labels:'.ji-matrix thead',example:'.ji-matrix tbody tr:nth-child(3) td:nth-last-child(1)',total:'.ji-matrix tfoot',actions:'.modal:has(#fgOut) .modal-foot'},'.modal:has(#fgOut)',{groupTotals:matrix.total.cells.map(c=>({points:c.points,max:c.max,pct:c.pct}))});
  await page.locator(".modal:has(#fgOut) [data-close]").click();await page.locator("#fgOut").waitFor({state:"detached"});
  await page.setViewportSize({width:1480,height:1040});
  // A real Word export; the only path shown refers to the throwaway example in
  // the OS's temporary directory, never a user's path or an internal workspace.
  await go("report");const exported=path.join(temp,"Учебная ведомость.docx");
  page.once("dialog",d=>d.accept(exported));await page.click('[data-exp="docx"]');await page.locator(".pg-veil #pgOk").waitFor();
  assert.ok(fs.statSync(exported).size>0);await shot("export-result.png",{head:'.pg-veil .modal-head',status:'.pg-done',file:'#pgBody p',actions:'#pgFoot'},'.pg-veil .modal');
  await page.locator("#pgOk").click();await page.locator(".pg-veil").waitFor({state:"detached"});
  // A second synthetic snapshot, demonstrating the three disjoint statuses in
  // the actual interactive gradebook chart. Use identical input for all states.
  const practiceGrades=[5,null,3,4,4,2,null,2];
  for(let i=0;i<students.length;i++)await server.api("journal_set",{group,student:students[i],code:"ПР4",grade:practiceGrades[i]});
  await page.reload({waitUntil:"domcontentloaded",timeout:45000});await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("journal");await page.locator("#jPractice").click();
  const practice=page.locator(".modal:has(.practice-chart)");await practice.waitFor();
  const statusCases=[["done","poster",4],["missing","missing",2],["look","review",2]];
  for(const [status,label,count] of statusCases){
   await practice.locator('.pc-counts button[data-practice="3"][data-status="'+status+'"]').click();
   assert.equal(await practice.locator(".pc-list li").count(),count);
   await shot("journal-practice-"+label+".webp",{head:'.modal:has(.practice-chart) .modal-head',legend:'.pc-legend',bars:'.pc-bars',topic:'.pc-row:nth-child(4) .pc-topic',done:'.pc-bar [data-practice="3"][data-status="done"]',missing:'.pc-bar [data-practice="3"][data-status="missing"]',look:'.pc-bar [data-practice="3"][data-status="look"]',counts:'.pc-row:nth-child(4) .pc-counts',list:'.pc-list',rows:'.pc-list ul',first:'.pc-list li:first-child'},'.modal:has(.practice-chart)',{selection:status,topic:"ПР4",count,rows:await practice.locator(".pc-list li").allInnerTexts()});
  }
  await practice.locator("[data-close]").click();await practice.waitFor({state:"detached"});
  // Additional web-poster frames are current app screenshots, not replacement
  // videos. Leave the existing documentation animations untouched.
  await page.locator('[data-jexp="preview"]').click();
  await page.locator(".jp .jp-grid").first().waitFor();
  if(await page.locator("#jp-competencies").isChecked())await page.locator("#jp-competencies").uncheck();
  if(await page.locator("#jp-attendance").isChecked())await page.locator("#jp-attendance").uncheck();
  await page.locator('.jp [data-save-layout="xlsx"]:enabled').waitFor();
  await shot("journal-export-poster.webp",{head:'.jp .modal-head',options:'.jp-opts',formats:'.jp-nav',sheet:'.jp-grid',actions:'.jp .modal-foot'},'.jp .modal');
  await page.locator("#jpClose").click();await page.locator("#jpClose").waitFor({state:"detached"});
  await server.api("journal_roster",{group,names:students,variants:Object.fromEntries(students.map((name,i)=>[name,String(i+1)]))});
  await page.reload({waitUntil:"domcontentloaded",timeout:45000});await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("journal");
  await page.locator("#jRoster").click();await page.locator("#drawer.on #rgBody tr").first().waitFor();
  assert.equal(await page.locator("#rgBody tr").count(),students.length);
  await shot("journal-entry-live-poster.webp",{drawer:'#drawer.on',group:'#rgName',students:'#rgBody',save:'#rgSave'});
  await page.locator("#drawerClose").click();await page.locator("#drawer.on").waitFor({state:"detached"});
  // Real user-facing migration, confirmation, and stable Settings detail.
  await page.locator("#setBtn").click();await page.getByText("Формат рабочего журнала",{exact:true}).click();
  const storage=page.locator("#journalStorage"), status=storage.locator("#journalStorageStatus");
  await page.waitForFunction(()=>document.querySelector("#journalStorageStatus")?.textContent.includes("формат: JSON"));
  await storage.locator("#journalToSql").click();await page.getByRole("alertdialog",{name:"Перенести журнал в SQLite?"}).getByRole("button",{name:"Перенести журнал",exact:true}).click();
  await page.locator(".ask-veil").waitFor({state:"detached"});
  await page.waitForFunction(()=>document.querySelector("#journalStorageStatus")?.textContent.includes("формат: SQLite"));
  assert.equal((await server.api("journal_storage_status")).backend,"sqlite");
  await storage.locator("summary").click();await storage.locator("summary").click();
  await page.waitForFunction(()=>document.querySelector("#journalStorageStatus")?.textContent.startsWith("Текущий формат: SQLite"));
  await shot("journal-storage-sqlite.png",{title:'#journalStorage summary',format:'#journalStorageStatus',toSql:'#journalToSql',toJson:'#journalToJson'},'#journalStorage');
  assert.equal((await status.innerText()).trim(),"Текущий формат: SQLite.");
  assert.deepEqual(errors,[]);
  // Exclude the actual temporary export path from the machine-readable manifest.
  if(manifest.screens["export-result.png"].boxes.file)manifest.screens["export-result.png"].boxes.file.text="temporary synthetic example: Учебная ведомость.docx";
  fs.writeFileSync(path.join(out,"journal-capture-metadata.json"),JSON.stringify(manifest,null,2));
  console.log("OK: current Precision UI, verified real calculations, chart selections, export and storage migration.");
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
