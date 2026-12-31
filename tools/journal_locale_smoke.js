"use strict";
// Browser entry points and actual local API; no user records or model calls.
const assert=require("node:assert/strict"), fs=require("node:fs"), os=require("node:os"), path=require("node:path");
const {chromium}=require("playwright");
(async()=>{
  const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-jlang-")), servers=require("./audit_smoke_server")(); let browser;
  try {
    const {api,base}=await servers.server(tmp);
    const group="Тестовая группа",student="Журнал",subject="Средний",code="Долги";
    await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,animations:false,updates:{mode:"manual"}}});
    const params={group,names:[student]};const plan=await api("operation_preview",{target:"journal_roster",params});
    await api("operation_apply",{target:"journal_roster",params,revision:plan.revision});
    await api("journal_topic",{group,code,topic:{subject,kind:"work",semester:"1 семестр 2026/27",issued:"2026-09-10"}});
    await api("journal_set",{group,student,code,grade:4.25,comment:"Сохранить"});
    const date="2026-09-10";
    await api("journal_lesson",{group,date,note:"Attendance round-trip"});
    await api("journal_marks",{group,marks:[{student,date,mark:"н"}]});
    const record=()=>api("journal",{});const before=await record();
    browser=await chromium.launch(process.env.PV_CHROMIUM?{executablePath:process.env.PV_CHROMIUM}:{});
    const page=await browser.newPage({viewport:{width:1250,height:840},reducedMotion:"reduce"}),errors=[];
    page.setDefaultTimeout(7500);page.on("pageerror",e=>errors.push(String(e)));
    await page.goto(base);
    // Wait until startup has applied the persisted language and rendered the
    // initial page; otherwise boot can overwrite the test-only live switch.
    await page.locator("#view .page-title").first().waitFor();
    // Use the live switch; setup & its two user-facing pickers have their own integration tests.
    for(const lang of ["en","ru","en"]){
      await page.evaluate(l=>PVI18n.setLanguage(l),lang);
      await page.locator('[data-view="journal"]').click();
      const en=lang==="en",text=(r,e)=>en?e:r;
      await page.locator("#jBody .jt").waitFor();
      assert.equal((await page.locator("#jRoster").innerText()).split(" (")[0],text("Список и варианты","Roster and variants"));
      assert.equal(await page.locator('th[data-topic]').first().getAttribute("data-topic"),code);
      assert.match(await page.locator("#jBody").innerText(),/Журнал/);
      const option=page.locator("#jfSort option").first();assert.equal(await option.innerText(),text("как в списке группы","Roster order"));
      await page.locator('#jMode [data-m="att"]').click(); assert.equal(await page.locator("#aAdd").innerText(),text("Занятие","Class"));
      const cell=page.locator('.jt.att td.acell').first();
      assert.equal((await cell.innerText()).trim(), text("н","A"));
      for(const [mark,label] of [["у",text("у","E")],["",""],["+","+"],["+-","+-"],["н",text("н","A")]]) {
        const saved=page.waitForResponse(r=>r.url().endsWith("/api/journal_marks"));
        await cell.click(); await saved;
        await page.waitForFunction(([d,v])=>S.journal.groups[0].students[0].att[d]===v || (!v && !S.journal.groups[0].students[0].att[d]),[date,mark]);
        assert.equal((await cell.innerText()).trim(),label);
      }
      await page.locator('#jMode [data-m="grades"]').click();
      assert.deepEqual(await page.locator("#jfSem option").evaluateAll(options=>options.map(o=>[o.value,o.textContent])),
        [["",text("все","all")],["1 семестр 2026/27",text("1 семестр","Semester 1")]]);
      await page.click("#jSemesterMap");
      const map=page.locator("[data-jm-code]").first(); await map.waitFor();
      assert.equal(await map.inputValue(),"1 семестр 2026/27");
      assert.deepEqual(await map.locator("option").evaluateAll(options=>options.slice(1).map(o=>[o.value,o.textContent])),[
        ["1 семестр",text("1 семестр","Semester 1")],
        ["2 семестр",text("2 семестр","Semester 2")],
        ["1 семестр 2026/27",text("1 семестр 2026/27","Semester 1 2026/27")]
      ]);
      await page.click("#jmCancel");
      await page.click("#jCols"); assert.equal(await page.locator(".modal-veil.on h2").last().innerText(),text("Столбцы журнала","Gradebook columns"));
      await page.locator("[data-close2]").click();
      await page.click("#jAn");await page.locator(".js-kpi").first().waitFor();
      assert.equal(await page.locator(".js-modal h2").first().innerText(),text("Статистика журнала","Gradebook statistics"));
      assert.ok((await page.locator(".js-modal").innerText()).includes(text("Распределение оценок","Grade distribution")));
      await page.click("#jsClose");await page.locator("#jsClose").waitFor({state:"detached"});
      await page.click("#jAttestation");await page.locator("#atKind").waitFor();
      assert.equal(await page.locator('#atKind option[value="credit"]').innerText(),text("Зачёт","Pass/fail assessment"));
      await page.click("#atClose");await page.locator("#atClose").waitFor({state:"detached"});
      await page.click('[data-jexp="xlsx"]');await page.locator("#jePreview").waitFor();
      assert.equal((await page.locator("#jePreview").innerText()).trim(),text("👁 Предпросмотр выгрузки","Preview export"));
      if(en)assert.match(await page.locator("#jePreview").evaluate(x=>x.closest(".modal").innerText),/Russian column format/);
      await page.click("#jePreview");await page.locator(".jp-grid").first().waitFor();
      assert.equal(await page.locator(".jp h2").innerText(),text("Предпросмотр выгрузки","Export preview"));
      assert.ok((await page.locator(".jp-grid").first().innerText()).includes(student));
      await page.click("#jpClose");await page.locator("#jpClose").waitFor({state:"detached"});
      await page.click("#jSched");await page.locator("#scTabs [data-t]").nth(1).click();
      if(en){
        const result=await page.evaluate(()=>({kind:scKindOf("Lecture 1. Data\nPractical 2. Joins\nFinal test"),nums:scNums("Practical 2. Joins"),plan:scDistribute("Section 1. Data\nLecture 1. Data\nPractical 2. Joins\nFinal test",3,"one",true),pr:calcPresets({topics:[]})[0][1]}));
        assert.equal(result.kind,"Лекция\nПрактика\nТест");assert.equal(result.nums,"2");assert.equal(result.plan.days.flat().at(-1),"Final test");assert.equal(result.pr,"сред(работы; тесты)");
      }
      await page.keyboard.press("Escape");await page.locator("#scTabs").waitFor({state:"detached"});
    }
    const after=await record();
    assert.deepEqual(after.groups,before.groups,"Language changes or previews changed gradebook records");
    assert.deepEqual(errors,[]);
    console.log("Gradebook: EN → RU → EN, grades/attendance/statistics/assessment/export/schedule, raw roster and grades intact.");
  }finally{if(browser)await browser.close();await servers.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
