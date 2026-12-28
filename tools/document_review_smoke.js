"use strict";
// Browser and real Rust engine. Only synthetic local files and loopback IPC; no model/network.
const assert=require("node:assert/strict"),fs=require("fs"),path=require("path"),os=require("os"),http=require("http");
const {chromium}=require("playwright"),servers=require("./audit_smoke_server")(),{once}=require("events");
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-doc-review-"));let browser;
 const copy="Local synthetic response shows observable data from an independent test and does not establish authorship by any model or student.";
 const task=path.join(tmp,"ПР1.txt");fs.writeFileSync(task,"Работа 1\nВведение\n"+copy+"\nЗаключение");
 const a=path.join(tmp,"a.txt"),b=path.join(tmp,"b.txt"),other=path.join(tmp,"other.txt");
 fs.writeFileSync(a,"Введение\n"+copy+"\nЗаключение\nReviewed by Synthetic.");
 fs.writeFileSync(b,"Введение\n"+copy+"\nConclusion\nDifferent body.");
 fs.writeFileSync(other,fs.readFileSync(a));
 const calls=[];const model=http.createServer(async(req,res)=>{res.setHeader("Content-type","application/json");
  if(req.method!=="POST")return res.end('{"data":[]}');
  let s="";for await(const chunk of req)s+=chunk;calls.push(JSON.parse(s));
  res.end(JSON.stringify({choices:[{finish_reason:"stop", message:{role:"assistant",content:JSON.stringify({grade:5,completeness:100,summary:"Complete answer.",tasks:[{n:"1",status:"верно",comment:"«"+copy+"»"}],ai_detected:false,ai_confidence:0,ai_evidence:[],errors:[],rubric:[],variant:""})}}]}));
 });
 model.listen(0,"127.0.0.1");await once(model,"listening");
 try{
 const {api,base}=await servers.server(path.join(tmp,"profile")); console.log("server");
 await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},providers:[{id:"fixture",kind:"openai",name:"Fixture",model:"review-smoke",base_url:"http://127.0.0.1:"+model.address().port+"/v1",retries:0}],active_provider:"fixture",sound:false,animations:false,cache_results:false,concurrency:1,double_check:{enabled:false}}});
 await api("add_paths",{kind:"tasks",paths:[task]});
 console.log("task"); const code=(await api("state")).sets[0].id;
 const add=async(file,group)=> (await api("add_paths",{kind:"works",paths:[file],group,code})).added_ids[0];
 const id=await add(a,"QA cohort"),peer=await add(b,"QA cohort"),foreign=await add(other,"Other cohort");
 console.log("added",id,peer,foreign); const plan=await api("comparison_plan",{id});assert.ok(plan.peers.some(w=>w.id===peer));assert.ok(!plan.peers.some(w=>w.id===foreign));
 await assert.rejects(api("compare_works",{a:id,b:foreign}));
 console.log("plan"); const cmp=await api("compare_assignment_text",{id});assert.ok(cmp.common>0);
 console.log("compare"); const audit=await api("document_review",{id});assert.ok(audit.words>10);
 const due=Math.floor(Date.now()/1000)-3*86400;await api("set_deadline",{ids:[id],deadline:due});
 assert.equal((await api("document_review",{id})).deadline.due,due);
 console.log("due"); browser=await chromium.launch({headless:true,args:["--no-sandbox"]});
 const page=await browser.newPage({viewport:{width:1250,height:850}});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(base);console.log("browser");
 await page.click('[data-view="works"]');
 // Open real submission card, as used in production.
 await page.evaluate(id=>openWork(id),id);console.log("drawer");await page.locator("#wkDocumentAudit").click();console.log("audit");
 await page.getByText("Обязательные заголовки:",{exact:false}).waitFor();await page.locator(".modal-veil textarea").fill("Введение|Introduction\nЗаключение|Conclusion\nМетоды");
 await page.getByRole("button",{name:"Сохранить чек-лист и обновить"}).click();
 await page.getByText("Обязательные разделы",{exact:true}).waitFor();
 assert.equal((await api("document_review",{id})).checklist.filter(x=>x.found).length,2);
 assert.equal((await api("document_review",{id:peer})).checklist.length,3);
 await page.getByRole("button",{name:"Показать",exact:true}).first().click();
 await page.waitForFunction(()=>{const t=document.querySelector("#wkReader textarea.dv-ta");return t&&t.value.slice(t.selectionStart,t.selectionEnd)==="Введение";});

 await page.locator("#wkMaterialsCompare").click();await page.getByRole("button",{name:"С исходным условием задания"}).click();
 await page.getByText("Условие (без ключа)",{exact:true}).waitFor();assert.ok(await page.locator(".modal-veil mark.m-same").count()>0);
 await page.getByRole("button",{name:"Закрыть",exact:true}).last().click();
 await page.locator("#drawerClose").click();
 await page.click('[data-view="check"]');await page.click("#runBtn");
 await page.waitForFunction(()=>!S.run.running&&works().length===3&&works().every(w=>w.outcome?.status==="done"),{},{timeout:25000});
 assert.equal((await api("work",{id})).outcome.grade,5);
 await page.evaluate(id=>openWork(id),id);
 await page.locator("#wkDocumentAudit").click();await page.getByText("Срок сдачи: только ручное решение",{exact:true}).waitFor();
 await page.getByLabel("Включить предложение штрафа за просрочку").check();
 await page.getByLabel("Подтверждаю фактическое время сдачи").check();
 await page.getByRole("button",{name:"Сохранить правило срока"}).click();
 assert.equal((await api("work",{id})).outcome.grade,5);
 await page.getByRole("button",{name:"Перенести предложение в оценку (не сохранять)"}).click();
 assert.equal(await page.locator("#ovrAny").inputValue(),"3");
 assert.equal((await api("work",{id})).outcome.override_grade,null);
 await page.locator("#ovrSave").click();await page.waitForFunction(()=>!document.querySelector("#drawer").classList.contains("on"));
 assert.equal((await api("work",{id})).outcome.override_grade,3);
 await api("set_settings",{settings:{ui_language:"en"}});await page.reload();
 await page.click('[data-view="works"]');await page.evaluate(id=>openWork(id),id);
 await page.locator("#wkDocumentAudit").click();await page.getByText("Document and completeness checks",{exact:true}).waitFor();
 assert.equal((await api("work",{id})).outcome.override_grade,3);
 await page.getByRole("button",{name:"Close",exact:true}).last().click();await page.locator("#drawerClose").click();
 const pdf=path.join(tmp,"synthetic.pdf");
 const content="BT /F1 14 Tf 50 700 Td (Synthetic PDF heading) Tj ET";
 const objs=["<< /Type /Catalog /Pages 2 0 R >>","<< /Type /Pages /Count 1 /Kids [3 0 R] >>","<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>","<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>","<< /Length "+content.length+" >>\nstream\n"+content+"\nendstream"];
 let bytes="%PDF-1.4\n",offsets=[0];for(let i=0;i<objs.length;i++){offsets.push(bytes.length);bytes+=(i+1)+" 0 obj\n"+objs[i]+"\nendobj\n";}
 const xref=bytes.length; bytes+="xref\n0 "+offsets.length+"\n0000000000 65535 f \n"+offsets.slice(1).map(n=>String(n).padStart(10,"0")+" 00000 n \n").join("")+"trailer\n<< /Size "+offsets.length+" /Root 1 0 R >>\nstartxref\n"+xref+"\n%%EOF\n";fs.writeFileSync(pdf,bytes);
 const pdfId=await add(pdf,"QA cohort");
 const pdfCalls=[];
 page.on("request",r=>{if(/\/api\/(?:pdf_native_prepare|pdf_native_text)$/.test(r.url()))pdfCalls.push(r.postDataJSON());});
 await page.reload();
 await page.click('[data-view="works"]');
 // Запуск восстанавливает очередь без фонового разбора старых вложений.
 assert.ok(await page.evaluate(id=>works().some(w=>w.id===id&&w.needs_pdf),pdfId));
 assert.deepEqual(pdfCalls,[]);
 // Явная подготовка выбранного документа через тот же путь, что при запуске проверки.
 await page.evaluate(id=>extractPdfs([id]),pdfId);
 assert.ok(pdfCalls.some(call=>call.id===pdfId));
 await page.waitForFunction(id=>works().some(w=>w.id===id&&!w.needs_pdf),pdfId);
 await page.evaluate(id=>openWork(id),pdfId);await page.locator("#wkDocumentAudit").click();
 await page.getByText("Pages: 1 · pages with extractable text: 1/1",{exact:true}).waitFor();
 await page.locator(".modal-veil textarea").fill("Synthetic PDF heading");
 await page.getByRole("button",{name:"Save checklist and refresh"}).click();
 await page.getByRole("button",{name:"Locate",exact:true}).click();
 await page.locator(".dv-quote-page").waitFor();
 assert.ok((await page.locator(".dv-quote-page").innerText()).includes("Quotation located on this page"));
 assert.equal(fs.readFileSync(pdf,"utf8"),bytes);
 // Unit-test pure calculation including grace and per-started-day.
 const {lateProposal}=await import("../ui/modules/checking/document-review.mjs");
 assert.equal(lateProposal({due:100,submitted:100+2*3600,base:5,grace_hours:2,enabled:true}),null);
 assert.equal(lateProposal({due:100,submitted:100+25*3600,base:5,mode:"per_day",per_day:.5,enabled:true}).proposed,4);
 assert.deepEqual(errors,[]);
 console.log("OK: cohort boundaries, assignment text overlap, persisted local checklist, opt-in manual deadline, saved teacher grade and English UI.");
 }catch(e){throw e}finally{await browser?.close();await servers.close();if(model.listening)await new Promise(r=>model.close(r));fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
