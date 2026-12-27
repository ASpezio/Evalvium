// Exercise the application entry point in Chromium with isolated real engine profiles.
// The two specialised bundles are generated with the production edition selector.
"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-language-")),original=process.env.PV_UI_DIR;
(async()=>{
  let browser;const errors=[];
  try{
    browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM || undefined});
    for(const edition of ["full","checking","journal"]){
      const ctx=await browser.newContext({locale:"en-US",reducedMotion:"reduce",viewport:{width:440,height:740}});
      const page=await ctx.newPage();page.setDefaultTimeout(7500);page.on("pageerror",err=>errors.push(String(err)));
      const snapshot=async()=>await server.api("state");
      const data=path.join(tmp,"profile-"+edition);
      const bundle=edition==="full"?path.resolve("ui"):path.join(tmp,"ui-"+edition);
      if(edition!=="full")prepare(edition,bundle);
      process.env.PV_UI_DIR=bundle;
      let server=await pool.server(data);
      try{
        await server.api("set_settings",{settings:{onboarded:false,sound:false,look_style:"archive",updates:{mode:"manual"}}});
        // Existing custom text must not be interpreted as a label or markup.
        if(edition!=="checking"){
          const params={group:"Настройки",names:["Проверить <b>работу</b>"]},target="journal_roster";
          const p=await server.api("operation_preview",{target,params});
          await server.api("operation_apply",{target,params,revision:p.revision});
          await server.api("journal_topic",{group:params.group,code:"ПР1",topic:{kind:"work",issued:"2026-09-01"}});
          await server.api("journal_set",{group:params.group,student:params.names[0],code:"ПР1",grade:5,comment:"Настройки: без изменений."});
        }
        const journal=edition==="checking"?null:await server.api("journal");
        const before=(await snapshot()).settings;
        await page.goto(server.base+"/?firstrun=1");
        await page.locator("#frLanguage").waitFor();
        assert.equal(await page.locator("html").getAttribute("lang"),"ru","even an English OS does not silently change a legacy profile");
        assert.equal(await page.locator("#frLanguage").inputValue(),"ru");
        if(edition==="full")await page.check('[name=frRoute][value=journal]');
        await page.selectOption("#frLanguage","en");
        await page.waitForFunction(()=>document.documentElement.lang==="en" && document.querySelector(".fr-overlay h2")?.textContent==="First-time setup");
        assert.ok(!/[А-Яа-яЁё]/.test((await page.locator(".fr-overlay").innerText()).replace("Язык / Language","").replace("Русский","")),await page.locator(".fr-overlay").innerText());
        assert.equal(await page.locator("#frOk").textContent(),"Next");
        if(edition==="full")assert.equal(await page.locator('[name=frRoute][value=journal]').isChecked(),true);
        assert.equal(await page.locator("#setBtn span[data-en]").textContent(),"Settings");
        await page.click("#frOk");await page.getByText("Protect data on this computer?",{exact:true}).waitFor();
        await page.check('[name=frV][value=off]');await page.click("#frOk");
        if(edition!=="checking"){
          await page.getByText("Which gradebook format would you like?",{exact:true}).waitFor();
          await page.getByText("Advantage:",{exact:true}).first().waitFor();
          await page.click("#frOk");
        }
        await page.getByText("Ready to go",{exact:true}).waitFor();
        assert.equal(await page.locator("#frStyle option:checked").innerText(),"Archive");
        await page.click("#frSkip");await page.locator(".fr-overlay").waitFor({state:"detached"});
        const en=(await snapshot()).settings;
        assert.equal(en.ui_language,"en");assert.equal(en.onboarded,false);
        const omit=o=>{const{ui_language,...rest}=o;return rest;};
        assert.deepEqual(omit(en),omit(before),"choosing a language must not change any other setting");
        await page.click("#setBtn");await page.locator("#sLanguage").waitFor();
        assert.equal(await page.locator("#drawerBody h2").textContent(),"Settings");
        assert.equal(await page.locator("#sLanguage").inputValue(),"en");
        await page.fill("#catalogSubject","Черновик <b>мой</b>"); // unsubmitted settings draft
        // A live editor beneath Settings must not be replaced or lose focus state/data.
        await page.locator("#view").evaluate(el=>{el.firstElementChild.setAttribute("data-probe","active-draft")});
        await page.selectOption("#sLanguage","ru");await page.waitForFunction(()=>document.querySelector("#drawerBody h2")?.textContent==="Настройки");
        assert.equal(await page.locator("#catalogSubject").inputValue(),"Черновик <b>мой</b>");
        assert.equal(await page.locator("#view > [data-probe=active-draft]").count(),1);
        assert.equal((await snapshot()).settings.ui_language,"ru");
        if(journal)assert.deepEqual(await server.api("journal"),journal);
        // Fail a settings write once: neither the preference nor displayed language may switch.
        await page.route("**/api/set_settings",r=>r.fulfill({status:503,json:{error:"Тест сохранения языка"}}));
        await page.selectOption("#sLanguage","en");await page.waitForFunction(()=>document.querySelector("#sLanguage")?.value==="ru" && !document.querySelector("#sLanguage").disabled);
        assert.equal(await page.locator("html").getAttribute("lang"),"ru");
        await page.unroute("**/api/set_settings");
        await page.selectOption("#sLanguage","en");await page.waitForFunction(()=>document.querySelector("#drawerBody h2")?.textContent==="Settings");
        // A release can exist before a matching Linux/macOS package does.
        // Never attempt the Windows installer; test the actual settings button without opening a website.
        if(edition==="full"){
          const requests=[];let opened="";
          const release="https://github.com/ASpezio/Evalvium/releases/tag/3.1.0";
          const track=r=>{if(/\/api\/(update_download|update_apply)$/.test(new URL(r.url()).pathname))requests.push(r.url());};
          page.on("request",track);
          await page.route("**/api/update_check",r=>r.fulfill({json:{manual:true,available:false,current:"3.0.0",version:"3.1.0",page:release,setup_url:""}}));
          await page.route("**/api/open_url",r=>{opened=r.request().postDataJSON().url;return r.fulfill({json:{}});});
          await page.click("#sUpdNow");
          await page.getByText("There is no package for this platform and edition yet.",{exact:false}).waitFor();
          await Promise.all([page.waitForRequest("**/api/open_url"),page.click("#updGo")]);
          await page.keyboard.press("Escape");assert.equal(opened,release);assert.deepEqual(requests,[]);
          await page.unroute("**/api/update_check");await page.unroute("**/api/open_url");page.off("request",track);
        }
        const last=(await snapshot()).settings;
        assert.deepEqual(omit(last),omit(before));
        await page.goto("about:blank");await server.stop();server=await pool.server(data);
        // Fresh port and a fresh document; only the profile can supply the language.
        await page.goto(server.base+"/?firstrun=1");await page.getByRole("heading",{name:"First-time setup"}).waitFor();
        assert.equal(await page.locator("#frLanguage").inputValue(),"en");
        if(journal)assert.deepEqual(await server.api("journal"),journal);
        console.log(edition+": language switch on first page and in settings, persistence, failed write, draft and record preservation passed");
      }finally{await ctx.close();await server.stop();}
    }
    assert.deepEqual(errors,[]);
  }finally{if(original===undefined)delete process.env.PV_UI_DIR;else process.env.PV_UI_DIR=original;
    if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
