"use strict";
// Real CheckSafety DOM and controls; synthetic IPC, no server or model contact.
const A=require("node:assert/strict"),path=require("node:path"),{chromium}=require("playwright");
(async()=>{
 const browser=await chromium.launch();
 try {
  const page=await browser.newPage();await page.setContent('<main id="runBtnWrap"></main>');
  await page.evaluate(()=>{
    window.$=(q,r=document)=>r.querySelector(q);
    window.esc=s=>String(s).replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
    window.S={state:{}};window.PVI18n={t:(_,en)=>en};window.result=null;
    window.plan={proof:"test",action:"start_check",confirm:true,off_device:true,files:[{id:"s1",names:["synthetic.txt"]}],routes:[{model:"demo",place:"external",masked:true,address:"example.invalid"}]};
    window.api=async(k,p)=>{if(k==="check_privacy")return window.plan;window.result=p;return p;};
    window.simpleModal=(title,body,opt)=>{const el=document.createElement("section");el.innerHTML='<button data-close>Close</button>'+body+opt.foot;document.body.appendChild(el);return {el,close:()=>el.remove()};};
  });
  await page.addScriptTag({path:path.resolve("ui/check-safety.js")});
  await page.evaluate(()=>{window.pending=CheckSafety.launch("start_check",{ids:["s1"]});});
  await page.locator("details").filter({has:page.locator("[data-meter=calls]")}).locator("summary").click();
  await page.locator("[data-meter=cap]").fill("1.5");A.equal(await page.locator("[data-safety-go]").isDisabled(),true);
  await page.locator("[data-meter=reserve]").fill("0.25");await page.locator("[data-meter=calls]").fill("6");
  await page.locator("[data-meter=fragments]").check();await page.locator("[data-safety-go]").click();
  const actual=await page.evaluate(()=>window.pending);A.equal(actual.privacy_proof,"test");A.deepEqual(actual.review_budget,{cap_micros:1500000,reserve_micros:250000,limit_calls:6,fragments:true});
  await page.evaluate(()=>{window.result=null;window.pending=CheckSafety.launch("start_check",{ids:["s1"]});});
  await page.locator("[data-safety-cancel]").click();A.equal(await page.evaluate(()=>window.pending),null);A.equal(await page.evaluate(()=>window.result),null);
  console.log("PASS: external launch informed budget opt-in, invalid bounds blocked, cancellation performs no dispatch.");
 }finally{await browser.close();}
})().catch(err=>{process.stderr.write(String(err.stack||err)+"\n");process.exitCode=1;});
