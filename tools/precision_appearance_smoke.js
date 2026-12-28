"use strict";
// Verify the actual main webview with disposable profile data, independent of OS
// desktop webview availability. Separate editions are physically trimmed here.
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-precision-"));
const evidence=process.env.PV_EVIDENCE_DIR;
async function contrast(page,sel){
  return page.locator(sel).first().evaluate(el=>{
    const css=getComputedStyle(el),colors=[css.color,css.backgroundColor].map(c=>c.match(/[\d.]+/g).slice(0,3).map(v=>{v=+v/255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4;}));
    const L=colors.map(c=>c.reduce((x,v,i)=>x+v*[.2126,.7152,.0722][i],0));
    return (Math.max(...L)+.05)/(Math.min(...L)+.05);
  });
}
(async()=>{
  let browser;const problems=[];
  try {
    browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined,args:["--no-sandbox"]});
    for(const edition of ["full","checking","journal"]){
      const ui=edition==="full"?path.resolve("ui"):path.join(tmp,edition+"-ui");
      if(edition!=="full")prepare(edition,ui);
      process.env.PV_UI_DIR=ui;
      const {base,api,stop}=await pool.server(path.join(tmp,edition+"-data"),process.env["PV_"+edition.toUpperCase()+"_SERVER"]);
      const state=()=>api("state");
      const fresh=(await state()).settings;
      assert.equal(fresh.look_style,"precision");
      assert.equal(fresh.theme,"auto");
      await api("set_settings",{settings:{updates:{mode:"manual"},sound:false,font_size:18}});
      const page=await browser.newPage({viewport:{width:320,height:570},colorScheme:"light",reducedMotion:"reduce"});
      page.setDefaultTimeout(12000);
      page.on("pageerror",e=>problems.push(edition+": "+String(e)));
      await page.route("**/*",route=>["127.0.0.1","localhost"].includes(new URL(route.request().url()).hostname)?route.continue():route.abort());
      await page.goto(base+"/?firstrun=1");
      await page.locator(".fr-overlay.on #frLanguage").waitFor();
      const shot=async n=>{if(evidence){fs.mkdirSync(evidence,{recursive:true});await page.screenshot({path:path.join(evidence,edition+"-"+n+".png"),animations:"disabled"});}};
      async function modalSpill(sel) {
        const d=await page.locator(sel).evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth,rect:el.getBoundingClientRect().toJSON()}));
        assert.ok(d.scroll<=d.width+2,JSON.stringify({edition,...d}));
        const v=page.viewportSize();assert.ok(d.rect.left>=0&&d.rect.right<=v.width&&d.rect.bottom<=v.height,JSON.stringify(d));
      }
      await modalSpill(".fr-overlay .modal");
      await shot("welcome-ru-320");
      await page.locator("#frLanguage").selectOption("en");
      await page.locator("html[lang=en]").waitFor({state:"attached"});
      assert.equal((await state()).settings.ui_language,"en");
      await shot("welcome-en-320");
      await api("set_settings",{settings:{onboarded:true}});
      await page.reload();await page.locator("#app[data-style=precision] #view .page-head").waitFor();
      await page.locator("html[data-theme=precision-light]").waitFor({state:"attached"});
      assert.match(await page.locator(".page-title").first().evaluate(el=>getComputedStyle(el).fontFamily),/Golos Text/);
      assert.equal(await page.locator("body").evaluate(el=>getComputedStyle(el).fontSize),"18px");
      const view=edition==="journal"?"journal":"works";
      for(const width of [320,420,1040]){
        await page.setViewportSize({width,height:width<500?640:760});
        await page.locator('.step[data-view="'+view+'"]').focus();await page.keyboard.press("Enter");
        await page.locator('.step[data-view="'+view+'"][aria-current="page"]').waitFor();
        const d=await page.locator("#view").evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth,whole:document.documentElement.scrollWidth}));
        assert.ok(d.scroll<=d.width+2&&d.whole<=width,JSON.stringify({edition,width,...d}));
        assert.ok(await page.locator('.step[data-view="'+view+'"]').evaluate(el=>el.title.length>0&&el.getBoundingClientRect().width>=35));
        await shot("light-en-"+width);
      }
      await page.emulateMedia({colorScheme:"dark",reducedMotion:"reduce"});
      await page.locator("html[data-theme=precision-dark]").waitFor({state:"attached"});
      await page.setViewportSize({width:420,height:720});
      await page.locator("#lookBtn").click();await page.locator(".look-modal").waitFor();
      assert.equal(await page.locator("[data-st=orbit],[data-st=terminal]").count(),0);
      assert.equal(await page.locator(".st-grid").first().locator("[data-st]").count(),12);
      assert.equal(await page.locator("[data-st=precision]").getAttribute("aria-pressed"),"true");
      assert.equal(await page.locator("[data-th=auto]").getAttribute("aria-pressed"),"true");
      await modalSpill(".look-modal");
      assert.equal(await page.evaluate(()=>document.activeElement?.id),"lkClose");
      await page.keyboard.press("Shift+Tab");
      assert.ok(await page.evaluate(()=>!!document.activeElement.closest(".look-modal")));
      await page.locator("[data-th=precision-light]").click();
      await page.locator("html[data-theme=precision-light]").waitFor({state:"attached"});
      await page.waitForFunction(()=>settings().theme==="precision-light");
      assert.equal(await page.locator("[data-th=precision-light]").getAttribute("aria-pressed"),"true");
      await page.locator("[data-th=precision-dark]").click();
      await page.locator("html[data-theme=precision-dark]").waitFor({state:"attached"});
      await page.waitForFunction(()=>settings().theme==="precision-dark");
      await shot("dark-look-en-420");
      await page.keyboard.press("Escape");await page.locator(".look-modal").waitFor({state:"detached"});
      assert.equal(await page.evaluate(()=>document.activeElement?.id),"lookBtn");
      assert.equal(await page.locator("#view").evaluate(el=>getComputedStyle(el).animationName),"none");
      await page.emulateMedia({colorScheme:"dark",reducedMotion:"no-preference"});
      await page.locator('.step[data-view="'+view+'"]').click();
      assert.equal(await page.locator("#view").evaluate(el=>getComputedStyle(el).animationName),"precision-page-in");
      await page.locator("#setBtn").click();await page.locator("#drawer.on").waitFor();
      const mode=page.locator("#sPrecisionTheme");
      assert.deepEqual(await mode.locator("option").allTextContents(),["Use system setting","Light","Dark"]);
      await mode.selectOption("precision-light");
      await page.waitForFunction(()=>settings().theme==="precision-light");
      await page.emulateMedia({colorScheme:"dark"});
      assert.equal(await page.locator("html").getAttribute("data-theme"),"precision-light");
      await mode.selectOption("auto");await page.waitForFunction(()=>settings().theme==="auto");
      for(const scheme of ["light","dark"]){
        await page.emulateMedia({colorScheme:scheme});
        await page.locator("html[data-theme=precision-"+scheme+"]").waitFor({state:"attached"});
      }
      await mode.selectOption("precision-dark");await page.waitForFunction(()=>settings().theme==="precision-dark");
      await shot("settings-en-420");
      // Settings toggle (not a synthetic class) really removes transitions.
      if(await page.locator("#sAnim").isChecked())await page.locator("label:has(#sAnim) .track").click();
      await page.locator("body.no-anim").waitFor({state:"attached"});
      assert.equal(await page.locator(".step.active").evaluate(el=>getComputedStyle(el).transitionDuration),"0s");
      await page.locator("#drawerClose").click();
      await page.locator('.step[data-view="'+view+'"]').click();
      assert.equal(await page.locator("#view").evaluate(el=>getComputedStyle(el).animationName),"none");
      assert.equal((await state()).settings.animations,false);
      // Actual journal's current-review button and selected group/mode, including
      // the nested numeric label, must be readable in the dark scheme.
      if(edition!=="checking"){
        await api("journal_roster",{group:"Test group",names:["Example Student"]});
        await api("journal_topic",{group:"Test group",code:"Lab 1",topic:{kind:"work",issued:"2026-01-05"}});
        await api("journal_set",{group:"Test group",student:"Example Student",code:"Lab 1",grade:4.5});
        await page.setViewportSize({width:1040,height:760});
        await page.reload();await page.locator("#view .page-head").waitFor();
        await page.locator('.step[data-view=journal]').click();
        await page.locator(".group-tabs button.on").waitFor();
        for(const sel of [".group-tabs button.on","#jMode button.on",...(edition==="full"?["#jAdd"]:[])]){
          const c=await contrast(page,sel);assert.ok(c>=4.5,edition+" "+sel+" contrast: "+c);
        }
        assert.equal(await page.locator(".group-tabs button.on .muted").evaluate(el=>getComputedStyle(el).color),await page.locator(".group-tabs button.on").evaluate(el=>getComputedStyle(el).color));
        await shot("journal-dark-contrast");
      }else{
        await page.locator('.step[data-view=check]').click();
        const sel=".run-btn";
        if(await page.locator(sel).count()){const c=await contrast(page,sel);assert.ok(c>=4.5,edition+" "+sel+" contrast: "+c);}
      }
      await api("set_settings",{settings:{ui_language:"ru"}});
      await page.reload();await page.locator("html[lang=ru][data-theme=precision-dark]").waitFor({state:"attached"});
      await page.locator("#view .page-head").waitFor();
      await page.setViewportSize({width:320,height:640});
      await page.locator('.step[data-view="'+view+'"]').focus();await page.keyboard.press("Enter");
      await page.locator('.step[data-view="'+view+'"][aria-current=page]').waitFor();
      await shot("dark-ru-320");
      assert.equal((await state()).settings.theme,"precision-dark");
      await page.setViewportSize({width:1366,height:900});
      const rail=page.locator("#app > .rail"), active=rail.locator(".step.active > .step-n");
      for(const mode of ["precision-light","precision-dark"]){
        await page.locator("#setBtn").click();await page.locator("#drawer.on #sPrecisionTheme").selectOption(mode);
        await page.waitForFunction(t=>settings().theme===t,mode);await page.locator("#drawerClose").click();
        await page.locator("#drawer:not(.on)").waitFor({state:"attached"});
        assert.equal(await active.evaluate(el=>getComputedStyle(el).borderRadius),"50%");
        assert.notEqual(await active.evaluate(el=>getComputedStyle(el).boxShadow),"none");
        assert.ok(await contrast(page,".step.active > .step-n")>=4.5);
        assert.ok(await contrast(page,".step.active")>=4.5);
        assert.match(await rail.evaluate(el=>getComputedStyle(el).backgroundImage),/radial-gradient/);
        const numbers=await rail.locator(".step:visible > .step-n:visible").allTextContents();
        assert.deepEqual(numbers,numbers.map((_,i)=>String(i+1)));
        for(const button of await rail.locator(".step:visible").all()){
          assert.ok(await button.getAttribute("title"));
        }
        if(evidence)await rail.screenshot({path:path.join(evidence,edition+"-rail-"+mode+".png"),animations:"disabled"});
      }
      await page.emulateMedia({forcedColors:"active"});
      assert.equal(await rail.evaluate(el=>getComputedStyle(el).backgroundImage),"none");
      await page.emulateMedia({forcedColors:"none"});
      await page.close();await stop();
    }
    assert.deepEqual(problems,[]);
    console.log("OK: fresh Precision defaults; 3 physically trimmed UIs; bilingual first launch and live navigation at 320/420/1040, 18px, reduced motion; OS auto dark/light, explicit palette persistence, modal keyboard focus, motion on/off, real dark button/tab contrast.");
  }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
