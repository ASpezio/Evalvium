"use strict";
// Real browser + Rust engine, no configured grading model or external requests.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {chromium}=require("playwright"),servers=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-group-ref-"));let browser;
 try{
  const {api,base}=await servers.server(path.join(tmp,"profile"));
  await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},sound:false,animations:false,providers:[]}});
  const put=(name,body)=>{const p=path.join(tmp,name);fs.writeFileSync(p,body);return p;};
  const text=(prefix,n)=>Array.from({length:n},(_,i)=>prefix+i).join(" ");
  const condition="Instructions: demonstrate a completed synthetic assignment using the supplied data and report important observations.";
  const sampleBody=text("reference",65);
  const files=[
    put("ПР1 - Условие.txt",condition),
    put("ПР1 - Пример.txt",sampleBody),
    put("ПР2 - Условие.txt","Independent assignment requiring different content."),
    put("ПР2 - Пример.txt",text("unrelated",65))
  ];
  const term="1 семестр 2026/27",prior="2 семестр 2025/26";
  await api("add_paths",{kind:"tasks",paths:files,semester:term});
  const oldDir=path.join(tmp,"prior");fs.mkdirSync(oldDir);
  const oldTask=path.join(oldDir,"ПР1 - Условие.txt"),oldExample=path.join(oldDir,"ПР1 - Пример.txt");
  fs.writeFileSync(oldTask,condition);fs.writeFileSync(oldExample,sampleBody);
  await api("add_paths",{kind:"tasks",paths:[oldTask,oldExample],semester:prior});
  const state=await api("state"),one=state.sets.find(s=>s.code==="ПР1"&&s.semester===term),two=state.sets.find(s=>s.code==="ПР2"&&s.semester===term);
  const old=state.sets.find(s=>s.code==="ПР1"&&s.semester===prior);
  assert.ok(old);
  assert.ok(one&&two);
  const sample=state.tasks.find(t=>t.name==="ПР1 - Пример.txt"&&t.semester===term),otherSample=state.tasks.find(t=>t.name==="ПР2 - Пример.txt"),oldSample=state.tasks.find(t=>t.name==="ПР1 - Пример.txt"&&t.semester===prior);
  assert.equal(sample.kind,"example");assert.equal(otherSample.kind,"example");
  const add=async(name,body,group,code=one.id,semester=term)=>{const p=put(name,body);return (await api("add_paths",{kind:"works",paths:[p],group,code,semester})).added_ids[0];};
  const a=await add("A.txt",sampleBody,"Group A");
  const b=await add("B.txt",text("reference",38)+" "+text("different",40),"Group A");
  const short=await add("Short.txt","Short answer only.","Group A");
  const foreign=await add("Foreign.txt",sampleBody,"Group B");
  const wrong=await add("Other task.txt",sampleBody,"Group A",two.id);
  const oldWork=await add("Previous term.txt",sampleBody,"Group A",old.id,prior);
  const workBefore=(await api("state")).works.map(w=>[w.id,w.outcome]);
  const plan=await api("comparison_plan",{id:a});
  assert.deepEqual(plan.references.map(r=>r.id),[sample.id]);
  const call=(query={})=>api("compare_group_reference",{id:a,reference_id:sample.id,...query});
  const r=await call();
  assert.equal(r.total,3);assert.equal(r.group,"Group A");
  assert.deepEqual(new Set(r.rows.map(x=>x.id)),new Set([a,b,short]));
  const rows=new Map(r.rows.map(w=>[w.id,w]));
  assert.equal(rows.get(a).status,"ok");assert.equal(rows.get(a).common,r.reference.fragments);
  assert.ok(rows.get(b).reference_only>0&&rows.get(b).work_only>0);
  assert.equal(rows.get(short).status,"work_short");
  assert.ok(!r.rows.some(w=>w.id===foreign||w.id===wrong||w.id===oldWork));assert.equal(r.semester,term);
  await assert.rejects(call({reference_id:otherSample.id}));
  await assert.rejects(call({detail_id:foreign}));await assert.rejects(call({detail_id:wrong}));await assert.rejects(call({detail_id:oldWork}));await assert.rejects(call({reference_id:oldSample.id}));
  const detail=await call({detail_id:b});
  assert.ok(detail.rows[0].reference.some(([s,k])=>k===1&&s.includes("reference0")));
  assert.ok(detail.rows[0].work.some(([s,k])=>k===0&&s.includes("different")));
  browser=await chromium.launch({headless:true,args:["--no-sandbox"]});
  const page=await browser.newPage({viewport:{width:1250,height:850}});
  const errors=[],external=[];page.on("pageerror",e=>errors.push(String(e)));
  await page.route("**/*",route=>{const url=route.request().url();if(!url.startsWith(base)&&!url.startsWith("blob:")&&!url.startsWith("data:")){external.push(url);return route.abort();}return route.continue();});
  await page.goto(base);await page.click('[data-view="works"]');
  await page.evaluate(id=>openWork(id),a);
  await page.locator("#wkMaterialsCompare").click();
  await page.getByRole("combobox",{name:"Загруженный образец преподавателя этого задания"}).selectOption(sample.id);
  await page.getByRole("button",{name:"Сравнить группу с выбранным образцом"}).click();
  const output=page.getByRole("heading",{name:"Сравнение группы с образцом"});await output.waitFor();
  assert.ok(await page.getByText("Общих фрагментов:",{exact:false}).count()>=2);
  assert.equal(await page.getByText("Мало текста в работе.",{exact:true}).count(),1);
  await page.getByRole("button",{name:"Сверить фрагменты рядом"}).last().click();
  await page.getByRole("button",{name:"К списку группы"}).waitFor();
  assert.ok(await page.locator(".modal-veil mark.m-same").count()>0);
  await page.getByRole("button",{name:"К списку группы"}).click();
  await page.getByRole("button",{name:"Сверить фрагменты рядом"}).last().waitFor();
  await api("set_settings",{settings:{ui_language:"en"}});await page.reload();await page.click('[data-view="works"]');
  await page.evaluate(id=>openWork(id),a);await page.locator("#wkMaterialsCompare").click();
  await page.getByRole("combobox",{name:"Instructor-uploaded example for this assignment"}).selectOption(sample.id);
  await page.getByRole("button",{name:"Compare the group with the selected example"}).click();
  await page.getByRole("heading",{name:"Group comparison with example"}).waitFor();
  assert.ok(await page.getByText("Too little submission text.",{exact:true}).isVisible());
  assert.deepEqual((await api("state")).works.map(w=>[w.id,w.outcome]),workBefore);
  assert.equal(fs.readFileSync(files[1],"utf8"),sampleBody);
  assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
  console.log("OK: explicit worked example, scoped current group, assignment and semester, short text, exact highlighted fragments, RU and EN, no grade changes or external requests.");
 }finally{await browser?.close();await servers.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
