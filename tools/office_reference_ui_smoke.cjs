/** Real Chromium against the app's document workspace; native IPC is a synthetic fixture. */
"use strict";
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const {chromium}=require("playwright");
const ui=path.resolve(__dirname,"../ui");
(async()=>{
 const options={headless:true};if(process.env.CHROMIUM_PATH)options.executablePath=process.env.CHROMIUM_PATH;
 const browser=await chromium.launch(options);
 try{
  const page=await browser.newPage();const errors=[];page.on("pageerror",e=>errors.push(String(e)));
  await page.route("https://evalvium.test/**",r=>{
   const name=decodeURIComponent(new URL(r.request().url()).pathname);
   if(name==="/")return r.fulfill({contentType:"text/html",body:'<main id="viewer" style="width:700px"></main>'});
   const file=path.resolve(ui,"."+name);
   if(!file.startsWith(ui+path.sep)|| !fs.existsSync(file))return r.abort();
   return r.fulfill({path:file,contentType:"text/javascript"});
  });
  await page.goto("https://evalvium.test/");
  await page.addScriptTag({url:"https://evalvium.test/vendor/pdf-lib.min.js"});
  await page.evaluate(async()=>{
    const report=await PDFLib.PDFDocument.create();report.addPage([180,120]).drawText("Synthetic Office PDF",{x:10,y:50,size:10});
    const pdf=await report.saveAsBase64();
    const mod=await import("/modules/checking/document-workspace.mjs");
    const $=(q,r=document)=>r.querySelector(q),$$=(q,r=document)=>[...r.querySelectorAll(q)];
    const ctx={root:$("#viewer"),model:{kind:"xlsx",path:"/fixture/saved.xlsx",name:"saved.xlsx",sheets:[],work:true,source_revision:"a".repeat(64)}};
    globalThis.calls=[];globalThis.allow=false;
    const space=mod.createDocumentWorkspace({$,$$,trimText:String,esc:String,S:{},ICON:{},SND:{},works:()=>[],settings:()=>({platform_capabilities:{microsoft_pdf_reference:true}}),
      askConfirm:async()=>globalThis.allow,api:async(method,args)=>{calls.push({method,args});return {app:"Microsoft Excel",kind:"pdf",b64:pdf};},
      BlindReview:{active:()=>false},LegacyOfficeView:{active:()=>false},toast:(err)=>{throw Error(err)},b64ToBytes:s=>Uint8Array.from(atob(s),c=>c.charCodeAt(0))
    });
    await space.openDocView(ctx.model.path,{inline:ctx});
  });
  const button=page.getByRole("button",{name:"Microsoft Office · PDF"});await button.click();
  assert.equal(await page.evaluate(()=>calls.length),0,"cancel must not call native IPC");
  await page.evaluate(()=>globalThis.allow=true);await button.click();
  await page.locator(".dv-pdf canvas").waitFor();
  assert.equal(await page.locator("#dvSub").textContent(),"Microsoft Excel · локальный просмотр, только чтение");
  const calls=await page.evaluate(()=>globalThis.calls);
  assert.deepEqual(calls,[{method:"office_reference_view",args:{confirmed:true,backend:"microsoft",path:"/fixture/saved.xlsx",source_revision:"a".repeat(64)}}]);
  assert.equal(await page.locator("#dvSave").count(),0);
  await page.getByRole("button",{name:"К встроенному просмотру"}).click();
  await button.waitFor();assert.equal(await page.locator("#dvBody").innerText(),"В книге нет листов.");assert.deepEqual(errors,[]);
  // The actual application controls for the three binary Office formats, both languages.
  await page.addScriptTag({url:"https://evalvium.test/legacy-office.js"});
  for(const lang of ["ru","en"])for(const ext of ["doc","xls","ppt"]){
    await page.evaluate(async({lang,ext})=>{
      globalThis.PVI18n={t:(ru,en)=>lang==="ru"?ru:en};
      const root=document.querySelector("#viewer");root.replaceChildren();
      const mod=await import("/modules/checking/document-workspace.mjs");
      const $=(q,r=document)=>r.querySelector(q),$$=(q,r=document)=>[...r.querySelectorAll(q)];
      const name="legacy."+ext, path="/fixture/"+name;
      const model={kind:{doc:"legacy-doc",xls:"xlsx",ppt:"pptx"}[ext],legacy:true,blocks:[{rows:[["left | value","right"],["A","B"]]}],text:"A B",slides:[],sheets:[],name,path,work:true,source_revision:"b".repeat(64)};
      globalThis.calls=[];globalThis.allow=false;
      const space=mod.createDocumentWorkspace({$,$$,trimText:String,esc:String,S:{},ICON:{},SND:{},works:()=>[],settings:()=>({platform_capabilities:{microsoft_pdf_reference:true,libreoffice_reference:true}}),
        askConfirm:async()=>globalThis.allow,api:async(method,args)=>{calls.push({method,args});return {app:"Office",kind:"image",b64:"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4v5sBAAR3AbseOCvIAAAAAElFTkSuQmCC"};},
        BlindReview:{active:()=>false},LegacyOfficeView,toast:(err)=>{throw Error(err)},b64ToBytes:()=>new Uint8Array()});
      await space.openDocView(path,{inline:{root,model}});
    },{lang,ext});
    const label=lang==="ru"?"Окно Office":"Office window",back=lang==="ru"?"К встроенному просмотру":"Back to built-in view";
    const win=page.getByRole("button",{name:label});
    assert.equal(await page.getByRole("button",{name:"LibreOffice · PDF"}).count(),0); // stale pre-release capability must not re-enable the retired backend
    if(ext==="doc")assert.deepEqual(await page.locator("table td").allTextContents(),["left | value","right","A","B"]);
    await win.click();assert.equal(await page.evaluate(()=>calls.length),0);
    await page.evaluate(()=>globalThis.allow=true);await win.click();
    await page.getByRole("button",{name:back}).waitFor();
    assert.equal(await page.locator(".lo-notice").isVisible(),false);
    assert.equal(await page.locator("#dvSave").count(),0);
    assert.equal(await page.evaluate(()=>calls[0].args.path),"/fixture/legacy."+ext);
    await page.getByRole("button",{name:back}).click();
    assert.equal(await page.locator(".lo-notice").isVisible(),true);await win.waitFor();
  }
  assert.deepEqual(errors,[]);
  console.log("Chromium: legacy DOC/XLS/PPT · RU/EN · native opt-in + original restoration: 6/6 PASS");
  console.log("Chromium: cancel / confirmed reference / native source label / read-only / back to original: PASS");
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
