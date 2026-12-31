// Run only against an isolated local devserver, never a teacher's profile.
// The real app shell and browser navigation are used; only synthetic state and settings are overlaid.
"use strict";
const assert = require("node:assert/strict");
async function checkingLocales(browser, base) {
  const local=new URL(base); assert(["127.0.0.1","localhost","[::1]"].includes(local.hostname));
  const page=await browser.newPage({viewport:{width:1250,height:840},reducedMotion:"reduce"}),errors=[];
  page.setDefaultTimeout(7500); page.on("pageerror",err=>errors.push(err.message));
  let lang="ru";
  try{
    await page.route("**/*",route=>new URL(route.request().url()).origin===local.origin ? route.continue():route.abort());
    await page.route("**/api/state",async route=>{
      const response=await route.fetch(), data=await response.json();
      data.settings={...data.settings,ui:{...data.settings.ui,detail_level:"professional"},onboarded:true,ui_language:lang,platform_capabilities:{...data.settings.platform_capabilities,os:"linux",automatic_local_install:false}};
      return route.fulfill({response,json:data});
    });
    await page.route("**/api/set_settings",async route=>{
      const supplied=route.request().postDataJSON().settings;
      if(supplied.ui_language)lang=supplied.ui_language;
      // Do not change any profile on disk. Return the same settings shape as the devserver.
      return route.fulfill({json:await page.evaluate(patch=>({...settings(),...patch}),supplied)});
    });
    await page.goto(base);
    const heading=page.locator("#view .page-title").first();
    await heading.waitFor();
    assert.equal(await heading.innerText(),"Задания и ответы");
    await page.locator("#setBtn").click();
    await page.locator("#drawer.on #sLanguage").selectOption("en");
    await page.waitForFunction(()=>PVI18n.getLanguage()==="en");
    await page.locator("#drawer.on #drawerClose").click();
    await page.locator("#drawer.on").waitFor({state:"detached"});
    const nav=async(view,title)=>{
      await page.locator('[data-view="'+view+'"]').first().click();
      await page.waitForFunction(expected=>document.querySelector("#view .page-title")?.innerText===expected,title);
    };
    await nav("tasks","Assignments and answer keys");
    const checkingLabel=page.locator("#view").getByText("Assignment from photo…",{exact:true});
    assert(await checkingLabel.isVisible());
    await nav("works","Student submissions");
    // Match literal UI words on purpose. User-provided content is opaque even if it matches an existing label.
    const options=await page.evaluate(()=>{
      const sample="Без семестра", group="Для всех групп";
      const names=S.state.semesters,list=S.state.groups;
      try{
        S.state.semesters=[sample];S.state.groups=[{name:group,program:"",roster:1}];
        const sel=document.createElement("select"),scope=document.createElement("select");
        sel.innerHTML=termOptions(sample,true);scope.innerHTML=scopeOptions(group);
        return [sel.querySelector('option[value=""]').textContent,sel.selectedOptions[0].textContent,
          Array.from(scope.options).find(x=>x.textContent===group)?.textContent,fmtG(4.5)];
      }finally{S.state.semesters=names;S.state.groups=list;}
    });
    assert.deepEqual(options,["No semester","Без семестра","Для всех групп","4.5"]);
    await nav("model","AI and MCP");
    await page.locator('[data-q="llamacpp"]').click();
    await page.locator("#llBin").waitFor();
    assert(!(await page.locator("#llInstall").isVisible()),"Windows binary download offered on Linux");
    assert(!(await page.locator("#llVar").isVisible()),"Windows binary selectors shown on Linux");
    assert(await page.locator("#llBin").isVisible());
    await nav("check","Grading");
    await nav("report","Final grade report");
    await page.locator("#setBtn").click();
    await page.locator("#drawer.on #sLanguage").selectOption("ru");
    await page.waitForFunction(()=>PVI18n.getLanguage()==="ru");
    await page.locator("#drawer.on #drawerClose").click();
    await page.locator("#drawer.on").waitFor({state:"detached"});
    await nav("model","Нейросеть и MCP");
    assert.equal(await page.evaluate(()=>fmtG(4.5)),"4,5");
    await nav("tasks","Задания и ответы");
    assert.deepEqual(errors,[]);
  }finally{await page.close();}
}
module.exports=checkingLocales;
if(require.main===module){
  (async()=>{const {chromium}=require("playwright"),b=await chromium.launch();
    try{await checkingLocales(b,process.argv[2]||"http://127.0.0.1:8765");console.log("Checking UI: five live EN routes, RU return, unchanged user labels and native-only controls passed");}finally{await b.close();}
  })().catch(e=>{console.error(e);process.exitCode=1;});
}
