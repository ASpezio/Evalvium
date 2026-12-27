"use strict";
// Real bridge UI entry + isolated backend. The only mocked operations are
// release metadata, handoff and opening a release page: NEVER run an installer.
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-bridge-ui-"));
(async()=>{let browser;
try{
  const {base,api}=await pool.server(tmp);
  await api("set_settings",{settings:{onboarded:true,sound:false,animations:false,updates:{mode:"manual"}}});
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});
  const p=await browser.newPage({viewport:{width:1250,height:840},reducedMotion:"reduce"}),errors=[],downloads=[],applies=[],opened=[];
  p.setDefaultTimeout(12000);p.on("pageerror",e=>errors.push(String(e)));
  const release={available:true,current:"2.6.4",version:"3.0.0",bridge:true,all_users:true,notes:"- **Evalvium.** Новое название.",
    page:"https://github.com/ASpezio/Evalvium/releases/tag/v3.0.0",url:"https://github.com/ASpezio/Evalvium/releases/download/v3.0.0/Evalvium-Setup.exe",size:30000000,digest:"sha256:"+"a".repeat(64)};
  let next=release,finish;
  await p.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
  await p.route("**/api/update_check",r=>r.fulfill({json:next}));
  await p.route("**/api/update_download",r=>{{const {tz,...payload}=r.request().postDataJSON();downloads.push(payload)};return r.fulfill({json:{script:"fixture-only"}});});
  await p.route("**/api/update_apply",async r=>{{const {tz,...payload}=r.request().postDataJSON();applies.push(payload)};await new Promise(resolve=>{finish=resolve;});await r.fulfill({status:400,json:{error:"Тест: установка отменена"}});});
  await p.route("**/api/open_url",r=>{opened.push(r.request().postDataJSON().url);return r.fulfill({json:{ok:true}});});
  await p.goto(base);await p.locator("#setBtn").click();const check=p.locator("#sUpdNow");
  const open=async()=>{await check.click();await p.locator(".upd-modal").waitFor();};
  const close=async()=>{await p.locator("#updLater").click();await p.locator(".upd-modal").waitFor({state:"detached"});};
  await open();const dialog=p.locator(".upd-modal");assert.match(await dialog.innerText(),/Переход на Evalvium 3\.0\.0/);
  assert.match(await dialog.innerText(),/прежней папке для всех пользователей.*администратора/);
  for(const [w,h] of [[1250,840],[556,493],[320,420]]){
    await p.setViewportSize({width:w,height:h});
    assert.ok(await dialog.evaluate(el=>{const b=el.getBoundingClientRect(),body=el.querySelector(".modal-body"),foot=el.querySelector(".modal-foot").getBoundingClientRect();return b.left>=0&&b.right<=innerWidth+1&&foot.bottom<=innerHeight+1&&body.scrollWidth<=body.clientWidth+1&&body.getBoundingClientRect().bottom<=foot.top+1;}),"layout "+w+"×"+h);
  }
  await p.locator("#updGo").click();await p.getByText("Размер и SHA-256 проверены.",{exact:false}).waitFor();assert.equal(await p.locator("#updLater").isDisabled(),true);
  assert.deepEqual(downloads,[{url:release.url,version:release.version,size:release.size,digest:release.digest}]);
  assert.deepEqual(applies,[{script:"fixture-only"}]);finish();await p.getByRole("alert").filter({hasText:"Тест: установка отменена"}).waitFor();assert.ok(await p.locator("#updGo").isEnabled());await close();
  await p.setViewportSize({width:1250,height:840});
  next={...release,manual:true,portable:true,url:"",manual_exe:"Evalvium.exe"};
  await open();assert.match(await dialog.innerText(),/переносимая копия/);assert.match(await dialog.innerText(),/Evalvium\.exe/);
  await Promise.all([p.waitForResponse("**/api/open_url"),p.locator("#updGo").click()]);
  assert.equal(opened.at(-1),release.page);assert.equal(downloads.length,1);assert.equal(applies.length,1);await close();
  next={...release,manual:true,url:""};await open();assert.match(await dialog.innerText(),/Не удалось однозначно определить место/);
  await Promise.all([p.waitForResponse("**/api/open_url"),p.locator("#updGo").click()]);assert.equal(downloads.length,1);await close();
  next={...release,bridge:false,version:"2.9.9",url:"https://github.com/ASpezio/Proverka-Zadaniy/releases/download/v2.9.9/ProverkaZadaniy.exe"};
  await open();assert.match(await dialog.innerText(),/Вышла версия 2\.9\.9/);assert.match(await p.locator("#updGo").innerText(),/Обновить/);await close();
  assert.deepEqual(errors,[]);console.log("OK — bridge prompt, progress and cancellation, manual portable/unknown never launches installer, 2.x UI and responsive bounds.");
}finally{await browser?.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
