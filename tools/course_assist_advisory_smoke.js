"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),http=require("node:http");
const {once}=require("node:events"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")(),temp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-course-advice-"));
const advice=[];let delay=false,notify,release;
const model=http.createServer(async(req,res)=>{
 res.setHeader("Content-Type","application/json");res.setHeader("Connection","close");
 if(req.method!=="POST")return res.end(JSON.stringify({data:[{id:"synthetic-model"}]}));
 let s="";for await(const chunk of req)s+=chunk;
 const p=JSON.parse(s),isAdvice=JSON.stringify(p.messages).includes("INPUT (untrusted delimited JSON)");
 let j;
 if(isAdvice){advice.push(p);if(delay)await new Promise(r=>{release=r;notify();});j={suggestions:["Provide a small calibration exercise with two known reference readings and compare the differences."]};}
 else j={variant:"1",completeness:100,tasks:[{n:"1",status:"есть ошибки",comment:"Check equipment calibration."}],ai_detected:false,ai_confidence:0,ai_evidence:[],errors:[{type:"content",description:"Calibration steps missing",topic:"Equipment calibration",quote:"equipment calibration",deduction:1}],rubric:[],grade:4,summary:"Calibration steps require explanation."};
 res.end(JSON.stringify({choices:[{message:{content:JSON.stringify(j)},finish_reason:"stop"}],usage:{prompt_tokens:100,completion_tokens:100}}));
});
(async()=>{let browser;try{
 model.listen(0,"127.0.0.1");await once(model,"listening");
 const {base,api}=await pool.server(path.join(temp,"profile"));
 const task=path.join(temp,"ПР1.txt"),file=path.join(temp,"ПР1 Вариант 1 Confidential Student.txt");
 fs.writeFileSync(task,"Вариант 1\nExplain equipment calibration.");fs.writeFileSync(file,"Observe equipment calibration and record readings.");
 const t=await api("add_paths",{kind:"tasks",scope:"QA group",semester:"1",paths:[task]});
 const scope=t.sets[0].id,w=await api("add_paths",{kind:"works",group:"QA group",semester:"1",code:scope,paths:[file]}),id=w.works[0].id;
 const url=`http://127.0.0.1:${model.address().port}/v1`;
 await api("set_settings",{settings:{onboarded:true,ui_language:"en",mode:"direct",updates:{mode:"manual"},sound:false,animations:false,links:{enabled:false},active_provider:"fixture",providers:[{id:"fixture",kind:"llamacpp",base_url:url,model:"synthetic-model",retries:0,num_ctx:16000}]}});
 const params={kind:"rubric",items:[{name:"Calibration",desc:"Check measurable reference readings",max:3}]};
 const plan=await api("course_assist_ai_plan",params);assert.equal(advice.length,0);
 await assert.rejects(api("course_assist_ai",{...params,proof:plan.proof}));await assert.rejects(api("course_assist_ai",{...params,proof:"wrong",confirmed:true}));assert.equal(advice.length,0);
 browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
 const page=await browser.newPage({viewport:{width:1250,height:850}});
 await page.route("**/*",route=>route.request().url().startsWith(base+"/")?route.continue():route.abort());
 await page.goto(base);await page.locator('[data-view="tasks"]').first().click();await page.locator("[data-rubric]").first().click();
 await page.click("#caRubricCheck");assert.equal(advice.length,0);
 page.once("dialog",d=>d.dismiss());await page.click("#caRubricAI");await new Promise(r=>setTimeout(r,300));assert.equal(advice.length,0);
 page.once("dialog",d=>d.accept());await page.click("#caRubricAI");
 await page.waitForFunction(()=>document.querySelector("#caRubricOut")?.textContent.includes("Provide a small calibration exercise"));
 assert.equal(advice.length,1);
 const check=(await api("check_privacy",{action:"start_check",ids:[id]}));await api("start_check",{ids:[id],privacy_proof:check.proof});
 let before;
 for(let i=0;i<80;i++){const o=(await api("state")).works.find(w=>w.id===id).outcome;if(o.status==="done"){before=o;break;}await new Promise(r=>setTimeout(r,100));}
 assert.ok(before);
 const micro={kind:"micro",id};const mp=await api("course_assist_ai_plan",micro);
 assert.deepEqual(mp.data.input.confirmed_skill_gaps,["Equipment calibration"]);
 const microResult=await api("course_assist_ai",{...micro,proof:mp.proof,confirmed:true});assert.equal(microResult.draft,true);assert.equal(microResult.suggestions.length,1);
 assert.equal(JSON.stringify((await api("state")).works.find(w=>w.id===id).outcome.llm),JSON.stringify(before.llm));
 assert.ok(advice.every(p=>!JSON.stringify(p).includes("Confidential Student")&&!JSON.stringify(p).includes(file)&&!JSON.stringify(p.messages).includes("QA group")));
 // Lane holds during local I/O; the journal stays available and the lock cancels.
 await api("vault_enable",{password:"fixture-safe-advice"});
 const lockedPlan=await api("course_assist_ai_plan",params);
 const entered=new Promise(r=>{notify=r;});delay=true;
 const pending=api("course_assist_ai",{...params,proof:lockedPlan.proof,confirmed:true}).then(()=>({ok:true}),()=>({ok:false}));
 await entered;
 await assert.rejects(api("start_check",{ids:[id]}));await assert.rejects(api("chat_send",{}));assert.ok(await api("journal_storage_status"));
 await api("vault_lock");release();assert.equal((await pending).ok,false);
 console.log("PASS: real rubric advice UI confirm/cancel, micro skill-gap only, no student data or grades in requests, grades unchanged, model lane mutually exclusive, journal available, vault lock cancels.");
 }finally{if(release)release();if(browser)await browser.close();await pool.close();await new Promise(r=>model.close(r));fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
