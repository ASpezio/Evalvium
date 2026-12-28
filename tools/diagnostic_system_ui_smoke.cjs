/** Реальный Chromium проверяет форму и последовательность согласий; ответы IPC синтетические. */
"use strict";
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");const {chromium}=require("playwright");
const app=fs.readFileSync(path.resolve(__dirname,"../ui/app.js"),"utf8");
const snippet=app.slice(app.indexOf("let diagnosticNotified = false;"),app.indexOf("async function checkDiagnosticNotice()"));
(async()=>{
const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH||undefined});
try{
 for(const lang of ["ru","en"]){
  const page=await browser.newPage({viewport:{width:420,height:880}});const errors=[];page.on("pageerror",e=>errors.push(String(e)));
  await page.setContent('<main id="root"></main>');
  await page.evaluate(({snippet,lang})=>{
   const t=(ru,en)=>lang==="en"?en:ru;globalThis.calls=[];globalThis.consents=[];globalThis.confirm=false;
   let enabled=false,revision=0;
   const s={hardware:{ram_mib:16384,ram_available_mib:12288,gpu_memory:[{total_mib:8192,available_mib:4096}],gpu_memory_status:"measured"},
    office:[{name:"word",status:"detected",version:"16.0.19029",reference:"office_pdf"}],model:{status:"not_tested",model_configured:true},journal:{status:"checked",storage:"sqlite",journal:"readable",latest_snapshot:"verified"},
    parser:{status:"synthetic_passed",pdf_native:{available:lang==="ru"}},updater:{allowed:true,automatic_install:false,mode:"weekly",checked_before:false,this_session:"not_observed"}};
   async function api(method,args={}){
    calls.push({method,args:JSON.parse(JSON.stringify(args))});
    if(method==="pdf_native_notices")return{text:"PDFium synthetic license notices"};
    if(method==="diagnostic_status")return{enabled,pending:false};
    if(method==="diagnostic_system"){revision++;s.model.status=args.probe_model?"model_listed":"not_tested";return s;}
    if(method==="diagnostic_set"){enabled=args.enabled;return{enabled};}
    if(method==="diagnostic_preview")return{text:JSON.stringify({schema:2,system:s,revision})};
    if(method==="diagnostic_save"){assertStub(args.confirmed&&args.reviewed.includes("revision"));return{ok:true};}
    throw Error(method);
   }
   function assertStub(x){if(!x)throw Error("unexpected incomplete save");}
   function simpleModal(title,body,opts){const el=document.createElement("section");el.innerHTML="<h1>"+title+"</h1>"+body+opts.foot;document.getElementById("root").append(el);return{el};}
   const modules={checking:()=>true,journal:()=>true};
   const ask=async(msg,opts)=>{consents.push({msg,opts});return confirm};
   const pick=async()=>"/synthetic/new.zip";const toast=e=>{throw Error(e)};
   const start=new Function("checkingText","api","simpleModal","AppModules","askConfirm","pickSave","toast","showSavedResult",snippet+"\nreturn openDiagnostic;");
   return start(t,api,simpleModal,modules,ask,pick,toast,()=>{})();
  },{snippet,lang});
  await page.locator("#diagSystem .card").last().waitFor();
  assert.equal(await page.locator("#diagSystem .card").count(),7);
  const pdfCard=page.locator("#diagSystem .card").filter({hasText:lang==="ru"?"PDF: изолированный ридер":"PDF: confined reader"});
  assert.match(await pdfCard.innerText(),lang==="ru"?/реальный тест текста и растра пройден/:/Unavailable/);
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="pdf_native_notices").length),0);
  const notices=page.locator("#diagSystem details");await notices.locator("summary").click();
  await notices.getByText("PDFium synthetic license notices").waitFor();
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="pdf_native_notices").length),1);
  await notices.locator("summary").click();await notices.locator("summary").click();
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="pdf_native_notices").length),1);
  assert.match(await page.locator("#diagSystem").innerText(),/Microsoft Word 16\.0\.19029/);
  assert.equal(await page.locator("#diagSave").isDisabled(),true);
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="diagnostic_system"&&x.args.probe_model).length),0);
  await page.locator("#diagProbe").click();
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="diagnostic_system"&&x.args.probe_model).length),0,"cancel must not contact API");
  await page.evaluate(()=>globalThis.confirm=true);
  await page.locator("#diagProbe").click();
  await page.locator("#diagProbe").waitFor();
  await page.waitForFunction(()=>!document.querySelector("#diagProbe").disabled);
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="diagnostic_system"&&x.args.probe_model&&x.args.confirmed).length),1);
  await page.locator("#diagOn").check();
  await page.waitForFunction(()=>!document.querySelector("#diagSave").disabled);
  const review=await page.locator("#diagPreview").textContent();assert.match(review,/model_listed/);
  await page.evaluate(()=>globalThis.confirm=false);await page.locator("#diagSave").click();
  assert.equal(await page.evaluate(()=>calls.filter(x=>x.method==="diagnostic_save").length),0);
  await page.evaluate(()=>globalThis.confirm=true);await page.locator("#diagSave").click();
  await page.waitForFunction(()=>calls.some(x=>x.method==="diagnostic_save"));
  assert.equal(await page.evaluate(()=>calls.find(x=>x.method==="diagnostic_save").args.reviewed),review);
  assert.deepEqual(errors,[]);await page.close();
 }
 console.log("Chromium: RU/EN live status, no implicit network call, consent, exact report, cancel/confirm save: PASS");
}finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
