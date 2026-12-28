"use strict";
// Синтетический профиль. В реальном интерфейсе проверяем геометрию и
// оформление, не запускаем откат и не открываем внешние файлы/ссылки.
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-layout-"));
(async()=>{
 let browser;
 try {
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});
  const {base,api}=await pool.server(path.join(tmp,"profile"));
  const files=Array.from({length:9},(_,i)=>path.join(tmp,`Учебный пример ${i+1}.txt`));
  for(const file of files)fs.writeFileSync(file,"Синтетический текст задания.");
  await api("add_paths",{kind:"works",paths:files,free_check:true});
  let runs=0;
  for(const lang of ["ru","en"])for(const theme of ["precision-light","precision-dark"])for(const [width,font] of [[1440,14.5],[1040,18],[900,24],[720,18],[420,18]]){
   await api("set_settings",{settings:{onboarded:true,look_style:"precision",theme,updates:{mode:"manual"},sound:false,animations:false,ui_language:lang,font_size:font}});
   const page=await browser.newPage({viewport:{width,height:800},reducedMotion:"reduce"});
   page.setDefaultTimeout(7500);
   try {
    await page.route("**/api/operation_history",route=>route.fulfill({json:{list:[{id:"one",title:lang==="ru"?"Пересчёт по правилам":"Recalculate by rules",at:1798459200,can_restore:true},{id:"two",title:lang==="ru"?"Импорт работ":"Import submissions",at:1798459200,can_restore:false,reason:lang==="ru"?"После этой операции были другие правки. Откат мог бы их затереть. Сначала отмените более поздние изменения.":"Later changes would be overwritten. Undo the more recent changes first."}]}}));
    await page.goto(base);await page.locator("#view .page-head").waitFor();await page.evaluate(()=>document.fonts.ready);
    const geometry=()=>page.locator("#app .steps .step:visible").evaluateAll(els=>els.map(e=>{const r=e.getBoundingClientRect();return [e.dataset.view,r.height,r.y-els[0].getBoundingClientRect().y];}));
    await page.locator('[data-view="tasks"]').click();
    const before=await geometry();
    await page.locator('[data-view="works"]').click();
    const after=await geometry();
    assert.deepEqual(after,before,`Navigation moved: ${lang}, ${theme}, ${width}, ${font}`);
    if(width===1440){const lines=await page.locator('[data-view="works"] .step-t').evaluate(e=>e.getBoundingClientRect().height/parseFloat(getComputedStyle(e).lineHeight));assert.ok(lines<1.1,`Default label should fit: ${lang}: ${lines}`);}
    await page.locator("#setBtn").click();await page.locator("#batchHistory .bk-row").last().waitFor({state:"attached"});
    const history=await page.locator("#batchHistory .bk-row").evaluateAll(rows=>rows.map(row=>{const button=row.querySelector("button"),copy=row.firstElementChild, r=row.getBoundingClientRect(),b=button.getBoundingClientRect(),c=copy.getBoundingClientRect();return {width:r.width,button:b.width,copy:c.width,within:b.right<=r.right+1&&c.right<=r.right+1,disabled:button.disabled};}));
    assert.equal(history[0].disabled,false);assert.equal(history[1].disabled,true);
    for(const row of history){assert.ok(row.within&&row.button<row.width*.65&&row.copy>row.width*.45,JSON.stringify({lang,width,row}));}
    const link=page.locator("#sTg");await link.waitFor({state:"attached"});
    assert.match(await link.evaluate(e=>getComputedStyle(e).textDecorationLine),/underline/);
    await page.locator("#drawerClose").click();
    const first=page.locator("tr.row .item-title").first();await first.click();
    const links=page.locator("#drawerBody .link-row a[href]");await links.first().waitFor({state:"attached"});
    const linkStyles=await links.evaluateAll(els=>els.map(e=>{const s=getComputedStyle(e);return [s.color,s.textDecorationLine];}));
    assert.ok(linkStyles.length>=3,JSON.stringify(linkStyles));
    assert.ok(linkStyles.every(([color,decoration])=>color===linkStyles[0][0]&&decoration.includes("underline")),JSON.stringify(linkStyles));
    runs++;
   }finally{await page.close();}
  }
  console.log(`Sidebar, history and links: ${runs} combinations passed`);
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
