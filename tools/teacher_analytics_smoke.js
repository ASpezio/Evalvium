// End-to-end, synthetic local profile only; no external model or school records.
"use strict";
const A=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),{execFileSync}=require("node:child_process");
const {chromium}=require("playwright"),servers=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-teacher-analytics-")),profile=path.join(tmp,"profile"),file=path.join(profile,"journal.json");
 const group="Учебная демогруппа",other="Other fixture",one="001",two="Пример Два",three="Без данных",term="I (2026/27)",subject="Демо-предмет";
 let browser;
 try{
  const spawn=()=>servers.server(profile,process.env.PV_ANALYTICS_DEVSERVER||servers.app);
  let s=await spawn();
  await s.api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},journal_opts:{text_rules:[{text:"FIXTURE-EXCLUDE",as:"debt_drop"}]},sound:false,animations:false}});
  for(const g of [group,other]){const params={group:g,names:g===group?[one,two,three]:["Out-of-scope student"]};
   const plan=await s.api("operation_preview",{target:"journal_roster",params});await s.api("operation_apply",{target:"journal_roster",params,revision:plan.revision});}
  const topic=(code,semester=term,subj=subject,issued="2026-09-10",deadline="2026-09-15",g=group)=>s.api("journal_topic",{group:g,code,topic:{title:code,semester,subject:subj,kind:"work",issued,deadline}});
  const grade=(code,student,n,g=group)=>s.api("journal_set",{group:g,student,code,grade:n});
  await topic("A1");await topic("A2");await topic("A3");await topic("Лишь будущее",term,subject,"2099-12-01","2099-12-15");
  await topic("Outside subject",term,"Другой предмет");await topic("Outside term","II (2025/26)");await topic("Other assignment",term,subject,"2026-09-10","2026-09-15",other);
  await grade("A1",one,5);await grade("A1",two,3.5);await grade("A2",one,4);await grade("A2",three,0);await grade("A3",two,2);await grade("A3",three,5);
  await grade("Outside subject",one,2);await grade("Outside term",one,2);await grade("Other assignment","Out-of-scope student",5,other);
  await s.stop();const doc=JSON.parse(fs.readFileSync(file,"utf8"));
  const at=(p,code)=>{const e=doc.entries.find(x=>x.group===group&&x.student===p&&x.code===code);A.ok(e,code+" retained");return e;};
  const criterion=(criterion,max,points)=>({criterion,max,points});
  const day=d=>Date.parse("2026-09-"+d+"T13:00:00Z")/1000;
  Object.assign(at(one,"A1"),{learning:{criteria:[criterion("Расчёт",4,0),criterion("Units",2,null)]},date:day(18)});
  Object.assign(at(two,"A1"),{learning:{criteria:[criterion("Расчёт",4,3),criterion("Units",2,2)]},date:day(19)});
  Object.assign(at(one,"A2"),{learning:{criteria:[criterion("Расчёт",10,8)]},date:day(20)});
  Object.assign(at(two,"A3"),{learning:{scores:[{...criterion("Расчёт",4,2),code:"C1"},{...criterion("Расчёт",4,2),code:"C2"}]},date:day(20)});
  Object.assign(at(three,"A3"),{comment:"FIXTURE-EXCLUDE",date:day(21)});
  Object.assign(at(one,"Outside subject"),{learning:{criteria:[criterion("SCOPE LEAK",5,5)]}});
  fs.writeFileSync(file,JSON.stringify(doc));s=await spawn();const before=fs.readFileSync(file);
  browser=await chromium.launch();const page=await browser.newPage({viewport:{width:1250,height:840},reducedMotion:"reduce"}),errs=[];
  page.setDefaultTimeout(7500);page.on("pageerror",e=>errs.push(e.message));await page.route("**/*",r=>new URL(r.request().url()).origin===s.base?r.continue():r.abort());
  await page.goto(s.base);await page.locator('[data-view="journal"]').first().click();
  const field=k=>page.locator('[data-ta-field="'+k+'"]'),sel=(k,label)=>field(k).selectOption({label}),section=k=>page.locator("[data-ta-"+k+"]");
  const modal=page.locator(".modal-veil").filter({has:page.locator("[data-ta]")});
  for(const lang of ["ru","en"]){
   if(lang==="en"){await page.click("#setBtn");await page.selectOption("#drawer.on #sLanguage","en");await page.waitForFunction(()=>PVI18n.getLanguage()==="en");await page.click("#drawer.on #drawerClose");await page.locator("#drawer.on").waitFor({state:"detached"});}
   const any=lang==="en"?"All":"Все";
   await page.click("#jTeacherOverview");await field("group").waitFor();await sel("group",group);await sel("year","2026/27");await sel("term",term);await sel("subject",subject);await sel("student",one);
   A.equal(await modal.locator("h2").innerText(),lang==="en"?"Teacher overview":"Обзор преподавателя");
   A.deepEqual(await section("dist").locator(".ta-bar strong").allTextContents(),["1","1","1","1"]);
   A.deepEqual(await section("trend").locator("tbody tr").allTextContents(),["2026-09-1851","2026-09-2041"]);
   const heat=section("matrix").locator(".ta-heat"),rows=heat.locator("tbody tr"),find=name=>rows.filter({has:page.getByRole("rowheader",{name,exact:true})});
   await page.setViewportSize({width:390,height:780});
   A.ok(await modal.evaluate(e=>{const box=e.querySelector(".modal-body");return box.clientWidth<=innerWidth&&box.scrollWidth<=box.clientWidth+1;}),"Narrow overview overflowed horizontally");
   const debtTable=section("debts").locator(".tp-table");
   A.ok(await debtTable.locator("thead th:last-child").evaluate(e=>getComputedStyle(e).whiteSpace==="nowrap"&&e.getBoundingClientRect().width>=80),"Due header collapsed on narrow viewport");
   A.ok(await debtTable.evaluate(e=>e.closest(".ji-scroll").scrollWidth>=e.getBoundingClientRect().width-1));
   await page.setViewportSize({width:1250,height:840});
   A.equal(await rows.count(),3);A.equal(await heat.locator("thead th").count(),5);
   A.equal(await find(one).locator(".ta-low").count(),1);A.match(await find(one).locator(".ta-low").innerText(),/^0%/);
   A.equal(await find(one).locator(".ta-na").count(),2);A.match(await find(one).locator(".ta-high").innerText(),/^80%/);
   A.match(await find(two).locator(".ta-mid").first().innerText(),/^75%/);A.equal(await find(three).locator(".ta-na").count(),4);
   A.equal(await section("debts").getByText("Лишь будущее",{exact:false}).count(),0);
   await sel("reason",lang==="en"?"Returned":"На доработку");await section("debts").getByRole("button",{name:three,exact:true}).click();
   A.equal(await field("student").locator("option:checked").textContent(),three);A.equal(await section("trend").locator("svg").count(),0);
   await sel("reason",any);
   const options=await field("assignment").locator("option").allTextContents();await sel("assignment",options.find(x=>x.startsWith("A1 ·")));
   A.equal(await field("rubric").locator("option").count(),2);await field("rubric").selectOption({index:1});A.equal(await heat.locator("thead th").count(),3);
   await sel("assignment",any);await sel("rubric",any);A.equal(await heat.locator("thead th").count(),5);
   const out=path.join(tmp,"heatmap-"+lang+".xlsx");page.once("dialog",d=>d.accept(out));const saved=page.waitForResponse(r=>r.url().endsWith("/api/stats_export"));await section("export").click();A.deepEqual(await (await saved).json(),{path:out});
   const excel=JSON.parse(execFileSync(process.env.PYTHON||"python3",[path.join(__dirname,"teacher_analytics_xlsx.py"),out],{encoding:"utf8"}));
   A.deepEqual(excel.sheets,lang==="en"?["Heatmap","Scores","Legend"]:["Карта","Данные","Легенда"]);A.equal(excel.gray,7);
   await page.locator(".pg-veil #pgOk").click();await page.locator(".pg-veil").waitFor({state:"detached"});
   await modal.locator("[data-close]").click();await modal.waitFor({state:"detached"});
  }
  const edges=await page.evaluate(()=>{
   const excluded=[null,{grade:null},{grade:0,returned:true},{grade:5,stale_grade:true},{grade:2,missing_two:true},{grade:4,grade_excluded:true}].map(c=>TeacherAnalytics.observed(c));
   const years=[{semester:"II · 2025/26",issued:"2027-01-15"},{issued:"2027-01-15"},{issued:"2026-09-10"},{}].map(t=>TeacherAnalytics.year(t));
   const topics=[{code:"X"}],list=Array.from({length:101},(_,i)=>({criterion:"c"+i,max:4,points:i===0?0:null}));
   const model=TeacherAnalytics.compute({students:[{name:"001",cells:{X:{grade:5,learning:{criteria:list}}}}]},topics,null,null);
   const sh=TeacherAnalytics.workbook(model,"demo");
   return {excluded,years,n:model.columns.length,sheetWidths:sh.slice(0,2).map(s=>s.heads.length),remainingCells:sh[1].rows[0].length};
  });
  A.deepEqual(edges,{excluded:Array(6).fill(null),years:["2025/26","2026/27","2026/27",""],n:101,sheetWidths:[101,2],remainingCells:2});
  A.deepEqual(fs.readFileSync(file),before,"Read-only overview altered a journal entry");
  const checked=await s.api("journal",{learning:true,missing_two:false}),cg=checked.groups.find(x=>x.name===group);
  A.equal(cg.students.find(x=>x.name===one).cells.A1.grade,5);A.equal(cg.students.find(x=>x.name===three).cells.A3.grade_excluded,true);A.deepEqual(errs,[]);
  console.log("RU and EN teacher overview: grade distribution, dated trend, returned/future work, scoped and legacy rubric evidence, two real XLSX files/fills, unchanged manual grade and journal verified.");
 }finally{if(browser)await browser.close();await servers.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
