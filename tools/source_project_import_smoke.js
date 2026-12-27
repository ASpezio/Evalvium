"use strict";
// Actual engine + local ZIPs, anonymous synthetic coursework. No model or external requests.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict"),servers=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-project-zip-")),fixtures=path.resolve(__dirname,"fixtures","source-coursework");
 try{
  const {api}=await servers.server(path.join(tmp,"profile"));
  const file=path.join(tmp,"project.zip"),baseline=fs.readFileSync(path.join(fixtures,"source-project.zip"));
  const group="Synthetic",student="Student QA",base={kind:"works",paths:[file],group,semester:1,free_check:true,lms_mode:"source_project"};
  const roster={group,names:[student]},rp=await api("operation_preview",{target:"journal_roster",params:roster});await api("operation_apply",{target:"journal_roster",params:roster,revision:rp.revision});
  const apply=(p)=>api("operation_apply",{target:"import_planned",revision:p.revision,params:{...base,lms_digest:p.lms_digest,rows:p.rows.map(r=>({...r,student,confirmed:true}))}});
  fs.writeFileSync(file,baseline);
  const stale=await api("intake_plan",base);assert.ok(stale.lms_digest);
  assert.deepEqual((await api("state")).works,[],"preview must not create submissions");
  fs.copyFileSync(path.join(fixtures,"source-project-changed.zip"),file);
  await assert.rejects(apply(stale),"a changed ZIP must not be imported against old confirmation");
  assert.deepEqual((await api("state")).works,[]);
  fs.writeFileSync(file,baseline);
  const plan=await api("intake_plan",base);
  assert.deepEqual(plan.rows.map(r=>r.path).sort(),["src/python/grades.py","src/cpp/totals.cpp","src/js/normalize.js","notebooks/report.ipynb","writeup/report.tex"].sort());
  assert.equal(new Set(plan.rows.map(r=>r.bundle)).size,1,"one explicit project, not one submission per directory");
  const result=await apply(plan);assert.equal(result.added_ids.length,1);assert.equal(result.added_files,5);
  const state=await api("state");assert.equal(state.works.length,1);assert.equal(state.works[0].student,student);
  const prompt=(await api("prompt_preview",{id:result.added_ids[0]})).user;
  for(const marker of ["PY_MARK","CPP_MARK","JS_MARK","IPYNB_MARK","NB_OUT","TEX_MARK"])assert.ok(prompt.includes(marker),marker);
  assert.ok(!prompt.includes("PRIVATE_RICH_DATA")&&!prompt.includes("PRIVATE_JS_DATA"));
  assert.deepEqual(fs.readFileSync(file),baseline);console.log("OK: stale project rejected; one confirmed submission with five original source files, no binary or active output.");
 }finally{await servers.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
