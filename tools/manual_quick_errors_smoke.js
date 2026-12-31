"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-quick-"));
(async()=>{
 let browser;
 try {
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined});
  for(const edition of ["full","checking","journal"]){
   process.env.PV_UI_DIR=edition==="full"?path.resolve("ui"):path.join(tmp,"ui-"+edition);
   if(edition!=="full")prepare(edition,process.env.PV_UI_DIR);
   const server=await pool.server(path.join(tmp,"profile-"+edition));
   const ctx=await browser.newContext({locale:"en-US",reducedMotion:"reduce",viewport:{width:1050,height:800}});
   const page=await ctx.newPage();page.setDefaultTimeout(15000);const pageErrors=[],requests=[];
   page.on("pageerror",x=>pageErrors.push(String(x)));page.on("request",r=>requests.push(r.url()));
   try {
    await server.api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:false,sound:false,ui_language:"en",updates:{mode:"manual"}}});
    const before=await server.api("state");
    await page.goto(server.base+"/?firstrun=1");
    await page.locator("#frLanguage").waitFor();
    if(edition!=="journal"){
      await page.click("#frManualQuick");await page.locator("#mqGrade").waitFor();
      await page.selectOption("#mqGrade","4");await page.click("#mqDemo");
      await page.locator("#mqDemoResult").getByText("Practice grade: 4",{exact:false}).waitFor();
      const demo=await server.api("state");assert.deepEqual(demo.works,before.works);assert.equal(demo.settings.onboarded,false);
      const file=path.join(tmp,"synthetic-"+edition+".txt");fs.writeFileSync(file,"A synthetic example of a primary key.");
      page.once("dialog",d=>d.accept(file));
      await page.click("#mqOwn");await page.locator("#ovrSave").waitFor();
      await page.locator('#ovr button[data-g="4"]').click();await page.click("#ovrSave");
      await page.waitForFunction(()=>!document.querySelector("#drawer").classList.contains("on"));
      const actual=await server.api("state");assert.equal(actual.works.length,before.works.length+1);
      const work=await server.api("work",{id:actual.works[0].id});assert.equal(work.outcome.override_grade,4);
      assert.equal(actual.settings.onboarded,false);
      assert.ok(!requests.some(r=>/\/api\/(test_provider|start_check|list_models|chat_send)$/.test(r)));
    }else{
      assert.equal(await page.locator("#frManualQuick").count(),0);
      await page.click("#frSkip");
    }
    await page.click("#setBtn");await page.locator("#friendlyErrorsOpen").waitFor();
    // Native IPC error generated without reading or writing any real document.
    try{await server.api("doc_view",{path:path.join(tmp,"private-student-name-does-not-exist.pdf")});}catch{}
    if(edition!=="journal"){
      const bad=path.join(tmp,"private-student-name-corrupt.xlsx");fs.writeFileSync(bad,"not a zip");
      await server.api("add_paths",{kind:"works",paths:[bad],free_check:true});
    }
    const entries=await server.api("friendly_errors_list");
    assert.ok(entries.events.some(e=>e.code==="missing"));
    if(edition!=="journal")assert.ok(entries.events.some(e=>e.code==="document"));
    assert.ok(!JSON.stringify(entries).includes("private-student-name"));
    await page.click("#friendlyErrorsOpen");await page.locator("#feRows").waitFor();
    await page.waitForFunction(()=>!document.querySelector("#feRefresh").disabled);
    assert.ok(!(await page.locator("#feRows").innerText()).includes("private-student-name"));
    await page.click("#feClear");await page.getByRole("button",{name:"Yes",exact:true}).click();
    await page.getByText("No errors recorded in this session.",{exact:true}).waitFor();
    assert.deepEqual(pageErrors,[]);
    console.log(edition+": demo/real manual review (where available), troubleshooting view and clear passed");
   }finally{await ctx.close();await server.stop();}
  }
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
