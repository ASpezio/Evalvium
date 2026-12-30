"use strict";
// Actual app controllers + Rust devserver; only an ephemeral local model and synthetic files.
// From repo root, after building tools/devserver: CARGO_TARGET_DIR=... node tools/capture_precision_model.js
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),http=require("node:http");
const {once}=require("node:events"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-model-capture-"));
const out=path.resolve(process.argv[2]||"docs/screenshots"),errors=[],requests=[],agentCalls=[],repeats=new Map();
const appearance={onboarded:true,ui:{detail_level:"professional"},look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"},concurrency:1,cache_results:false,journal_auto:false,reuse_copies:false};
const grade=(g=4,c=.83)=>({variant:"1",grade:g,grade_confidence:c,completeness:100,tasks:[{n:"1",status:"верно",comment:"Учебная сверка."}],ai_detected:false,ai_evidence:[],ai_confidence:0,rubric:[],errors:[],summary:"Учебный пример проверки."});
const answer=(message)=>({choices:[{finish_reason:message.tool_calls?"tool_calls":"stop",message:{role:"assistant",...message}}],usage:{prompt_tokens:120,completion_tokens:40,total_tokens:160}});
const server=http.createServer(async(req,res)=>{
  let raw=""; for await(const b of req)raw+=b;const body=raw?JSON.parse(raw):{};
  const json=(data,status=200)=>{res.writeHead(status,{"Content-Type":"application/json","Connection":"close"});res.end(JSON.stringify(data));};
  requests.push({url:req.url,body});
  if(req.url==="/api/tags")return json({models:[{name:"учебный-стенд:vision"}]});
  if(req.url==="/api/chat")return json({done:true,message:{role:"assistant",content:"Готов"}});
  if(req.url.endsWith("/models"))return json({data:[{id:"учебный-стенд"},{id:"дополнительная-модель"}]});
  if(!req.url.endsWith("/chat/completions"))return json({error:"Not a fixture endpoint"},404);
  await new Promise(r=>setTimeout(r,150));
  const items=JSON.stringify(body.messages||[]);
  if(body.tools?.length){
    const order=["get_student_work","get_assignment","get_answer_key","get_grading_criteria","scan_work","submit_grade"];
    const n=body.messages.filter(m=>m.role==="tool").length;
    const name=order[n];
    const wid=/work_id=\\?"([^"\\]+)\\?"/.exec(items)?.[1];
    const args={work_id:wid||"?"};
    if(name==="submit_grade")Object.assign(args,grade());
    if(!name)return json(answer({content:JSON.stringify(grade())}));
    agentCalls.push(name);
    return json(answer({content:null,tool_calls:[{id:"fixture-"+n,type:"function",function:{name,arguments:JSON.stringify(args)}}]}));
  }
  if(items.includes("готов?"))return json(answer({content:"Готов"}));
  const example=Number(/SYNTHETIC_CASE_(\d)/.exec(items)?.[1]||0);
  const n=repeats.get(example)||0;repeats.set(example,n+1);
  const vals=[5,3.5,3,5,4.5,3],outcome=grade(example===4&&n%2?4:vals[example]||4,[.96,.68,.94,.91,.83,.5][example]);
  if(example===5)outcome.tasks[0].status="не из схемы"; // Exercises the invalid-response path.
  return json(answer({content:JSON.stringify(outcome)}));
});
const write=(name,text)=>{const file=path.join(temp,name);fs.writeFileSync(file,text);return file;};
(async()=>{let browser;
  try{
    fs.mkdirSync(out,{recursive:true});server.listen(0,"127.0.0.1");await once(server,"listening");
    const addr="http://127.0.0.1:"+server.address().port;
    const system=await pool.server(path.join(temp,"profile"));
    const {base,api}=system;
    const providers=[{id:"fixture",kind:"llamacpp",name:"Учебный стенд",model:"учебный-стенд",base_url:addr+"/v1",num_ctx:16384,retries:0,timeout:10,structured:true}];
    await api("set_settings",{settings:{...appearance,providers,active_provider:"fixture",mode:"agent",double_check:{enabled:false}}});
    const names=["Примерова Алина","Пробников Макар","Тестова Софья","Образцов Илья","Демо Мария","Учебный Артём"];
    await api("add_paths",{kind:"tasks",paths:[write("ПР1.txt","Вариант 1\nПосчитайте произведение 15 и 2."),write("Ответы ПР1.txt","Вариант 1\nОтвет: 30.")]});
    const set=(await api("state")).sets[0],subject="Математика";
    await api("set_settings",{settings:{subjects:[subject],set_subjects:{[set.id]:subject}}});
    for(const [i,name] of names.entries()){
      const a=await api("add_paths",{kind:"works",paths:[write(name+" Вариант 1.txt","Вариант 1. Расчёт: 15 × 2 = 30. SYNTHETIC_CASE_"+i)],code:set.id,group:"Учебная группа"});
      assert.equal(a.added_ids.length,1);
    }
    browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM ||undefined});
    const pageFor=async(base,viewport={width:1480,height:1040},scale=1)=>{
      const p=await browser.newPage({viewport,deviceScaleFactor:scale,reducedMotion:"reduce",colorScheme:"light"});
      await p.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
      p.on("pageerror",e=>errors.push(String(e)));p.setDefaultTimeout(15000);await p.goto(base);
      await p.locator('#app[data-style="precision"] .page-head').waitFor();
      await p.evaluate(()=>document.fonts.ready);return p;
    };
    const go=async(p,v)=>{await p.locator('[data-view="'+v+'"]').click();await p.locator('.step[data-view="'+v+'"][aria-current="page"]').waitFor();};
    const shot=async(p,name,locator)=>{await p.evaluate(()=>document.fonts.ready);await (locator||p).screenshot({path:path.join(out,name+".png"),animations:"disabled"});console.log("Captured",name);};
    const page=await pageFor(base);
    // Primary provider configured locally; actual Quick connect tab, never install/pull.
    await go(page,"model");
    await page.locator('[data-q="ollama"]').click();
    await page.locator("#quickPanel").getByText("Ollama",{exact:false}).first().waitFor();
    await shot(page,"model");
    // Run a real MCP agent over synthetic text and inspect the real session log.
    await go(page,"check");
    const ids=(await api("state")).works.slice(0,2).map(w=>w.id);
    const plan=await api("check_privacy",{action:"start_check",ids});
    await api("start_check",{ids,privacy_proof:plan.proof});
    await go(page,"mcplog");
    await page.waitForFunction(()=>!S.run.running && S.mcpLog.some(m=>String(m.msg).includes("submit_grade")) && S.speed.list.length>0);
    await page.waitForFunction(()=>document.querySelector("#mlStats").innerText.includes("get_student_work"));
    assert(agentCalls.includes("get_student_work")&&agentCalls.includes("get_assignment")&&agentCalls.includes("get_answer_key")&&agentCalls.includes("submit_grade"));
    await page.locator(".toast").first().waitFor({state:"detached",timeout:10000}).catch(()=>{});
    // The completed-run refresh can move the page while the toast is closing.
    await go(page,"mcplog");
    await page.locator("#mlFollow + .track").click();await page.locator("#console").evaluate(el=>el.scrollTop=0);
    await shot(page,"mcplog");
    // Teacher grades before validation; the report must not change them.
    const teacher=[5,4.5,3,5,4.5,2],works=(await api("state")).works;
    for(const w of works){const i=names.findIndex(n=>w.name.startsWith(n));assert.ok(i>=0);await api("set_override",{id:w.id,grade:teacher[i],confirm_grade:true});}
    await api("set_settings",{settings:{mode:"direct"}});
    const before=(await api("state")).works.map(w=>[w.id,w.outcome.final_grade]);
    await page.reload();await go(page,"model");
    const fold=page.locator('[data-fold="validation"]');
    if(!await fold.getAttribute("open")) { if(!await fold.evaluate(n=>n.open))await fold.locator("summary").click(); }
    await page.locator("#labSelect").click();assert.equal(await page.locator("[data-gold]:checked").count(),6);await page.locator("#labAdd").click();await page.locator('[data-lab-tab="gold"]').filter({hasText:"6"}).waitFor();
    await page.locator('[data-lab-tab="passport"]').click();await page.locator("#labStart").click();
    const intervals=page.locator("#labBody details").filter({has:page.getByText("95 % интервалы по работам",{exact:true})});
    await intervals.waitFor();const run=(await api("validation_state")).runs.at(-1);
    assert.equal(run.total,6);assert.equal(run.failed,1);assert.equal(run.a.bootstrap.n,5);assert.equal(run.a.bootstrap.resamples,2000);
    assert.deepEqual((await api("state")).works.map(w=>[w.id,w.outcome.final_grade]),before);
    await page.setViewportSize({width:1480,height:1560});
    await page.locator(".toast").first().waitFor({state:"detached",timeout:10000});
    await shot(page,"passport",page.locator("#validationLab"));
    await shot(page,"passport-intervals",intervals);
    // Real subject-reference controls including both substitutions from the handbook.
    await go(page,"tasks");
    await page.locator("[data-sub-check]").first().click();
    await page.locator("#subExcel").fill("Расчёт | A1=20; B1=3 -> C1=60\nРасчёт | A1=15; B1=2 -> C1=30");
    await page.locator("#subFormula").fill("$a\\cdot b$");
    await page.locator("#subSave").click();await page.locator("#subSave").waitFor({state:"detached"});
    await page.locator("[data-sub-check]").first().click();
    assert.match(await page.locator("#subExcel").inputValue(),/C1=60\n.*C1=30/);
    await page.locator("#subReady").filter({hasText:"Настройки"}).waitFor();
    await shot(page,"subject-checks",page.locator(".modal-veil.on .modal").last());
    await page.close();
    // Model-checkers example: explicit opt-in controls on a blank profile. No grading here.
    const blank=await pool.server(path.join(temp,"blank"));
    await blank.api("set_settings",{settings:{...appearance,providers:[{...providers[0],model:""}],active_provider:"fixture",double_check:{enabled:true,when:"disputed",policy:"primary",max_diff:2,checkers:[{provider:"",model:"",num_ctx:16384}]}}});
    const b=await pageFor(blank.base);
    await go(b,"model");const dc=b.locator('[data-fold="dc"]');
    if(!await dc.evaluate(n=>n.open))await dc.locator("summary").click();
    assert.ok(await b.locator("#dcOn").isChecked());
    assert.equal(await b.locator("#dcWhen").inputValue(),"disputed");
    assert.equal(await b.locator("[data-ck-model]").first().inputValue(),"");
    assert.equal((await blank.api("state")).works.length,0);
    await dc.evaluate(el=>el.scrollIntoView({block:"start"}));await shot(b,"model-checkers");
    // Successful test response in the real connection wizard; all on loopback.
    await b.close();
    const wizard=await pageFor(blank.base,{width:1366,height:1260},1.5);await go(wizard,"model");
    await wizard.locator("#modelSetup").click();await wizard.locator('[data-profile="ollama"]').click();await wizard.locator("#msUrl").fill(addr);await wizard.locator("#msList").click();
    await wizard.locator("#msTest").click();await wizard.waitForFunction(()=>document.querySelector("#msSave")?.disabled===false);
    assert.match(await wizard.locator("#msStatus").innerText(),/Готов/);
    await shot(wizard,"provider-wizard",wizard.locator(".modal-veil.on .modal").last());
    await wizard.close();assert.deepEqual(errors,[]);
    console.log("OK — fixture requests",requests.length,"real agent tools",agentCalls.join(", "),"; no external provider, no real data, nothing installed.");
  }finally{await browser?.close();await pool.close();server.closeAllConnections();if(server.listening)await new Promise(r=>server.close(r));fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
