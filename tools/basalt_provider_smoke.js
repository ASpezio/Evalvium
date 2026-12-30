"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),http=require("node:http");
const {once}=require("node:events"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")(),temp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-basalt-"));
const requests=[];let available=true;
const model=http.createServer(async(req,res)=>{
  res.setHeader("Content-Type","application/json");res.setHeader("Connection","close");
  if(req.method==="GET"){requests.push({path:req.url,method:req.method});assert.equal(req.url,"/v1/models");return res.end(JSON.stringify({data:available?[{id:"synthetic-basalt-model"}]:[]}));}
  let s="";for await(const chunk of req)s+=chunk;
  assert.equal(req.method,"POST");assert.equal(req.url,"/v1/chat/completions");
  const p=JSON.parse(s);requests.push({method:req.method,body:p});
  res.end(JSON.stringify({choices:[{message:{content:JSON.stringify({suggestions:["Use a measurable reference value."]})},finish_reason:"stop"}],usage:{prompt_tokens:100,completion_tokens:10}}));
});
(async()=>{let browser;try{
  model.listen(0,"127.0.0.1");await once(model,"listening");
  const {base,api}=await pool.server(path.join(temp,"profile"));
  const url="http://127.0.0.1:"+model.address().port+"/v1";
  await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,ui_language:"en",updates:{mode:"manual"},sound:false,animations:false,providers:[],active_provider:""}});
  const task=path.join(temp,"ПР1.txt");fs.writeFileSync(task,"Вариант 1\nDefine calibration.");
  await api("add_paths",{kind:"tasks",scope:"QA group",semester:"1",paths:[task]});
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
  const page=await browser.newPage({viewport:{width:1250,height:850}});
  await page.route("**/*",route=>route.request().url().startsWith(base+"/")?route.continue():route.abort());
  await page.goto(base);
  await page.locator('[data-view="model"]').first().click();
  await page.click("#addProv");
  await page.getByRole("button",{name:/Basalt/}).click();
  await page.locator('[data-f="base_url"]').fill(url);
  await page.locator('[data-f="base_url"]').press("Tab");
  await page.waitForFunction(()=>document.querySelector('[data-f="base_url"]')?.value.includes("/v1"));
  await page.click("#loadModels");
  await page.locator('[data-pickm="synthetic-basalt-model"]').waitFor({timeout:15000});
  await page.click('[data-pickm="synthetic-basalt-model"]');
  let provider;
  for(let i=0;i<80;i++){provider=(await api("state")).settings.providers.find(p=>p.kind==="basalt");if(provider?.model==="synthetic-basalt-model")break;await new Promise(r=>setTimeout(r,100));}
  assert.equal(provider.model,"synthetic-basalt-model");assert.equal(provider.base_url,url);assert.equal(provider.private_endpoint,true);
  const post=()=>requests.filter(r=>r.method==="POST").length;
  const params={kind:"rubric",items:[{name:"Calibration",desc:"Check reference readings",max:3}]};
  const plan=await api("course_assist_ai_plan",params);assert.equal(post(),0);
  await assert.rejects(api("course_assist_ai",{...params,proof:plan.proof}));assert.equal(post(),0);
  available=false;
  await assert.rejects(api("course_assist_ai",{...params,proof:plan.proof,confirmed:true}),/Basalt model is missing/);assert.equal(post(),0);
  available=true;
  const result=await api("course_assist_ai",{...params,proof:plan.proof,confirmed:true});assert.equal(result.suggestions[0],"Use a measurable reference value.");assert.equal(post(),1);
  assert.equal(requests.filter(r=>r.method==="POST")[0].body.model,"synthetic-basalt-model");
  // Exercise the same visible rubric button including explicit confirmation.
  await page.locator('[data-view="tasks"]').first().click();await page.locator("[data-rubric]").first().click();
  page.once("dialog",d=>d.dismiss());await page.click("#caRubricAI");await new Promise(r=>setTimeout(r,250));assert.equal(post(),1);
  page.once("dialog",d=>d.accept());await page.click("#caRubricAI");
  await page.waitForFunction(()=>document.querySelector("#caRubricOut")?.textContent.includes("Use a measurable reference value."));
  assert.equal(post(),2);
  // A separately configured compatible proxy is never treated as Basalt.
  await api("set_settings",{settings:{providers:[{...provider,kind:"openai"}],active_provider:provider.id}});
  await assert.rejects(api("course_assist_ai_plan",params),/Select an active local model/);assert.equal(post(),2);
  await assert.rejects(api("set_settings",{settings:{providers:[{...provider,base_url:"https://remote.invalid/v1"}]}}),/Basalt/);
  console.log("PASS: explicit Basalt preset, model discovery, rubric UI confirmation, missing alias rejected, generic compatible proxy rejected, remote address rejected.");
}finally{if(browser)await browser.close();await pool.close();await new Promise(r=>model.close(r));fs.rmSync(temp,{recursive:true,force:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
