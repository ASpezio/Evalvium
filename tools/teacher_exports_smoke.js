// Actual export centre against a disposable devserver profile (no external AI or LMS).
"use strict";
const A=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),{execFileSync}=require("node:child_process");
const { chromium }=require("playwright"),{PDFDocument}=require("../ui/vendor/pdf-lib.min.js"),servers=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-export-centre-")),profile=path.join(tmp,"profile"),group="Demo group",one="001",two="=2+2",third="Synthetic Peer";let browser;
 try{
  const server=()=>servers.server(profile,process.env.PV_EXPORT_DEVSERVER||servers.app);let srv=await server();
  await srv.api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},sound:false,animations:false}});
  const roster={group,names:[one,two,third]},plan=await srv.api("operation_preview",{target:"journal_roster",params:roster});await srv.api("operation_apply",{target:"journal_roster",params:roster,revision:plan.revision});
  for(const [code,semester] of [["A1","I"],["A2","I"],["C1","II"]])await srv.api("journal_topic",{group,code,topic:{title:code,semester,subject:"Demo subject",kind:"work",issued:"2026-09-10",deadline:"2026-09-20"}});
  for(const [code,student,grade] of [["A1",one,5],["A2",one,4],["A2",two,2],["C1",third,3]])await srv.api("journal_set",{group,student,code,grade});
  const paths=["Synthetic Peer first.txt","Synthetic Peer second.txt"].map(n=>{const p=path.join(tmp,n);fs.writeFileSync(p,"Verified local quotation with sufficient text. Another unique source sentence.");return p;});
  const imported=await srv.api("add_paths",{paths,group,kind:"works",free_check:true});A.equal(imported.added_ids.length,2);
  for(const id of imported.added_ids){await srv.api("set_override",{id,grade:4.5});const f=await srv.api("feedback",{id});await srv.api("feedback",{id,review_token:f.review_token,mode:"save",text:"Correct the fixture <img src=x onerror=alert(1)>."});}
  await srv.stop();const jf=path.join(profile,"journal.json"),sf=path.join(profile,"session.json"),book=JSON.parse(fs.readFileSync(jf,"utf8")),session=JSON.parse(fs.readFileSync(sf,"utf8"));
  for(const r of book.entries){if(r.student===one&&r.code.startsWith("A"))r.learning={analysis_present:true,gaps:[{kind:"логическая",topic:"Fixture"},{kind:"логическая",topic:"Duplicate"}]};}
  fs.writeFileSync(jf,JSON.stringify(book));
  for(const w of session.works){w.student=third;w.confirmed_student=true;w.approved_authors=[];Object.assign(w.outcome,{status:"done",llm:{response_checked:true,grade:4.5,error_details:[{type:"логическая",text:"=2+2 <script>bad()</script>",quotes:[{match:"exact",text:"Verified local quotation with sufficient text.",hallucinated:false}],hallucinated:false},{type:"фактическая",text:"UNSUPPORTED SECRET",quotes:[{match:"missing",text:"FAKE QUOTE",hallucinated:true}],hallucinated:true}]}});}
  fs.writeFileSync(sf,JSON.stringify(session));srv=await server();for(const w of (await srv.api("state")).works)await srv.api("set_override",{id:w.id,grade:4.5,confirm_grade:true});const before=fs.readFileSync(jf);
  browser=await chromium.launch();const page=await browser.newPage({viewport:{width:1250,height:840},reducedMotion:"reduce"}),errors=[];
  page.on("pageerror",e=>errors.push(e.message));page.setDefaultTimeout(11000);await page.route("**/*",route=>new URL(route.request().url()).origin===srv.base?route.continue():route.abort());
  await page.goto(srv.base);await page.locator('[data-view="journal"]').first().click();await page.click("#jTeacherExports");
  const modal=page.locator(".te-veil"),te=k=>modal.locator('[data-te="'+k+'"]');
  // Observe the text and bar geometry actually painted on A4, not the DOM preview.
  await page.evaluate(()=>{
    let trace=window.reportCanvasTrace=[];
    const p=CanvasRenderingContext2D.prototype,txt=p.fillText,rect=p.fillRect;
    p.fillText=function(t,...rest){if(this.canvas.width===1190&&this.canvas.height===1684)trace.push({text:String(t)});return txt.call(this,t,...rest)};
    p.fillRect=function(x,y,w,h){if(this.canvas.width===1190&&this.canvas.height===1684&&this.fillStyle==="#506372")trace.push({bar:h});return rect.call(this,x,y,w,h)};
  });
  const canvas=async()=>await page.evaluate(()=>window.reportCanvasTrace.splice(0));
  const update=async()=>{await te("refresh").click();await te("verified").waitFor();await page.waitForFunction(()=>!document.querySelector(".te-veil [data-te='verified']").disabled);};
  async function save(name,template=false){
    const dest=path.join(tmp,name);await te("verified").check();page.once("dialog",d=>d.accept(dest));await te(template?"template":"save").click();
    await page.locator(".pg-veil #pgOk").waitFor();A.ok(fs.existsSync(dest),await page.locator(".pg-veil").innerText());
    await page.locator(".pg-veil #pgOk").click();await page.locator(".pg-veil").waitFor({state:"detached"});
    return dest;
  }
  await te("group").selectOption(group);await te("semester").selectOption("I");
  await update();
  const firstHeader=modal.locator('[data-header="0"]');await firstHeader.fill("STUDENT_ID");await modal.locator('[data-move="1"][data-step="-1"]').click();
  await update();A.deepEqual(await te("preview").locator("thead th").allTextContents().then(x=>x.slice(0,2)),["Группа","STUDENT_ID"]);
  const csv=await save("mapping.csv");A.match(fs.readFileSync(csv,"utf8"),/Demo group;'=2\+2;/);A.match(fs.readFileSync(csv,"utf8"),/;001;/);A.doesNotMatch(fs.readFileSync(csv,"utf8"),/C1/);
  const template=await save("template.csv",true);A.equal(fs.readFileSync(template,"utf8").trim().split(/\r?\n/).length,1);
  await te("format").selectOption("xlsx");await update();const xlsx=await save("mapping.xlsx");
  const xml=execFileSync("python3",["-c",`import zipfile,sys,xml.etree.ElementTree as E
with zipfile.ZipFile(sys.argv[1]) as z:
 root=E.fromstring(z.read('xl/worksheets/sheet1.xml')); ns={'m':'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
 assert root.find('.//m:f',ns) is None
 cells=root.findall('.//m:sheetData/m:row',ns)
 assert cells[0].find('m:c[@r="B1"]/m:is/m:t',ns).text=='STUDENT_ID'
 vals=[c.find('m:is/m:t',ns).text for r in cells[1:] for c in r.findall('m:c',ns) if c.get('t')=='inlineStr']
 assert '001' in vals and '=2+2' in vals and 'C1' not in vals
 assert {c.text for c in root.findall('.//m:c/m:v',ns)}=={'2','4','5'}
 print('valid mapping workbook')`,xlsx],{encoding:"utf8"});A.match(xml,/valid/);
  await te("mode").selectOption("brief");await te("format").selectOption("pdf");await update();
  A.match(await te("preview").innerText(),/2\/6/);A.doesNotMatch(await te("preview").innerText(),/001|Synthetic Peer/);
  const brief=await save("brief.pdf");A.equal((await PDFDocument.load(fs.readFileSync(brief))).getPageCount(),1);
  const briefCanvas=await canvas();A.deepEqual(briefCanvas.filter(x=>x.bar).map(x=>x.bar),[71,71,71]);A.ok(briefCanvas.some(x=>x.text==="Распределение оценок"));A.ok(briefCanvas.every(x=>![one,two,third,"Результаты по работам"].includes(x.text)));
  if(process.env.PV_EXPORT_EVIDENCE){fs.mkdirSync(process.env.PV_EXPORT_EVIDENCE,{recursive:true});fs.copyFileSync(brief,path.join(process.env.PV_EXPORT_EVIDENCE,"brief.pdf"))}
  await te("mode").selectOption("group");await update();
  A.match(await te("preview").innerText(),/Повторяемые сигналы|Карта прогресса/);
  A.match(await te("preview").innerText(),/Логическая/);
  const groupPdf=await save("group.pdf");A.ok((await PDFDocument.load(fs.readFileSync(groupPdf))).getPageCount()>=1);
  if(process.env.PV_EXPORT_EVIDENCE)fs.copyFileSync(groupPdf,path.join(process.env.PV_EXPORT_EVIDENCE,"group.pdf"));
  const groupDrawing=await canvas();A.ok(groupDrawing.some(x=>x.text==="Результаты по работам"));for(const value of [one,two,third,"Логическая"])A.ok(groupDrawing.some(x=>x.text===value));
  for(const [ids,signals] of [[false,false],[false,true],[true,false]]){
    await modal.locator("[data-gdetails]").setChecked(ids);await modal.locator("[data-gsignals]").setChecked(signals);await update();
    await save("group-"+ids+"-"+signals+".pdf");const shown=(await canvas()).map(x=>x.text);
    for(const name of [one,two,third])A.equal(shown.includes(name),ids);
    A.equal(shown.includes("Результаты по работам"),ids);A.equal(shown.includes("Результаты анализа"),signals);A.equal(shown.includes("Логическая"),signals);
  }
  await modal.locator("[data-gdetails]").check();await modal.locator("[data-gsignals]").check();
  // Empty grade distributions stay empty; long rosters repeat the table heading,
  // and a one-page brief refuses excess text instead of silently truncating it.
  const layout=await page.evaluate(async()=>{
    const r={heading:"Fixture",scopeCaption:"",journal:true,signals:false,columns:["STUDENT","ASSIGNMENT","GRADE","STATUS"],
      records:Array.from({length:110},(_,i)=>["ROW-"+i,i===53?"д".repeat(2200):"Work "+i,"—","No grade"]),
      stats:{students:110,records:110,graded:0,mean:null,observed:0,legacy:0,dist:[0,0,0,0],debts:0}};
    const doc=await PDFLib.PDFDocument.load(await JournalInsights.renderPdf(null,r)),text=window.reportCanvasTrace.splice(0);
    let oversize=false;try{await JournalInsights.renderPdf(null,{...r,singlePage:true,records:[],scopeCaption:"Пример ".repeat(7000)})}catch(err){oversize=String(err).includes("не помещается");}
    window.reportCanvasTrace.splice(0);return {pages:doc.getPageCount(),text,oversize};
  });
  A.ok(layout.pages>=4);A.ok(layout.oversize);A.equal(layout.text.filter(x=>x.text==="STUDENT").length,layout.pages);
  A.ok(layout.text.some(x=>x.text==="Оценки ещё не выставлены"));A.ok(!layout.text.some(x=>x.bar));A.ok(layout.text.some(x=>x.text==="ROW-109"));
  const aggregates=await srv.api("journal_teacher_export",{mode:"group",group,format:"pdf",group_signals:false,group_details:false});
  A.deepEqual(aggregates.rows,[]);A.deepEqual(aggregates.repeats,[]);A.ok(aggregates.lines.length>0); A.ok(aggregates.lines.every(x=>!String(x).includes("Synthetic Peer")&&!String(x).includes("=2+2")&&!String(x).includes("Record and signal history")));
  const withNames=await srv.api("journal_teacher_export",{mode:"group",group,format:"pdf",group_signals:false,group_details:true});
  A.notEqual(aggregates.token,withNames.token); A.ok(withNames.lines.some(x=>x.includes("Synthetic Peer")));
  await te("format").selectOption("html");await update();const html=await save("group.html");A.match(fs.readFileSync(html,"utf8"),/Content-Security-Policy/);
  await modal.locator("[data-close]").click();await modal.waitFor({state:"detached"});
  await page.click("#setBtn");await page.selectOption("#drawer.on #sLanguage","en");await page.waitForFunction(()=>PVI18n.getLanguage()==="en");await page.click("#drawer.on #drawerClose");await page.locator("#drawer.on").waitFor({state:"detached"});
  await page.click('[data-view="report"]');await page.locator("#repTeacherExports").waitFor();await page.waitForFunction(()=>Array.isArray(S.repGroups));await page.evaluate(()=>{S.sel.clear();S.sel.add("not-visible-fixture");});
  await page.click("#repTeacherExports");A.equal(await modal.count(),0);await page.evaluate(()=>S.sel.clear());await page.click("#repTeacherExports");
  await te("group").selectOption(group);await te("mode").selectOption("brief");await te("format").selectOption("pdf");await update();await save("review-brief-en.pdf");
  const english=(await canvas()).map(x=>x.text);A.ok(english.includes("Grade distribution"));A.ok(english.includes("Teaching brief"));A.ok(!english.includes(third));A.ok(!english.includes("Outstanding records"));
  await te("mode").selectOption("comments");await te("format").selectOption("json");await update();
  const json=JSON.parse(fs.readFileSync(await save("comments.json"),"utf8"));
  A.equal(json.records.length,2);A.ok(json.records.every(r=>r.comments.some(x=>x.includes("script"))));A.doesNotMatch(JSON.stringify(json),/UNSUPPORTED SECRET|FAKE QUOTE|Verified local quotation|grade|feedback/);
  await te("format").selectOption("csv");await update();A.match(fs.readFileSync(await save("comments.csv"),"utf8"),/'=2\+2/);
  await te("mode").selectOption("individual");await update();const zip=await save("individual.zip");
  await te("mode").selectOption("formative");await update();const formative=await save("formative.zip");
  execFileSync("python3",["-c",`import zipfile,sys
for num,file in enumerate(sys.argv[1:]):
 with zipfile.ZipFile(file) as z:
  assert z.testzip() is None
  assert set(z.namelist())=={'00001.html','index.csv'}
  assert '00001.html;Synthetic Peer;Demo group' in z.read('index.csv').decode('utf-8-sig')
  text=z.read(z.namelist()[0]).decode()
  assert 'Synthetic Peer' in text and 'Content-Security-Policy' in text
  assert '<script>' not in text and '<img' not in text and 'FAKE QUOTE' not in text and 'UNSUPPORTED SECRET' not in text
  if num==0: assert '4.5' in text and 'Verified local quotation' in text and '&lt;img' in text
  else: assert '4.5' not in text and 'Verified local quotation' not in text and 'Check a possible issue' in text
`,zip,formative]);
  await page.setViewportSize({width:390,height:780});A.ok(await modal.evaluate(e=>{const m=e.querySelector(".modal-body");return m.clientWidth<=innerWidth&&m.scrollWidth<=m.clientWidth+1}));
  A.deepEqual(fs.readFileSync(jf),before);A.deepEqual(errors,[]);
  // Back-end snapshot and local-only protection: changed grade invalidates approval; no overwrite.
  const opts={mode:"map",format:"csv",group,semester:"I",columns:[{key:"student",header:"Student"},{key:"grade",header:"Grade"}]},pre=await srv.api("journal_teacher_export",opts);
  await srv.api("journal_set",{group,student:one,code:"A1",grade:3});
  await A.rejects(srv.api("journal_teacher_export",{...opts,action:"write",token:pre.token,confirmed:true,path:path.join(tmp,"stale.csv")}));
  A.ok(!fs.existsSync(path.join(tmp,"stale.csv")));
  const fresh=await srv.api("journal_teacher_export",opts);await A.rejects(srv.api("journal_teacher_export",{...opts,action:"write",token:fresh.token,confirmed:true,path:csv}));
  console.log("RU/EN export centre: mapped XLSX/CSV, blank template, real one-page and paginated PDFs, all four name/signal selections and grade charts, isolated HTML/ZIP, comments JSON/CSV, stale preview and no overwrite passed");
 }finally{if(browser)await browser.close();await servers.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
