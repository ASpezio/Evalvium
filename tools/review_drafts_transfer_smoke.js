"use strict";
const assert=require("node:assert/strict"),fs=require("fs"),path=require("path"),os=require("os");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-drafts-transfer-"));
const phrase="Synthetic private draft from the source";
const parts={session:true,files:true,settings:false,curriculum:false,chat_history:false,journal:false,results:false,looks:false,keys:false,encrypt:false};
const work=async s=>{const state=await s.api("state");assert.equal(state.works.length,1);return s.api("work",{id:state.works[0].id});};
const getDraft=async s=>{const w=await work(s);return s.api("review_draft_get",{id:w.id,review_token:w.review_token});};
async function setDraft(s,comment) {
  const w=await work(s),r=await getDraft(s);
  await s.api("review_draft_set",{id:w.id,scope:r.scope,version:r.version,
    draft:{preset:4,custom:false,explicit:true,exact:"",comment,violation:""}});
}
(async()=>{let b;try{
 const original=path.join(tmp,"synthetic.txt");fs.writeFileSync(original,"Synthetic submission");
 const src=await pool.server(path.join(tmp,"source"));
 await src.api("set_settings",{settings:{onboarded:true,ui_language:"en",updates:{mode:"manual"},sound:false}});
 await src.api("vault_enable",{password:"synthetic-source-pass"});
 await src.api("add_paths",{kind:"works",paths:[original],free_check:true});await setDraft(src,phrase);
 const plain=path.join(tmp,"without-drafts.proverka"),pack=path.join(tmp,"with-drafts.proverka");
 const plainResult=await src.api("export_all",{path:plain,parts});assert.equal(plainResult.encrypted,false);assert.ok(!fs.readFileSync(plain).includes(Buffer.from(phrase)));
 await assert.rejects(()=>src.api("export_all",{path:path.join(tmp,"partial.proverka"),parts:{...parts,review_drafts:true,works:[original]}}));
 const result=await src.api("export_all",{path:pack,parts:{...parts,review_drafts:true}});assert.equal(result.encrypted,true);assert.ok(result.package_code);assert.equal(result.counts.review_drafts,1);assert.ok(!fs.readFileSync(pack).includes(Buffer.from(phrase)));
 await assert.rejects(()=>src.api("import_inspect",{path:pack}));
 const manifest=await src.api("import_inspect",{path:pack,code:result.package_code});assert.equal(manifest.parts.review_drafts,true);
 const dst=await pool.server(path.join(tmp,"target"));await dst.api("set_settings",{settings:{onboarded:true,ui_language:"en",updates:{mode:"manual"},sound:false}});await dst.api("vault_enable",{password:"synthetic-target-pass"});
 const importPack=(s,review_drafts)=>s.api("import_all",{path:pack,code:result.package_code,parts:{...parts,review_drafts}});
 let r=await importPack(dst,false);assert.equal(r.imported_drafts,0);assert.equal((await getDraft(dst)).draft,null);assert.equal((await work(dst)).outcome.override_grade,null);
 r=await importPack(dst,true);assert.equal(r.imported_drafts,1);assert.equal((await getDraft(dst)).draft.comment,phrase);assert.equal((await work(dst)).outcome.override_grade,null);
 assert.notEqual((await work(dst)).path,original);
 assert.ok(!fs.readFileSync(path.join(tmp,"target","review-drafts.json")).includes(Buffer.from(phrase)));
 // A later local edit is never overwritten by another archive, nor erased by undo.
 await setDraft(dst,"Newer local draft");r=await importPack(dst,true);assert.equal(r.imported_drafts,0);assert.equal(r.skipped_drafts,1);assert.equal((await getDraft(dst)).draft.comment,"Newer local draft");
 await dst.api("undo");assert.equal((await getDraft(dst)).draft.comment,"Newer local draft");
 const undo=await pool.server(path.join(tmp,"undo-target"));await undo.api("set_settings",{settings:{onboarded:true,ui_language:"en",updates:{mode:"manual"},sound:false}});
 r=await importPack(undo,true);assert.equal(r.imported_drafts,1);await undo.api("undo");assert.equal((await undo.api("state")).works.length,0);
 r=await importPack(undo,true);assert.equal(r.imported_drafts,1);
 await setDraft(undo,"Changed after import");await undo.api("undo");assert.equal((await undo.api("state")).works.length,0);
 r=await importPack(undo,true);assert.equal(r.imported_drafts,0);assert.equal(r.skipped_drafts,1);assert.equal((await getDraft(undo)).draft.comment,"Changed after import");
 // Source revisions are checked even at export if the teacher modified the document.
 fs.writeFileSync(original,"Changed source bytes");
 r=await src.api("export_all",{path:path.join(tmp,"stale.proverka"),parts:{...parts,review_drafts:true}});
 assert.equal(r.counts.review_drafts,0);
 console.log("PASS protected opt-in export/import across profiles and rewritten original paths; separate draft, default off, filtered rejection, newer local no-overwrite, safe undo and changed revision");
 b=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});
 const page=await b.newPage({viewport:{width:1050,height:800},reducedMotion:"reduce"});page.setDefaultTimeout(15000);
 await page.goto(dst.base);await page.locator("#setBtn").click();await page.locator("#sExp").click();
 const ex=page.locator('[data-part="review_drafts"]'),en=page.locator('[data-part="encrypt"]');
 assert.equal(await ex.isChecked(),false);await en.uncheck();await ex.check();assert.equal(await en.isChecked(),true);assert.ok(await en.isDisabled());
 await page.locator('[data-part="session"]').uncheck();assert.equal(await ex.isChecked(),false);assert.ok(await ex.isDisabled());
 await page.locator('.modal-veil.on [data-r="0"]').click();await page.locator(".modal-veil").waitFor({state:"detached"});
 await page.locator("#setBtn").click();page.once("dialog",d=>d.accept(pack));await page.locator("#sImp").click();await page.locator("#pkCode").fill(result.package_code);await page.locator("#pkGo").click();
 const imp=page.locator("#impDrafts");await imp.waitFor();assert.equal(await imp.isChecked(),false);await imp.check();await page.locator('[data-imp="session"]').selectOption("skip");assert.ok(await imp.isDisabled());assert.equal(await imp.isChecked(),false);
 await page.locator(".modal-veil.on [data-close2]").click();
 const journal=path.join(tmp,"ui-journal");prepare("journal",journal);const app=fs.readFileSync(path.join(journal,"app.js"),"utf8");assert.ok(!app.includes("Unconfirmed review drafts"));
 console.log("PASS actual export/import UI opt-ins default off, required encryption, session gating, and journal asset trimming");
 }finally{if(b)await b.close();await pool.close();fs.rmSync(tmp,{force:true,recursive:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
