"use strict";
// Реальные действия клавиатурой, не подмена обработчиков. Только временный профиль.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-keyboard-")),g="Synthetic group",a="Student A",b="Student B",sem="QA term";
 let browser;
 try{
  const {base,api}=await pool.server(path.join(tmp,"profile"),process.env.PV_REDESIGN_SERVER||process.env.PV_BASELINE_SERVER);
  await api("set_settings",{settings:{onboarded:true,ui_language:"en",look_style:"precision",theme:"precision-dark",font_size:18,animations:false,sound:false,updates:{mode:"manual"}}});
  await api("journal_roster",{group:g,names:[a,b]});
  for(const code of ["QA 1","QA 2"])await api("journal_topic",{group:g,code,topic:{kind:"work",semester:sem,issued:"2026-03-01"}});
  await api("journal_set",{group:g,student:a,code:"QA 1",grade:4,comment:"A"});
  await api("journal_set",{group:g,student:b,code:"QA 2",grade:5,comment:"B"});
  for(const date of ["2026-03-01","2026-03-02"])await api("journal_lesson",{group:g,date,note:"Synthetic attendance"});
  browser=await chromium.launch();
  const page=await browser.newPage({viewport:{width:1040,height:680},reducedMotion:"reduce"}),errors=[];
  page.setDefaultTimeout(10000);page.on("pageerror",e=>errors.push(String(e)));
  await page.route("**/*",route=>route.request().url().startsWith(base)||route.request().url().startsWith("data:")||route.request().url().startsWith("blob:")?route.continue():route.abort());
  await page.goto(base);await page.locator('[data-view="journal"]').focus();await page.keyboard.press("Enter");
  await page.locator(".jt td.cell").first().waitFor();
  const focus=()=>page.evaluate(()=>{const t=document.activeElement;return [t.dataset.s,t.dataset.c||t.dataset.d]});
  const stop=()=>page.locator(".jt td.cell[tabindex='0']");
  assert.equal(await stop().count(),1);await stop().focus();assert.deepEqual(await focus(),[a,"QA 1"]);
  assert.match(await stop().getAttribute("aria-label"),/Enter or Space/);
  await page.keyboard.press("ArrowRight");assert.deepEqual(await focus(),[a,"QA 2"]);
  await page.keyboard.press("ArrowDown");assert.deepEqual(await focus(),[b,"QA 2"]);
  await page.keyboard.press("ArrowLeft");assert.deepEqual(await focus(),[b,"QA 1"]);
  await page.keyboard.press("ArrowUp");assert.deepEqual(await focus(),[a,"QA 1"]);
  await page.keyboard.press("Enter");await page.waitForFunction(()=>document.activeElement?.id==="jcAny");
  await page.keyboard.insertText("3.75");
  const save=page.waitForResponse(r=>r.url().endsWith("/api/journal_set")&&r.ok());
  await page.keyboard.press("Enter");await save;
  await page.waitForFunction(()=>document.activeElement?.matches(".jt td.cell")&&document.activeElement.dataset.s==="Student A"&&document.activeElement.dataset.c==="QA 1");
  const record=async()=> (await api("journal")).groups.find(x=>x.name===g).students;
  assert.equal((await record()).find(s=>s.name===a).cells["QA 1"].grade,3.75);
  await page.keyboard.press("Space");await page.waitForFunction(()=>document.activeElement?.id==="jcAny");
  await page.keyboard.press("Escape");await page.waitForFunction(()=>document.activeElement?.matches(".jt td.cell"));assert.deepEqual(await focus(),[a,"QA 1"]);
  // Filter away the current roving entry; tab stop moves to a visible row, not a hidden cell.
  await page.locator("#jwQuery").fill(b);assert.equal(await stop().count(),1);assert.equal(await stop().getAttribute("data-s"),b);
  await page.locator("#jwQuery").fill("no matching student");assert.equal(await stop().count(),0);
  await page.locator("#jwQuery").fill("");assert.equal(await stop().count(),1);
  // A sort changes row indexes, not the remembered student/topic.
  await stop().focus();const previous=await focus();
  await page.evaluate(()=>renderJournal());await page.waitForFunction(()=>document.activeElement?.matches(".jt td.cell"));
  assert.deepEqual(await focus(),previous);
  // Russian labels and semantics. Attendance retains direct hotkeys plus a single tab stop.
  await page.evaluate(()=>{PVI18n.setLanguage("ru");go("journal");});await page.locator(".jt td.cell").first().waitFor();
  assert.match(await stop().getAttribute("aria-label"),/Enter или пробел/);
  await page.locator('#jMode [data-m="att"]').click();const attendance=page.locator(".jt.att td.acell[tabindex='0']");
  assert.equal(await attendance.count(),1);await attendance.focus();assert.deepEqual(await focus(),[a,"2026-03-01"]);
  const mark=page.waitForResponse(r=>r.url().endsWith("/api/journal_marks")&&r.ok());await page.keyboard.press("A");await mark;
  assert.equal((await record()).find(s=>s.name===a).att["2026-03-01"],"н");
  assert.deepEqual(await focus(),[b,"2026-03-01"]);
  await page.keyboard.press("ArrowRight");assert.deepEqual(await focus(),[b,"2026-03-02"]);
  assert.equal(await attendance.count(),1);assert.deepEqual(errors,[]);
  console.log("OK: Precision grade cell arrows+Enter+save, Space+Escape restore focus, filtered/sorted roving tab stop, RU/EN labels, attendance hotkeys and focus.");
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true})}
})().catch(err=>{console.error(err);process.exitCode=1;});
