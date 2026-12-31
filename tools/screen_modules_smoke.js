"use strict";
// Проверяем извлечённые экраны через навигацию и настоящее временное хранилище.
// При отдельном прогоне работает и на сгенерированных каталогах обеих редакций.
const assert=require("node:assert/strict"), fs=require("node:fs"), os=require("node:os"), path=require("node:path");
const {chromium}=require("playwright");
const servers=require("./audit_smoke_server")(), tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-screens-"));
(async()=>{
  let browser;
  try {
    const {api,base}=await servers.server(tmp);
    await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,animations:false,updates:{mode:"manual"}}});
    browser=await chromium.launch({executablePath:process.env.PV_CHROMIUM || undefined});
    const page=await browser.newPage({viewport:{width:1280,height:840},reducedMotion:"reduce"}),errors=[];
    page.setDefaultTimeout(7500); page.on("pageerror",err=>errors.push(err.message));
    await page.goto(base);
    await page.locator("#view .page-title").first().waitFor();
    if (await page.locator('[data-view="mcplog"]').count()) {
      // Синтетические события того же формата, что у шины Rust. Нейросеть не вызывается.
      await page.evaluate(()=>{
        S.mcpLog=[{kind:"log",line:"Тестовое сообщение <em>пример</em>"},
          {kind:"mcp",tag:"A",dir:"→",msg:'{"name":"get_student_work"}',len:27},
          {kind:"mcp",tag:"B",dir:"←",msg:'{"isError":true}',len:16}];
        mlBadge();
      });
      assert.equal(await page.locator("#bMcp").textContent(),"1");
      await page.locator('[data-view="mcplog"]').click();
      await page.waitForFunction(()=>document.querySelectorAll("#console .ln").length===3);
      assert.equal(await page.locator("#console em").count(),0);
      assert.match(await page.locator("#mlStats").innerText(),/get_student_work/);
      await page.click('[data-mlf="err"]');
      assert.equal(await page.locator("#console .ln").count(),1);
      assert.match(await page.locator("#console").innerText(),/isError/);
      await page.click('[data-mlf="mcp"]');
      await page.selectOption("#mlTag","A"); await page.fill("#mlQ","get_student");
      assert.equal(await page.locator("#console .ln").count(),1);
      await page.locator('[data-view="tasks"]').click(); await page.locator('[data-view="mcplog"]').click();
      assert.equal(await page.locator("#mlQ").inputValue(),"get_student");
      await page.click("#mlClear"); await page.waitForFunction(()=>!S.mcpLog.length);
      assert.equal(await page.locator("#bMcp").textContent(),"");
    }
    if (await page.locator('[data-view="journal"]').count()) {
      const group="Учебная группа"; const params={group,names:["Учебная запись"]};
      const plan=await api("operation_preview",{target:"journal_roster",params});
      await api("operation_apply",{target:"journal_roster",params,revision:plan.revision});
      await page.locator('[data-view="journal"]').click();
      await page.waitForFunction(()=>document.querySelector("#jBody") && !document.querySelector("#jBody").hasAttribute("aria-busy"));
      assert.equal(await page.locator('[data-jexp="xlsx"]').isDisabled(),false);
      await page.click("#jCal"); await page.click("#calPrev"); await page.click("#calToday");
      await page.click("#calAdd"); await page.fill("#ceCode","ПР71"); await page.fill("#ceTitle","Календарная запись"); await page.selectOption("#ceKind","work");
      await page.locator('.cal-gs input[type="checkbox"]').first().check();
      const issued=await page.locator("#ceIssued").inputValue();
      await page.click("#ceOk"); await page.locator("#ceOk").waitFor({state:"detached"});
      const item=(await api("journal_calendar")).items.find(x=>x.title==="Календарная запись");
      assert.equal(item?.group,group);assert.equal(item?.issued,issued);
      await page.locator(".cal-row").filter({hasText:"Календарная запись"}).click();
      assert.equal(await page.locator("#ceCode").inputValue(),"ПР71");
      await page.click("#ceNo"); await page.click("#calClose"); await page.locator("#calGrid").waitFor({state:"detached"});
    }
    assert.deepEqual(errors,[]);
    console.log("PASS: screen routing, MCP filters and calendar persistence.");
  } finally {await browser?.close(); await servers.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
