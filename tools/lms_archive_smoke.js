"use strict";
// Синтетические файлы и пустой профиль, без LMS-аккаунта и без запуска модели.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const http=require("node:http"), {once}=require("node:events");
const {execFileSync}=require("node:child_process"), {chromium}=require("playwright"),servers=require("./audit_smoke_server")();
function zip(out,entries){
  execFileSync(process.env.PV_PYTHON||(process.platform==="win32"?"python":"python3"),["-c",
    'import sys,json,zipfile\nwith zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as z:\n for k,v in json.load(sys.stdin).items(): z.writestr(k,v)',out],{input:JSON.stringify(entries)});
}
(async()=>{
  const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-lms-")),data=path.join(tmp,"profile"),group="LMS QA";
  let browser;
  const calls=[];
  const endpoint=http.createServer(async(req,res)=>{
    res.setHeader("Content-Type","application/json");
    if(req.method!=="POST"){res.end('{"data":[]}');return;}
    let body="";for await(const chunk of req)body+=chunk;
    calls.push(JSON.parse(body));
    const reply={grade:4,completeness:80,summary:"Synthetic review only",tasks:[],ai_detected:false,ai_confidence:0,
      ai_evidence:[],errors:[],rubric:[],variant:""};
    res.end(JSON.stringify({choices:[{finish_reason:"stop",message:{role:"assistant",content:JSON.stringify(reply)}}]}));
  });
  try {
    const {api,base}=await servers.server(data);
    endpoint.listen(0,"127.0.0.1");await once(endpoint,"listening");
    await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},providers:[{id:"fixture",kind:"openai",name:"QA fixture",model:"fixture",base_url:"http://127.0.0.1:"+endpoint.address().port+"/v1",retries:0}],active_provider:"fixture",journal_auto:false,cache_results:false,concurrency:1,sound:false,animations:false}});
    const names=["Ivanov Ivan","Ivanov Igor","Smirnov Petr"];
    await api("group_save",{name:group,roster:names});
    const dir=path.join(tmp,"class-folder"),classFile=path.join(tmp,"Classroom.zip"),cv=path.join(tmp,"Canvas.zip"),md=path.join(tmp,"Moodle.zip");
    const content=key=>"An answer written for this synthetic student. The final calculation is explained step by step. "+key;
    const entries={"Homework/Ivanov Ivan/answer.txt":content("A"),"Homework/Ivanov Ivan/note.md":content("B"),
      "Homework/Ivanov.txt":content("C"),"Homework/Smirnov Petr - answer.txt":content("D"),
      "Homework/other.bin":"inert non-coursework","Homework/.hidden.txt":"inert metadata"};
    zip(classFile,entries);for(const [k,v] of Object.entries(entries)){const f=path.join(dir,k);fs.mkdirSync(path.dirname(f),{recursive:true});fs.writeFileSync(f,v);}
    zip(cv,{"ivanovivan_12_70_answer.txt":content("first"),"ivanovivan_12_70_note.md":content("note"),
      "ivanovivan_12_71_answer.txt":content("new attempt"),"smirnovpetr_LATE_20_91_work.txt":content("late"),
      "anonymous_18_39_misc.txt":content("unknown"),"group_27_333_work.txt":content("group"),"unrelated.unknown":"not imported"});
    zip(md,{"Ivanov Ivan_132_assignsubmission_file/report.txt":content("moodle"),"Ivanov Ivan_132_assignsubmission_file/note.md":content("md note")});
    const opt=(p,mode)=>({kind:"works",paths:[p],group,semester:"II",free_check:true,lms_mode:mode});
    const plan=(p,m)=>api("intake_plan",opt(p,m)),by=(p,n)=>p.rows.find(r=>r.path.includes(n));
    const commit=(params,p,rows)=>api("operation_apply",{target:"import_planned",revision:p.revision,params:{...params,lms_digest:p.lms_digest,rows:rows.map(r=>({...r,confirmed:true}))}});
    const a=await plan(classFile,"classroom"),d=await plan(dir,"generic");
    for(const result of [a,d]){
      assert.equal(result.rows.length,4);assert.equal(result.skipped.length,2);
      assert.equal(by(result,"Ivanov.txt").student,"");assert.match(by(result,"Ivanov.txt").warnings.join(),/LMS_AMBIGUOUS/);
      assert.equal(by(result,"Ivanov Ivan/answer").student,names[0]);assert.equal(by(result,"note.md").bundle,by(result,"Ivanov Ivan/answer").bundle);
      assert.equal(by(result,"Smirnov Petr").student,names[2]);
    }
    const canvas=await plan(cv,"canvas");
    assert.equal(by(canvas,"12_70_answer").student,names[0]);assert.equal(by(canvas,"12_70_answer").bundle,by(canvas,"12_70_note").bundle);
    assert.notEqual(by(canvas,"12_70_answer").bundle,by(canvas,"12_71_answer").bundle);
    assert.equal(by(canvas,"smirnovpetr").student,names[2]);assert.equal(by(canvas,"anonymous").student,"");assert.equal(by(canvas,"group_").student,"");
    const moodle=await plan(md,"auto");assert.equal(moodle.rows[0].lms_source,"moodle");assert.equal(moodle.rows[0].student,names[0]);assert.equal(moodle.rows[0].bundle,moodle.rows[1].bundle);
    const typo=path.join(tmp,"typo.zip");zip(typo,{"Smirnvo answer.md":content("typo")});const hint=await plan(typo,"classroom");
    assert.equal(hint.rows[0].student,"");assert.match(hint.rows[0].warnings.join(),/LMS_SUGGEST: Smirnov Petr/);
    const conflict=path.join(tmp,"collision.zip");zip(conflict,{"ivanovivan_1_10_note.txt":content("x"),"ivanovivan_2_22_note.txt":content("y")});
    assert.ok((await plan(conflict,"auto")).rows.every(r=>!r.student&&r.warnings.includes("LMS_ID_CONFLICT")));
    const limited=path.join(tmp,"many.zip"); zip(limited,Object.fromEntries(Array.from({length:1501},(_,i)=>[`notes/n${i}.txt`,""])));
    await assert.rejects(plan(limited,"generic"),/LMS_LIMIT/);
    fs.appendFileSync(path.join(dir,"Homework/Ivanov Ivan/answer.txt")," New revision.");
    await assert.rejects(commit(opt(dir,"generic"),d,d.rows.filter(r=>r.student)));
    assert.equal((await api("state")).works.length,0);
    assert.ok(!fs.existsSync(path.join(data,"imported","local-lms")),"previews must not materialize files");
    browser=await chromium.launch({headless:true,args:["--no-sandbox"]});
    const page=await browser.newPage({viewport:{width:1250,height:840}}),errors=[],requests=[];
    page.setDefaultTimeout(7500);page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
    page.on("request",r=>{if(r.url().includes("/api/"))requests.push(r.url().split("/api/").pop());});
    await page.goto(base);await page.locator('[data-view="works"]').first().click();await page.locator("#lmsArchiveBtn").waitFor();
    await page.locator("#lmsArchiveBtn").click();assert.match(await page.locator("#drawer").innerText(),/Пакетная загрузка работ/);
    await page.locator("#drawerClose").click();
    await page.evaluate(async({group})=>{S.state=await api("state");S.addGroup=group;S.workSemester="II";S.addAssignment="__free";
      PVI18n.setLanguage("en");go("works");},{group});
    const drop=async file=>{await page.evaluate(p=>handleFileDragDrop({payload:{type:"drop",paths:[p]}}),file);await page.locator("#mdLmsOther").click();};
    await drop(classFile);await page.selectOption("#lmsMode","classroom");assert.match(await page.locator("#lmsHelp").innerText(),/Google Drive/);
    assert.equal(await page.inputValue("#lmsGrp"),group);assert.equal(await page.inputValue("#lmsSem"),"II");
    const open=()=>page.locator("#lmsZip").click();await open();await page.locator("#batchFiles tr").first().waitFor();
    assert.match(await page.locator(".batch-veil").innerText(),/Several possible authors/);assert.ok(await page.locator("#batchApply").isDisabled());
    await page.click("#batchCancel");await page.locator(".batch-veil").waitFor({state:"detached"});assert.equal((await api("state")).works.length,0);
    await open();const unknown=page.locator("#batchFiles tr").filter({hasText:"Homework/Ivanov.txt"});await unknown.locator('[data-b="student"]').fill(names[1]);
    await page.locator("#batchApply").click();await page.locator("#lmsCheckBatch").waitFor();
    assert.match(await page.locator("#lmsResult").innerText(),/Submissions added: 3/);
    const works=(await api("state")).works;assert.equal(works.length,3);assert.ok(works.every(w=>w.free_check&&w.semester==="II"&&w.group===group));
    assert.deepEqual(works.map(w=>w.student).sort(),[...names].sort());assert.equal(requests.filter(v=>v==="start_check").length,0);
    const second=await plan(classFile,"classroom");assert.equal(second.rows.length,0);assert.equal(second.skipped.filter(v=>v.includes("LMS_DUPLICATE")).length,4);
    const im=await plan(md,"moodle");const outside=await commit(opt(md,"moodle"),im,im.rows);assert.equal(outside.added_ids.length,1);
    // Настоящий старт через экран конфиденциальности. Вместо модели только локальный предсказуемый ответ.
    const review=page.waitForRequest(r=>r.url().endsWith("/api/check_privacy")&&r.postDataJSON().action==="start_check");
    await page.locator("#lmsCheckBatch").click();assert.deepEqual((await review).postDataJSON().ids.sort(),works.map(w=>w.id).sort());
    assert.equal(calls.length,0);assert.equal(requests.filter(v=>v==="start_check").length,0);
    const started=page.waitForResponse(r=>r.url().endsWith("/api/start_check")&&r.ok());
    await page.locator("[data-safety-go]").click();await started;
    await page.waitForFunction(async()=>{const st=await api("state");return !st.running&&st.works.filter(w=>w.outcome.status==="done").length===3;},{},{timeout:30000});
    assert.equal((await api("state")).works.find(w=>w.id===outside.added_ids[0]).outcome.status,"pending");
    assert.ok(calls.length>=3);assert.ok(calls.every(c=>!JSON.stringify(c.messages).includes("step by step. moodle")));
    assert.deepEqual(errors,[]);
    const more=await plan(cv,"canvas");const added=await commit(opt(cv,"canvas"),more,more.rows.filter(r=>r.student));
    assert.equal(added.added_ids.length,3);assert.equal(added.added_files,4);
    zip(md,{"Ivanov Ivan_132_assignsubmission_file/report.txt":content("moodle revision 2"),"Ivanov Ivan_132_assignsubmission_file/note.md":content("md note")});
    const revised=await plan(md,"moodle");assert.equal(revised.rows.length,2,"new attempt must include unchanged attachments");
    const moved=revised.rows.map(r=>({...r,semester:"III"}));const last=await commit(opt(md,"moodle"),revised,moved);
    assert.equal(last.added_ids.length,1);assert.equal(last.added_files,2);
    const inNewScope=await api("intake_plan",{...opt(md,"moodle"),semester:"III"});assert.equal(inNewScope.rows.length,0,"dedup uses the confirmed scope");
    console.log("OK: offline ZIP/folder plans + stale/duplicate/conflict checks; actual RU/EN drag, confirmation, cancellation, manual matching, scoped batch, local fixture grading of exactly the three confirmed submissions.");
  }finally{if(browser)await browser.close();await servers.close();if(endpoint.listening)await new Promise(resolve=>endpoint.close(resolve));fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
