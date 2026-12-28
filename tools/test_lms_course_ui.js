"use strict";
// Browser component tests, synthetic IPC. Backend HTTP and storage are tested separately in Rust.
const {chromium}=require("playwright"),assert=require("node:assert/strict"),path=require("node:path");
(async()=>{
  const browser=await chromium.launch(process.env.PV_CHROMIUM?{executablePath:process.env.PV_CHROMIUM}:{}),page=await browser.newPage();const errors=[];page.on("pageerror",e=>errors.push(String(e)));
  try{
    await page.setContent('<button id="entry">LMS</button>');
    await page.evaluate(()=>{
      window.PVI18n={t:(ru,en)=>en};window.AppModules={full:()=>true};window.S={workSemester:""};
      window.sets=()=>[{id:"s1",code:"Demo"},{id:"s2",code:"Demo II"}];window.groupsList=()=>[{name:"Test G"}];window.termOptions=()=>'<option value="">None</option>';window.assignmentOptions=()=>'<option value="__free">Free</option>';window.workAssignment=()=>({free_check:true});window.esc=x=>{const e=document.createElement("span");e.textContent=String(x);return e.innerHTML;};window.PVBackendMessages={translate:String};window.pickSave=async()=>"/synthetic/new.csv";window.updateRail=()=>{};
      window.simpleModal=(title,body,opt)=>{const el=document.createElement("section");el.setAttribute('role','dialog');el.innerHTML='<div class="modal"><h2></h2>'+body+opt.foot+'</div>';el.querySelector('h2').textContent=title;document.body.appendChild(el);return{el,close:()=>el.remove()};};
      window.fixture={allow:false,writes:0,params:[],approved:[],calls:[]};
      window.askConfirm=async msg=>{fixture.approved.push(msg);return fixture.allow;};window.toast=()=>{};
      window.api=async (k,p)=>{fixture.calls.push(k);
        if(k==="canvas_courses")return[{id:"70",name:"Synthetic Course"}];
        if(k==="canvas_assignments")return[{id:"71",name:"Demo",points_possible:10}];
        if(k==="canvas_submissions")return[{user_id:"72",name:"Synthetic A"},{user_id:"73",name:"Synthetic A"}];
        if(k==="canvas_local_rows")return[{student:"Local A",code:"Demo",grade:4,comment:"Synthetic local feedback"}];
        if(k==="canvas_preview")return{ticket:"one",assignment:"71",assignment_name:"Demo",user:p.user,name:"Synthetic A",old:3,new:p.points,max:10,comment:p.comment};
        if(k==="canvas_apply"){if(!p.confirmed||p.ticket!=="one"||p.user!=="73")throw Error("wrong recipient");fixture.writes++;return{confirmed:true};}
        if(k==="course_assist_pack_export_preview"){fixture.lastExport=p;return{digest:"export",pack:{format:"evalvium-discipline",title:p.title,units:p.units.map(u=>({template:{title:u.title},materials:[]}))}};}
        if(k==="course_assist_pack_inspect"){return{digest:"inspected",pack:p.pack};}
        if(k==="course_assist_pack_import"){if(p.scope!=="s1"||p.digest!=="inspected"||!p.confirmed)throw Error("bad course pack confirmation");if(p.pack.units&&p.targets.join(",")!=="s2,s1")throw Error("wrong mapping");fixture.params.push(k);return{added:2};}
        if(k==="version_history_list")return{list:[{id:"snap1",reason:"manual",grades:1,groups:1,students:1}]};
        if(k==="version_history_read")return{rows:[{group:"Test G",student:"<Synthetic>",code:"Demo",grade:5,comment:"Test"}],grades:1,digest:"safe"};
        if(k==="version_history_export"){if(!p.confirmed||p.digest!=="safe")throw Error("bad export");fixture.exported=true;return{path:"new.csv"};}
        if(k==="course_assist_state")return{rule_presets:[]};throw Error("Unknown mock method "+k);
      };
    });
    for(const x of ["canvas-sync.js","course-pack.js","journal-versions.js"])await page.addScriptTag({path:path.resolve(__dirname,"../ui",x)});
    await page.evaluate(()=>CanvasSync.add(document.querySelector("#entry")));await page.getByText("Canvas: submissions and grades…").click();
    await page.locator("[data-site]").fill("https://canvas.example.test");await page.locator("[data-token]").fill("fake-local");await page.locator("[data-connect]").click();
    await page.locator("[data-course]").selectOption("70");await page.locator("[data-assignment]").selectOption("71");await page.locator("[data-user]").selectOption("73");
    assert.equal(await page.locator("[data-user] option").count(),3);await page.locator("[data-group]").fill("Test G");await page.locator("[data-journal]").click();await page.locator("[data-local]").selectOption("0");
    assert.equal(await page.locator("[data-points]").inputValue(),"4");await page.locator("[data-preview]").click();
    await page.waitForFunction(()=>document.querySelector('[data-status]').textContent.includes("Cancelled"));
    assert.equal(await page.evaluate(()=>fixture.writes),0);
    assert.ok((await page.evaluate(()=>fixture.approved.at(-1))).includes("Synthetic A (#73)"));assert.ok((await page.evaluate(()=>fixture.approved.at(-1))).includes("Synthetic local feedback"));
    await page.evaluate(()=>fixture.allow=true);await page.locator("[data-preview]").click();await page.waitForFunction(()=>fixture.writes===1);
    await page.locator("[data-done]").click();assert.equal(await page.locator("[data-token]").count(),0);
    await page.evaluate(()=>{fixture.allow=false;CoursePack.open(()=>"s1",[]);});
    const p={format:"evalvium-course",version:1,template:{title:"Demo",prompt:"Synthetic <course>",tags:[],rubric:null},materials:[],rules:{}};
    await page.locator("[data-file]").setInputFiles({name:"demo.evalcourse.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(p))});
    await page.waitForFunction(()=>document.querySelector('[data-import]').disabled===false);
    assert.ok((await page.locator('[data-preview]').innerText()).includes("Synthetic <course>"));assert.equal(await page.locator('[data-preview] course').count(),0);
    await page.locator("[data-import]").click();assert.deepEqual(await page.evaluate(()=>fixture.params),[]);await page.evaluate(()=>fixture.allow=true);await page.locator("[data-import]").click();
    await page.waitForFunction(()=>fixture.params.length===1);const pack={format:"evalvium-discipline",version:1,title:"Two units",units:[p,{...p,template:{...p.template,title:"Other unit"}}]};
    await page.locator("[data-file]").setInputFiles({name:"two.evalcourse.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(pack))});
    await page.waitForFunction(()=>document.querySelectorAll("[data-target]").length===2);await page.locator("[data-target]").nth(0).selectOption("s2");await page.locator("[data-target]").nth(1).selectOption("s2");
    await page.locator("[data-import]").click();assert.match(await page.locator("[data-status]").innerText(),/distinct/);assert.equal(await page.evaluate(()=>fixture.params.length),1);
    await page.locator("[data-target]").nth(1).selectOption("s1");await page.locator("[data-import]").click();await page.waitForFunction(()=>fixture.params.length===2);
    await page.getByText("Include other assignments from this discipline").click();await page.locator("[data-title]").fill("Teaching pack");await page.locator("[data-unit]").check();await page.locator("[data-generate]").click();
    await page.waitForFunction(()=>fixture.lastExport?.units.length===2);assert.deepEqual(await page.evaluate(()=>fixture.lastExport.units.map(v=>v.scope)),["s1","s2"]);assert.equal(await page.locator("[data-save]").isEnabled(),true);
    await page.locator("[data-done]").click();await page.evaluate(()=>{fixture.allow=false;return JournalVersions.open();});
    await page.getByText("Open read-only").click();await page.waitForFunction(()=>document.querySelector('[data-rows]')?.textContent.includes("<Synthetic>"));assert.equal(await page.locator("[data-rows] synthetic").count(),0);
    await page.getByText("Save a CSV copy…").click();assert.ok(!await page.evaluate(()=>fixture.exported));await page.evaluate(()=>fixture.allow=true);
    await page.getByText("Save a CSV copy…").click();await page.waitForFunction(()=>fixture.exported);assert.equal(await page.evaluate(()=>fixture.calls.includes("version_history_restore")),false);
    assert.deepEqual(errors,[]);console.log("PASS: Canvas recipient IDs and confirmed grades, course pack preview, single and multi-unit mapping, invalid duplicate targets, multi-unit export, read-only snapshot and confirm-before-CSV.");
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
