"use strict";
// Actual UI actions on synthetic disposable profiles. External navigation is
// intercepted only at the API boundary, no live GitHub/Pages request is made.
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const version=JSON.parse(fs.readFileSync(path.resolve(__dirname,"../src-tauri/tauri.conf.json"),"utf8")).version;
assert.match(version,/^\d+\.\d+\.\d+$/);
const [major,minor,patch]=version.split(".").map(Number),nextVersion=[major,minor,patch+1].join("."),nextPage="https://github.com/ASpezio/Evalvium/releases/tag/v"+nextVersion;
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-ui-brand-"));
(async()=>{
 let browser;const failures=[];
 try{
  // Conflicting brand/legacy env variables must fail before touching either profile.
  const a=path.join(tmp,"conflict-current"),b=path.join(tmp,"conflict-legacy");
  const conflict=require("node:child_process").spawnSync(pool.app,["serve","0","ui"],{env:{...process.env,EVALVIUM_DATA:a,PROVERKA_DATA:b},encoding:"utf8",timeout:3000});
  assert.equal(conflict.status,2,conflict.stderr||String(conflict.error));assert.match(conflict.stderr,/EVALVIUM_DATA/);
  assert.ok(!fs.existsSync(a)&&!fs.existsSync(b),"Conflict opened a profile");
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined,args:["--no-sandbox"]});
  for(const edition of ["full","checking","journal"]){
   const ui=edition==="full"?path.resolve("ui"):path.join(tmp,edition+"-ui");if(edition!=="full")prepare(edition,ui);
   process.env.PV_UI_DIR=ui;
   const {base,api,stop}=await pool.server(path.join(tmp,edition+"-profile"),process.env["PV_"+edition.toUpperCase()+"_SERVER"]);
   await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,look_style:"precision",theme:"precision-light",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
   const info=await api("app_info");
   assert.equal(info.version,version);
   const page=await browser.newPage({viewport:{width:1360,height:850},reducedMotion:"reduce"});
   page.setDefaultTimeout(15000);
   page.on("pageerror",error=>failures.push(edition+": "+String(error)));
   const launched=[];
   await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
   await page.route("**/api/open_url",async r=>{launched.push(r.request().postDataJSON().url);await r.fulfill({json:{ok:true}});});
   await page.goto(base);await page.locator("#view .page-head").waitFor();
   await page.locator("#appVer").filter({hasText:version}).waitFor();
   assert.match(await page.title(),/Evalvium/);
   assert.match(await page.locator(".brand-name").innerText(),/Evalvium/);
   const state=()=>api("state");
   const waitResult=async()=>{await page.locator("#pgOk").waitFor();await page.locator("#pgOk").click();await page.locator(".pg-veil").waitFor({state:"detached"});};
   const promptPath=(file,regex)=>page.once("dialog",d=>{
    if(regex)assert.match(d.defaultValue(),regex);
    d.accept(file);
   });
   const openLook=async()=>{await page.locator("#lookBtn").click();await page.locator(".look-veil.on .look-modal").waitFor();};
   const closeLook=async()=>{await page.locator(".look-veil.on #lkClose").click();await page.locator(".look-modal").waitFor({state:"detached"});};
   const openSettings=async()=>{await page.locator("#setBtn").click();await page.locator("#sSectionJump").waitFor();};
   const closeSettings=async()=>{await page.locator("#drawerClose").click();await page.locator("#drawer.on").waitFor({state:"detached"});};
   const checkBrandText=async()=>{
    const about=page.locator("#sAbout");await about.waitFor();const text=await about.innerText();assert.match(text,/Evalvium/);assert.ok(text.includes(version),"About shows current version");
    const drawer=await page.locator("#drawerBody").innerText();
    assert.doesNotMatch(drawer,/Проверка заданий ГГГГ|Проверки заданий|Assignment Checking|\.proverka\b/iu);
   };
   await openSettings();await checkBrandText();
   await Promise.all([page.waitForResponse(r=>r.url()===base+"/api/open_url"),page.locator("#docsBtn").click()]);
   assert.equal(launched.at(-1),"https://aspezio.github.io/Evalvium/");
   await page.locator("#diagnosticOpen").click();await page.locator("#diagIssues").waitFor();
   await Promise.all([page.waitForResponse(r=>r.url()===base+"/api/open_url"),page.locator("#diagIssues").click()]);
   assert.equal(launched.at(-1),"https://github.com/ASpezio/Evalvium/issues/new/choose");
   await page.keyboard.press("Escape");await page.locator("#diagIssues").waitFor({state:"detached"});
   const packageFile=path.join(tmp,edition+".evalvium");
   await page.locator("#sExp").click();await page.locator(".modal-veil.on [data-r='1']").waitFor();
   // Only the format/name of a newly saved transfer package is asserted here.
   promptPath(packageFile,/Evalvium_\d{4}-\d{2}-\d{2}\.evalvium$/);
   await page.locator(".modal-veil.on [data-r='1']").click();await waitResult();
   assert.ok(fs.statSync(packageFile).size>0);
   const legacyPackage=path.join(tmp,edition+"-legacy.proverka");fs.copyFileSync(packageFile,legacyPackage);
   await openSettings();promptPath(legacyPackage);await page.locator("#sImp").click();
   await page.locator("#impGo").waitFor();
   // Inspect the prior extension through the real import entry point; no data
   // needs to be overwritten to demonstrate the compatibility picker.
   await page.locator(".modal-veil.on [data-close2]").click();
   await page.locator("#impGo").waitFor({state:"detached"});
   const oldLook=path.join(tmp,edition+"-old-look.json"),newLook=path.join(tmp,edition+"-new-look.json");
   fs.writeFileSync(oldLook,JSON.stringify({type:"proverka-look",version:1,style:"archive",theme:"folio",font_size:16,name:"Legacy synthetic appearance"}));
   await openLook();
   promptPath(newLook,/\.json$/);await page.locator(".look-veil.on #lkExport").click();await waitResult();
   assert.equal(JSON.parse(fs.readFileSync(newLook,"utf8")).type,"evalvium-look");
   await page.locator(".look-veil.on #lkSample").click();
   const sample=await page.locator(".json-sample").innerText();
   assert.equal(JSON.parse(sample).type,"evalvium-look");assert.doesNotMatch(sample,/proverka-look/);
   await page.keyboard.press("Escape");await page.locator(".json-sample").waitFor({state:"detached"});
   promptPath(oldLook);await page.locator(".look-veil.on #lkImport").click();
   await page.locator('#app[data-style=archive]').waitFor();await page.locator(".look-veil.on [data-st=archive].on").waitFor();
   assert.equal((await state()).settings.look_style,"archive");
   promptPath(newLook);await page.locator(".look-veil.on #lkImport").click();
   await page.locator('#app[data-style=precision]').waitFor();await page.locator(".look-veil.on [data-st=precision].on").waitFor();
   assert.equal((await state()).settings.look_style,"precision");await closeLook();
   for(const language of ["ru","en"]){
    await api("set_settings",{settings:{ui_language:language}});await page.reload();
    await page.locator("html[lang="+language+"] #view .page-head").waitFor();
    await openSettings();await checkBrandText();await closeSettings();
    const messages=await page.evaluate(()=>[
      PVBackendMessages.translate("Это не файл экспорта «Проверки заданий»"),
      PVBackendMessages.translate("это не файл ключа Evalvium или он повреждён"),
      PVBackendMessages.translate("Файл пользователя: Проверка заданий 2023.txt")
    ]);
    assert.match(messages[0],/Evalvium/);assert.match(messages[1],/Evalvium/);
    assert.equal(messages[2],"Файл пользователя: Проверка заданий 2023.txt");
    if(language==="en")assert.match(messages[0],/This is not/);
   }
   // Headless/non-Windows updates are unsupported; neither a canonical nor an
   // untrusted manual release URL may open a download dialog or navigate.
   const beforeLaunch=launched.length;
   for(const releasePage of [nextPage,"https://example.invalid/Evalvium/releases/tag/v"+nextVersion]){
    await page.evaluate(result=>showUpdateResult(result,false),{manual:true,supported:false,page:releasePage,version:nextVersion,current:version});
    await page.getByText("Updates are available in the Windows desktop application.",{exact:true}).last().waitFor();
    assert.equal(await page.locator("#updGo").count(),0);assert.equal(launched.length,beforeLaunch);
   }
   // Verified Windows result, with a synthetic download error: the legitimate
   // release page remains available without launching an updater or going online.
   let downloads=0;
   await page.route("**/api/update_download",r=>{downloads++;return r.fulfill({status:503,json:{error:"Synthetic download failure"}});});
   const exe=edition==="full"?"Evalvium.exe":edition==="checking"?"Evalvium-Checking.exe":"Evalvium-Journal.exe";
   await page.evaluate(result=>showUpdateResult(result,false),{available:true,page:nextPage,version:nextVersion,current:version,url:"https://github.com/ASpezio/Evalvium/releases/download/v"+nextVersion+"/"+exe,size:30000000,digest:"sha256:"+"a".repeat(64)});
   await page.locator("#updGo").click();await page.locator("#updPage").waitFor();assert.equal(downloads,1);
   await Promise.all([page.waitForResponse(r=>r.url()===base+"/api/open_url"),page.locator("#updPage").click()]);
   assert.equal(launched.at(-1),nextPage);await page.locator("#updLater").click();await page.locator("#updGo").waitFor({state:"detached"});
   console.log("OK",edition,"new brand, legacy package/look acceptance, RU/EN and canonical URLs");
   await page.close();await stop();
  }
  assert.deepEqual(failures,[]);
  console.log(`OK — Evalvium ${version} UI branding across all three trimmed/full editions.`);
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
