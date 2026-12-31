"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),path=require("node:path"),os=require("node:os"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-course-pdf-"));
function pdf(){
 const content="BT /F1 12 Tf 50 725 Td (Synthetic chromatography calibration reference material.) Tj ET";
 const objs=["<< /Type /Catalog /Pages 2 0 R >>","<< /Type /Pages /Kids [3 0 R] /Count 1 >>","<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",`<< /Length ${content.length} >>\nstream\n${content}\nendstream`,"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"];
 let out="%PDF-1.4\n",offsets=[0];
 for(const [i,obj] of objs.entries()){offsets.push(out.length);out+=`${i+1} 0 obj\n${obj}\nendobj\n`;}const xref=out.length;
 out+="xref\n0 6\n0000000000 65535 f \n"+offsets.slice(1).map(n=>String(n).padStart(10,"0")+" 00000 n \n").join("")+`trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
 return Buffer.from(out,"ascii");
}
(async()=>{let browser;try{
 const prof=path.join(temp,"profile"),{base,api}=await pool.server(prof),task=path.join(temp,"ПР1.txt"),file=path.join(temp,"reference.pdf");
 fs.writeFileSync(task,"Вариант 1\nSynthetic chromatography calibration.");fs.writeFileSync(file,pdf());
 const state=await api("add_paths",{kind:"tasks",scope:"QA group",semester:"1",paths:[task]}),scope=state.sets[0].id;
 await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,ui_language:"ru",updates:{mode:"manual"},sound:false,animations:false}});
 browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
 const page=await browser.newPage({viewport:{width:1250,height:850}});
 await page.route("**/*",route=>route.request().url().startsWith(base+"/")?route.continue():route.abort());
 await page.goto(base);await page.locator('[data-view="model"]').first().click();await page.click("#caOpen");
 await page.waitForSelector("#caFile");const [native]=await Promise.all([page.waitForResponse(r=>r.url().endsWith("/api/pdf_native_text")),page.locator("#caFile").setInputFiles(file)]);assert.ok(native.ok());assert.equal((await native.json()).backend,"pdfium-8216-confined");
 try{await page.waitForFunction(()=>document.querySelector("#caDocs")?.textContent.includes("reference.pdf"),{},{timeout:8000});}catch(e){console.error(await page.locator("#courseAssistOut").textContent());throw e;}
 const result=await api("course_assist_search",{scope,query:"chromatography calibration"});assert.equal(result.hits[0].page,1);assert.equal(result.hits[0].source,"reference.pdf");
 await api("vault_enable",{password:"fixture-safe-password"});
 const raw=fs.readFileSync(path.join(prof,"course-assist.json"));assert.ok(!raw.includes(Buffer.from("Synthetic chromatography")));
 await api("vault_lock");await assert.rejects(api("course_assist_state"));
 await api("vault_unlock",{password:"fixture-safe-password"});
 assert.equal((await api("course_assist_search",{scope,query:"chromatography calibration"})).hits[0].page,1);
 console.log("PASS: real synthetic PDF imported by the confined native reader in Russian UI, page 1 retrieved, material encrypted, locked API denied and unlock restored.");
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
