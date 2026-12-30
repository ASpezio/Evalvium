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
    ...(hasChecking?{criteria:"Criterion 42",extra_instructions:"Instruction 57"}:{})}});
  if(hasChecking) {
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
  const seen=[];
  await page.route("**/api/review_passports", r=>{seen.push("passport");return r.continue();});
  const waitMode = mode=>page.locator('html[data-interface-level="'+mode+'"]').waitFor({state:"attached"});
  const drawer = async () => {await page.click("#setBtn");await page.locator("#sInterfaceLevel").waitFor();};
  const go = async route => {await page.click('.step[data-view="'+route+'"]');await page.locator('.step[data-view="'+route+'"][aria-current="page"]').waitFor();};
  const choose = async mode => {
    await page.selectOption("#sInterfaceLevel",mode);
    await waitMode(mode);
    await page.waitForFunction(()=>!document.querySelector("#sInterfaceLevel").hasAttribute("aria-busy"));
    assert.equal(level(await read()),mode);
  };
  try {
    await page.goto(srv.base);await waitMode("basic");
    await page.locator("#view .page-head").waitFor();
    if(hasChecking) {
      await go("works"); await page.locator("tr.row .item-title").first().click();await page.locator("#ovrSave").waitFor();
      assert.equal(await page.locator("#viewFile").isVisible(),true);assert.equal(await page.locator("#reviewPassport").count(),1);
      assert.equal(await page.isVisible("#reviewPassport"),false);assert.equal(await page.isVisible("#showPrompt"),false);
      assert.equal(await page.locator("#drawerBody").innerText().then(s=>s.includes(realHash)),false);
      assert.deepEqual(seen,[]);await page.click("#drawerClose");
      await go("check");await page.locator("#runBtnWrap").waitFor();assert.equal(await page.isVisible("#crit"),false);
      await go("model");await page.locator("#testProv").waitFor();assert.equal(await page.locator("[data-fold=validation]").isVisible(),false);
    }
    if(hasJournal){await go("journal");await page.locator("#jTopics").waitFor();}
    await drawer();
    assert.equal(await page.locator("#sInterfaceLevel").inputValue(),"basic");
    assert.deepEqual(await page.locator("#sInterfaceLevel option").allTextContents(),["Базовый","Профессиональный"]);
    await page.selectOption("#sLanguage","en");await page.locator("html[lang=en]").waitFor({state:"attached"});
    assert.deepEqual(await page.locator("#sInterfaceLevel option").allTextContents(),["Basic","Professional"]);
    assert.equal(await page.getByLabel("Interface detail",{exact:true}).count(),1);
    await choose("professional");await page.click("#drawerClose");
    if(hasChecking) {
      await go("model");await page.locator("[data-fold=validation]").waitFor();
      const adv=page.locator("#provEdit details.adv").first();await adv.locator("summary").click();
      await page.locator('[data-f="system_extra"]').waitFor();
      await go("check");assert.equal(await page.locator("#crit").inputValue(),"Criterion 42");assert.equal(await page.isVisible("#extra"),true);
      await go("works");await page.locator("tr.row .item-title").first().click();await page.locator("#reviewPassport").click();
      await page.locator(".modal-veil.on code").first().waitFor();assert.ok((await page.locator(".modal-veil.on").innerText()).includes(realHash));
      await page.keyboard.press("Escape");await page.click("#drawerClose");assert.deepEqual(seen,["passport"]);
    }
    await drawer();
    await page.route("**/api/set_settings",r=>r.fulfill({status:400,contentType:"application/json",body:JSON.stringify({error:"Synthetic failure."})}),{times:1});
    await page.selectOption("#sInterfaceLevel","basic");await page.waitForFunction(()=>document.querySelector("#sInterfaceLevel")?.value==="professional"&&!document.querySelector("#sInterfaceLevel").hasAttribute("aria-busy"));
    await waitMode("professional");assert.equal(level(await read()),"professional");
    await choose("basic");await choose("professional");
    await srv.stop();srv=await pool.server(data,runningApp(edition));
    await page.goto(srv.base);await waitMode("professional");await page.locator("#view .page-head").waitFor();
    await drawer();assert.equal(await page.locator("#sInterfaceLevel").inputValue(),"professional");
    const after=await read();
    assert.equal(after.ui.glass_percent,13);assert.equal(after.extra_instructions,before.extra_instructions);assert.equal(after.criteria,before.criteria);
    if(hasJournal)assert.deepEqual((await srv.api("journal")).entries,journal.entries);
    if(hasChecking){const rows=(await srv.api("state")).works;assert.equal(rows.length,1);assert.equal(rows[0].outcome.override_grade,4);assert.equal(rows[0].review_passport_count,1);}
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
