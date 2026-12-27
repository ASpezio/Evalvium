"use strict";
// Real UI/backend; only synthetic files, no student data, model calls or media recording.
const assert=require("node:assert/strict"),fs=require("fs"),path=require("path"),os=require("os");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),{prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-review-ux-"));
(async()=>{
 let b;try{
 b=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});
 const profile=path.join(tmp,"profile"),fileA=path.join(tmp,"A.txt"),fileB=path.join(tmp,"B.txt");
 fs.writeFileSync(fileA,"Synthetic answer A");fs.writeFileSync(fileB,"Synthetic answer B");
 let server=await pool.server(profile);
 await server.api("set_settings",{settings:{onboarded:true,ui_language:"en",look_style:"notebook",font_size:18,theme:"contrast",sound:false,updates:{mode:"manual"}}});
 await server.api("vault_enable",{password:"synthetic-pass"});
 const rows=await server.api("add_paths",{kind:"works",paths:[fileA,fileB],free_check:true});
 assert.equal(rows.added_ids.length,2);
 const ctx=await b.newContext({viewport:{width:1150,height:800},reducedMotion:"reduce"}),p=await ctx.newPage();p.setDefaultTimeout(15000);
 let pageErrors=[],methods=[];p.on("pageerror",e=>pageErrors.push(String(e)));p.on("request",r=>methods.push(new URL(r.url()).pathname));
 const fresh=async()=>{await p.setViewportSize({width:1150,height:800});await p.goto(server.base);await p.locator('[data-view="works"]').click();await p.locator("tr.row .item-title").first().waitFor();};
 const open=async(name)=>{await p.setViewportSize({width:1150,height:800});await p.locator("tr.row").filter({hasText:name}).locator(".item-title").click();await p.locator("#reviewFocus").waitFor();await p.waitForFunction(()=>!document.querySelector("#ovrSave")?.disabled);};
 const get=async(name)=>{const s=await server.api("state");const w=s.works.find(w=>w.name===name);return await server.api("work",{id:w.id});};
 const readDraft=async(name)=>{const w=await get(name);return await server.api("review_draft_get",{id:w.id,review_token:w.review_token});};
 const waitSaved=()=>p.getByText("Draft saved locally.",{exact:false}).waitFor();
 try{
 await fresh();await open("A.txt");await p.setViewportSize({width:320,height:680});
 await p.click("#reviewFocus");assert.ok(await p.locator("#drawer").evaluate(el=>el.classList.contains("review-focus")));
 assert.ok(await p.locator("#wkReader,#wkSnapshot").count());
 await p.locator("#reviewFocus").focus();await p.keyboard.press("4");await p.locator('#ovr [data-g="4"][aria-pressed=true]').waitFor();
 await p.fill("#ovrComment","Synthetic draft secret 25");
 // Digits, navigation and save shortcuts must not accidentally grade while typing.
 await p.locator("#ovrComment").press("2");await p.locator("#ovrComment").press("Alt+n");await p.locator("#ovrComment").press("Control+Enter");
 assert.ok(await p.locator('#ovr [data-g="4"][aria-pressed=true]').count());
 await waitSaved();assert.equal((await get("A.txt")).outcome.override_grade,null);
 assert.equal((await readDraft("A.txt")).draft.preset,4);
 assert.ok(!fs.readFileSync(path.join(profile,"review-drafts.json")).includes(Buffer.from("Synthetic draft secret")));
 await p.locator("#reviewFocus").focus();for(let i=0;i<30;i++){await p.keyboard.press("Tab");assert.ok(await p.evaluate(()=>document.activeElement.closest("#drawer")!==null));}
 await p.keyboard.press("Escape");assert.ok(!(await p.locator("#drawer").evaluate(el=>el.classList.contains("review-focus"))));
 // Skip from focused work must preserve draft but never confirm a grade.
 await p.locator("#reviewFocus").focus();await p.keyboard.press("Alt+n");await p.locator("#drawerBody h2").filter({hasText:"B.txt"}).waitFor();
 assert.equal((await get("A.txt")).outcome.override_grade,null);
 await p.locator("#drawerClose").click();
 await open("A.txt");await p.getByText("Draft restored.",{exact:false}).waitFor();assert.equal(await p.locator('#ovr [data-g="4"][aria-pressed=true]').count(),1);
 assert.ok((await p.locator("#ovrComment").inputValue()).includes("Synthetic draft secret"));
 // Lock preserves encrypted drafts but hides text from the UI/backend until unlock.
 await p.keyboard.press("Control+l");await p.locator("#lockScreen").waitFor();
 assert.ok(!(await p.locator("#drawer").isVisible())||await p.locator("#drawer").getAttribute("aria-hidden")==="true");
 const locked=await server.api("state");assert.ok(locked.vault_locked);
 await p.goto("about:blank");await server.stop();server=await pool.server(profile);
 assert.ok((await server.api("state")).vault_locked);await server.api("vault_unlock",{password:"synthetic-pass"});
 await fresh();await open("A.txt");await p.getByText("Draft restored.",{exact:false}).waitFor();
 assert.equal(await p.locator('#ovr [data-g="4"][aria-pressed=true]').count(),1);
 await p.click("#ovrSave");await p.waitForFunction(()=>!document.querySelector("#drawer").classList.contains("on"));
 assert.equal((await get("A.txt")).outcome.override_grade,4);
 assert.equal((await readDraft("A.txt")).draft,null);
 // A changed source cannot inherit a prior unconfirmed grade/comment.
 await open("B.txt");await p.click('#ovr [data-g="5"]');await p.fill("#ovrComment","Previous version");
 await waitSaved();await p.locator("#drawerClose").click();fs.writeFileSync(fileB,"B changed bytes");
 await fresh();await open("B.txt");await p.getByText("A draft belongs to an older review revision.",{exact:false}).waitFor();
 assert.notEqual(await p.locator("#ovrComment").inputValue(),"Previous version");
 assert.equal((await get("B.txt")).outcome.override_grade,null);
 assert.equal((await readDraft("B.txt")).draft,null);
 await p.locator("#reviewDiscard").click();await p.getByRole("button",{name:"Yes",exact:true}).click();
 await p.getByText("Draft discarded.",{exact:false}).waitFor();
 assert.equal((await readDraft("B.txt")).stale,false);
 assert.deepEqual(pageErrors,[]);const forbidden=methods.filter(m=>/\/api\/(start_check|chat_send|local_pull)$/.test(m));
 assert.deepEqual(forbidden,[]);
 console.log("Existing startup probes:",methods.filter(m=>/\/api\/(test_provider|list_models)$/.test(m)));
 console.log("PASS: focus + keyboard (320px, font 18, high contrast), skip, encrypted draft, locked/restart restoration, explicit grade commit and stale discard");
 }finally{await ctx.close();await server.stop();}
 for(const edition of ["checking","journal"]){
   process.env.PV_UI_DIR=path.join(tmp,"ui-"+edition);prepare(edition,process.env.PV_UI_DIR);
   assert.equal(fs.existsSync(path.join(process.env.PV_UI_DIR,"review-ux.js")),edition==="checking");
   assert.equal(fs.existsSync(path.join(process.env.PV_UI_DIR,"review-voice.js")),edition==="checking");
 }
 console.log("PASS: physical UI trimming excludes both modules in journal-only");
 }finally{if(b)await b.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
