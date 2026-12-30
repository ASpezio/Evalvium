// Проверяем пользовательский путь и настоящий файл настроек. Только временные синтетические данные.
"use strict";
const assert = require("node:assert/strict"), fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const { chromium } = require("playwright"), pool = require("./audit_smoke_server")(), { prepare } = require("./prepare_edition_ui");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-ui-level-")), originalUi = process.env.PV_UI_DIR;
const level = st => st.ui.detail_level;
const realHash = "ab".repeat(32); // Только тестовая строка из сохранённой записи истории.
const runningApp = edition => process.env["PV_"+edition.toUpperCase()+"_SERVER"] || pool.app;
async function scenario(browser, edition) {
  const hasChecking = edition !== "journal", hasJournal = edition !== "checking";
  const data = path.join(tmp,edition+"-profile"), ui = edition === "full" ? path.resolve("ui") : path.join(tmp,edition+"-ui");
  if (edition !== "full") prepare(edition, ui);
  process.env.PV_UI_DIR = ui;
  let srv = await pool.server(data,runningApp(edition));
  const read = async () => (await srv.api("state")).settings;
  assert.equal(level(await read()),"basic");
  await srv.api("set_settings",{settings:{onboarded:true, sound:false,updates:{mode:"manual"},ui:{glass_percent:13},
    ...(hasChecking?{criteria:"Criterion 42",extra_instructions:"Instruction 57",mode:"agent",chat_layout:"docked",
      providers:[{id:"s1",name:"Local QA",kind:"ollama",base_url:"http://127.0.0.1:11991",model:"fixture-a"},
        {id:"s2",name:"Remote QA",kind:"openai",base_url:"https://fixture.invalid/v1",model:"fixture-b"}],active_provider:"s1",
      double_check:{enabled:true,when:"disputed",checkers:[{provider:"s2",model:"fixture-b"}]}}:{})}});
  if(hasChecking) {
    const task = path.join(tmp,"ПР1.txt");
    fs.writeFileSync(task,"Вариант 1\nСложите 2 и 3.");
    await srv.api("add_paths",{kind:"tasks",paths:[task]});
    const file = path.join(tmp, "example-"+edition+".txt");
    fs.writeFileSync(file,"Текст синтетической работы для проверки интерфейса.");
    const added = await srv.api("add_paths",{kind:"works",paths:[file],group:"Test",free_check:true});
    await srv.api("set_override",{id:added.added_ids[0],grade:4,comment:"Saved grade"});
    await srv.stop();
    const sessionPath=path.join(data,"session.json"), session=JSON.parse(fs.readFileSync(sessionPath,"utf8"));
    session.works[0].review_passports=[{schema:1,source:"model",at:1,grade:4,work_sha256:realHash,rubric_sha256:realHash,
      anchors:[],files_sha256:[realHash],calls:[],checked_quotes:0,missing_quotes:0,total_calls:0}];
    fs.writeFileSync(sessionPath,JSON.stringify(session));
    srv=await pool.server(data,runningApp(edition));
  }
  if(hasJournal) {
    const params={group:"Test",names:["Example A"]};
    const plan=await srv.api("operation_preview",{target:"journal_roster",params});
    await srv.api("operation_apply",{target:"journal_roster",params,revision:plan.revision});
    await srv.api("journal_topic",{group:"Test",code:"A1",topic:{kind:"work",title:"Example"}});
    await srv.api("journal_set",{group:"Test",student:"Example A",code:"A1",grade:5});
  }
  const before=await read(), journal = hasJournal ? await srv.api("journal") : null;
  await assert.rejects(srv.api("set_settings",{settings:{ui:{detail_level:"unexpected"}}}));
  assert.equal(level(await read()), "basic");
  const ctx=await browser.newContext({locale:"ru",reducedMotion:"reduce"}), page=await ctx.newPage(), errors=[];
  page.setDefaultTimeout(7500);
  page.on("pageerror", e=>errors.push(String(e)));
  const seen=[],requests=[];
  page.on("request",r=>requests.push(new URL(r.url()).pathname));
  await page.route("**/api/review_passports", r=>{seen.push("passport");return r.continue();});
  const waitMode = mode=>page.locator('html[data-interface-level="'+mode+'"]').waitFor({state:"attached"});
  const activePicker = "#drawer.on:not([inert])[aria-hidden=false][role=dialog] #sInterfaceLevel";
  // Закрытая панель сохраняет DOM и лишь уезжает за границу окна. Видимость
  // по Playwright недостаточна: ждём именно новый открытый диалог.
  const drawer = async () => {await page.click("#setBtn");await page.locator(activePicker).waitFor();};
  const go = async route => {await page.click('.step[data-view="'+route+'"]');await page.locator('.step[data-view="'+route+'"][aria-current="page"]').waitFor();};
  const choose = async mode => {
    await page.selectOption(activePicker,mode);
    await waitMode(mode);
    await page.locator(activePicker+":not([aria-busy])").waitFor();
    assert.equal(level(await read()),mode);
  };
  try {
    await page.goto(srv.base);await waitMode("basic");
    await page.locator("#view .page-head").waitFor();
    const rails = () => page.locator("#steps .step:visible").evaluateAll(els=>els.map(e=>e.dataset.view));
    const expected = [...(hasChecking?["tasks","works","check","report"]:[]),...(hasJournal?["journal"]:[])];
    assert.deepEqual(await rails(),expected);
    assert.deepEqual(await page.locator("#steps .step:visible .step-n").allTextContents(),expected.map((_,i)=>String(i+1)));
    if(hasChecking) {
      await page.evaluate(()=>go("mcplog"));assert.notEqual(await page.evaluate(()=>S.view),"mcplog");
      await go("tasks");await page.locator(".set-card").first().waitFor();
      for(const id of ["#clearTasks","[data-sub-check]","[data-trap]","[data-gen]"])assert.equal(await page.isVisible(id),false,id);
      await page.locator("[data-rubric]").first().waitFor();
      await go("works"); await page.locator("tr.row .item-title").first().click();await page.locator("#ovrSave").waitFor();
      assert.equal(await page.locator("#viewFile").isVisible(),true);assert.equal(await page.locator("#reviewPassport").count(),1);
      assert.equal(await page.isVisible("#reviewPassport"),false);assert.equal(await page.isVisible("#showPrompt"),false);
      assert.equal(await page.locator("#drawerBody").innerText().then(s=>s.includes(realHash)),false);
      assert.deepEqual(seen,[]);
      await page.click('#ovr [data-g="5"]');await page.fill("#ovrComment","Synthetic feedback");await page.click("#ovrSave");
      await page.locator("#drawer.on").waitFor({state:"detached"});
      assert.equal((await srv.api("state")).works[0].outcome.override_grade,5);
      await go("report");await page.locator("#repTeacherExports").waitFor();
      assert.equal(await page.isVisible("#filterReport"),false);
      await go("check");await page.locator("#runBtnWrap").waitFor();assert.equal(await page.isVisible("#crit"),false);
      for(const id of ["#penBox","#caps","#speedCard","#crit"])assert.equal(await page.isVisible(id),false,id);
      assert.equal(await page.isVisible("#linksOn"),true);
      const strip = page.locator(".safety-strip[data-proof]").first();await strip.waitFor();
      const plan = await strip.innerText();
      for(const token of ["Моделей по плану: 2","fixture-a","fixture-b","спорных","агентный режим","плату","маскиров"])assert.ok(plan.includes(token),token+": "+plan);
      assert(!requests.some(r=>r==="/api/start_check"||r==="/api/chat_send"));
      await page.click("#chatGlobalBtn");const chat=page.frameLocator("#chatDockPreview");
      await chat.locator("#composer").waitFor();await chat.locator("#mic").waitFor();
      await chat.locator("#backToApp").click();
      await drawer();await page.click("#basicModelSetup");await page.locator("#testProv").waitFor();
      assert.equal(await page.locator("#modelPill").getAttribute("aria-current"),"page");
      assert.deepEqual(await page.locator(".fold:visible").evaluateAll(es=>es.map(e=>e.dataset.fold)),["ctxz"]);
      for(const id of ["#ctxBox","#caOpen","#quickBar",'[data-f="temperature"]'])assert.equal(await page.isVisible(id),false,id);
      await page.locator("[data-fold=ctxz] summary").click();await page.locator("#anonTry").waitFor();
      assert.equal(requests.includes("/api/mcp_info"),false);assert.equal(requests.includes("/api/provider_info"),false);
    }
    if(hasJournal){await go("journal");await page.locator("#jTopics").waitFor();await page.locator("#jRoster").waitFor();
      for(const id of ["#jFill","#jCalc","#jDelGroup"])assert.equal(await page.isVisible(id),false,id);}
    await drawer();
    assert.equal(await page.locator("#sInterfaceLevel").inputValue(),"basic");
    assert.deepEqual(await page.locator("#sInterfaceLevel option").allTextContents(),["Базовый","Профессиональный"]);
    for (const id of ["#sModules","#diagnosticOpen","#bkSqlite","#sSubjects","#sMws","#sDataMove"])assert.equal(await page.isVisible(id),false,id);
    await page.locator("#sVault").waitFor();await page.locator("#bkNow").waitFor();
    assert(!(await page.locator("#sSectionJump option").allTextContents()).includes("Окно и трей"));
    await page.selectOption("#sLanguage","en");await page.locator("html[lang=en]").waitFor({state:"attached"});
    assert.deepEqual(await page.locator("#sInterfaceLevel option").allTextContents(),["Basic","Professional"]);
    assert.equal(await page.getByLabel("Interface detail",{exact:true}).count(),1);
    await choose("professional");await page.locator("#diagnosticOpen").waitFor();
    assert((await page.locator("#sSectionJump option").allTextContents()).includes("Window and system tray"));
    await page.click("#drawerClose");
    if(hasJournal){await go("journal");await page.locator("#jCalc").waitFor();}
    if(hasChecking) {
      await go("mcplog");
      // Воспроизводим медленное открытие: предыдущий select ещё в DOM,
      // но закрыт и не должен сохранять режим. Новый диалог ждём до готовности.
      let unlockOpen;
      const blocked = new Promise(resolve=>{unlockOpen=resolve;});
      let holdOpen=true;
      await page.route("**/api/autostart",async r=>{
        if (!holdOpen) return r.fallback();
        holdOpen=false;await blocked;return r.fallback();
      });
      const observed = page.waitForRequest("**/api/autostart");
      const opening=drawer();
      try {
        await observed;
        assert.equal(await page.locator(activePicker).count(),0);
        const snapshot=await page.locator("#sInterfaceLevel").evaluate(el=>{
          const inert=!!el.closest("[inert]");
          el.value="basic";el.dispatchEvent(new Event("change",{bubbles:true}));
          return {inert,value:el.value,saving:el.hasAttribute("aria-busy")};
        });
        assert.deepEqual(snapshot,{inert:true,value:"professional",saving:false});
        assert.equal(level(await read()),"professional");
      } finally { unlockOpen(); }
      await opening;await choose("basic");assert.notEqual(await page.evaluate(()=>S.view),"mcplog");
      await choose("professional");await page.click("#drawerClose");
      await go("model");await page.locator("[data-fold=validation]").waitFor();
      const adv=page.locator("#provEdit details.adv").first();await adv.locator("summary").click();
      await page.locator('[data-f="system_extra"]').waitFor();
      await go("check");assert.equal(await page.locator("#crit").inputValue(),"Criterion 42");assert.equal(await page.isVisible("#extra"),true);
      await go("works");await page.locator("tr.row .item-title").first().click();await page.locator("#reviewPassport").click();
      await page.locator(".modal-veil.on code").first().waitFor();assert.ok((await page.locator(".modal-veil.on").innerText()).includes(realHash));
      await page.keyboard.press("Escape");await page.click("#drawerClose");assert.deepEqual(seen,["passport"]);
    }
    await drawer();
    let failSave=true;
    await page.route("**/api/set_settings",r=>{
      if(!failSave || r.request().postDataJSON()?.settings?.ui?.detail_level!=="basic") return r.fallback();
      failSave=false;
      return r.fulfill({status:400,contentType:"application/json",body:JSON.stringify({error:"Synthetic failure."})});
    });
    await page.selectOption(activePicker,"basic");await page.waitForFunction(selector=>{const el=document.querySelector(selector);return el?.value==="professional"&&!el.hasAttribute("aria-busy");},activePicker);
    await waitMode("professional");assert.equal(failSave,false);assert.equal(level(await read()),"professional");
    await choose("basic");await choose("professional");
    await srv.stop();srv=await pool.server(data,runningApp(edition));
    await page.goto(srv.base);await waitMode("professional");await page.locator("#view .page-head").waitFor();
    await drawer();assert.equal(await page.locator("#sInterfaceLevel").inputValue(),"professional");
    const after=await read();
    assert.equal(after.ui.glass_percent,13);assert.equal(after.extra_instructions,before.extra_instructions);assert.equal(after.criteria,before.criteria);
    if(hasJournal)assert.deepEqual((await srv.api("journal")).entries,journal.entries);
    if(hasChecking){assert.deepEqual(after.double_check,before.double_check);assert.equal(after.mode,before.mode);assert.equal(after.chat_layout,before.chat_layout);const rows=(await srv.api("state")).works;assert.equal(rows.length,1);assert.equal(rows[0].outcome.override_grade,5);assert.equal(rows[0].review_passport_count,1);}
    // Настройки, сохранённые в версии без выбора вида.
    await srv.stop();
    const prefs=path.join(data,"settings.json"),raw=JSON.parse(fs.readFileSync(prefs,"utf8"));
    delete raw.ui.detail_level;fs.writeFileSync(prefs,JSON.stringify(raw));
    srv=await pool.server(data,runningApp(edition));await page.goto(srv.base);await waitMode("professional");
    await drawer();await choose("basic");
    assert.equal((await read()).ui.glass_percent,13);assert.deepEqual(errors,[]);
    console.log("PASS",edition,"fresh/legacy/restart, Basic/Professional, EN/RU, rejected save, persisted data.");
  } finally {await ctx.close();await srv.stop();}
}
(async()=>{let b;try{
  b=await chromium.launch({executablePath:process.env.CHROMIUM || process.env.PV_CHROMIUM || undefined});
  for(const edition of ["full","checking","journal"])await scenario(b,edition);
}finally{await b?.close();await pool.close();if(originalUi===undefined)delete process.env.PV_UI_DIR;else process.env.PV_UI_DIR=originalUi;fs.rmSync(tmp,{force:true,recursive:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
