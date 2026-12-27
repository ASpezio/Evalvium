"use strict";
// Real generated HTML and app entry point with isolated synthetic local profiles.
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-brand-")),original=process.env.PV_UI_DIR;
const names={full:["Evalvium","Evalvium"],checking:["Evalvium — Проверка","Evalvium — Grading"],journal:["Evalvium — Журнал","Evalvium — Gradebook"]};
(async()=>{
 let browser;try{
  browser=await chromium.launch({headless:true,args:["--no-sandbox"]});
  for(const [edition,[ru,en]] of Object.entries(names)){
   const ui=edition==="full"?path.resolve("ui"):path.join(tmp,"ui-"+edition);
   if(edition!=="full")prepare(edition,ui);
   const html=fs.readFileSync(path.join(ui,"index.html"),"utf8");
   assert.ok(html.includes('data-en="'+en+'">'+ru));
   assert.ok(html.includes('src="brand/'+edition+'.svg"'));
   if(edition!=="full"){
    assert.ok(fs.existsSync(path.join(ui,"brand",edition+".svg")));
    assert.ok(!fs.existsSync(path.join(ui,"brand","full.svg")));
   }
   process.env.PV_UI_DIR=ui;
   const server=await pool.server(path.join(tmp,"profile-"+edition));
   try{
    await server.api("set_settings",{settings:{onboarded:true,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
    const context=await browser.newContext({viewport:{width:1250,height:850}});const page=await context.newPage();
    const errors=[];page.on("pageerror",e=>errors.push(String(e)));
    // No update/catalog traffic leaves the loopback test server.
    await page.route("**/*",route=>{const url=route.request().url();return url.startsWith(server.base)||url.startsWith("blob:")||url.startsWith("data:")?route.continue():route.abort();});
    await page.goto(server.base);
    await page.locator(".brand-name").waitFor();
    await page.waitForFunction(()=>document.querySelector(".brand-mark")?.naturalWidth>0);
    assert.equal(await page.title(),ru);assert.equal(await page.locator(".brand-name").textContent(),ru);
    await page.click("#setBtn");await page.locator("#sLanguage").selectOption("en");
    await page.waitForFunction(target=>document.title===target&&document.documentElement.lang==="en",en);
    assert.equal(await page.locator(".brand-name").textContent(),en);
    assert.equal((await server.api("state")).settings.ui_language,"en");
    if(edition!=="journal"){
      const c=await page.context().newPage();
      await c.route("**/*",route=>route.request().url().startsWith(server.base)?route.continue():route.abort());
      await c.goto(server.base+"/chat.html");await c.waitForFunction(()=>document.title==="Evalvium — AI chat");
      await c.close();
    }
    assert.deepEqual(errors,[]);
    await context.close();
    console.log(edition+": RU/EN title, header, loaded icon, language persisted");
   }finally{await server.stop();}
  }
 }finally{await browser?.close();await pool.close();if(original===undefined)delete process.env.PV_UI_DIR;else process.env.PV_UI_DIR=original;fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
