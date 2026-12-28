"use strict";
// Независимый регрессионный тест двух реальных devserver: старый профиль → Evalvium.
// Запускается только на вымышленных временных профилях, без внешнего трафика.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const OLD=process.env.PV_BASELINE_SERVER,NEW=process.env.PV_REDESIGN_SERVER;
const OLD_UI=path.resolve(process.env.PV_BASELINE_UI||"../pv266-root/ui"),NEW_UI=path.resolve("ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-upgrade-"));
const group="Synthetic QA group",student="Student QA",subject="QA subject",semester="QA semester",code="QA 1";
const password="Synthetic profile pass 2027!";
const font="QA Local Font",customStyle={id:"qa-style",name:"QA style",base:"notebook",opts:{radius:19,border:2,btn:"pill",pattern:"dots",caps:false,blur:17}};
const customTheme={id:"qa-palette",name:"QA palette",dark:false,c:{paper:"#f1efe9",ink:"#222733",cover:"#17375e",accent:"#4550ac",pen:"#b5453d"}};
const keys=["onboarded","ui_language","theme","look_style","font_ui","font_head","font_size","custom_themes","custom_styles","custom_fonts","animations","sound","sound_volume","ui","teacher","privacy","journal_opts","updates"];
const canonical=st=>Object.fromEntries(keys.map(k=>[k,st[k]??null]));
const parts={settings:true,curriculum:true,session:true,journal:true,results:true,looks:true,files:true,keys:false,encrypt:false,chat_history:false};
async function server(data,old=false){
 const restore=process.env.PV_UI_DIR;process.env.PV_UI_DIR=old?OLD_UI:NEW_UI;
 try{return await pool.server(data,old?OLD:NEW)}finally{if(restore===undefined)delete process.env.PV_UI_DIR;else process.env.PV_UI_DIR=restore}
}
async function seed(api,appearance){
 const file=path.join(tmp,"qa-input.txt");fs.writeFileSync(file,"Synthetic submission. The answer to the practice task is correct.");
 const fixture=path.join(tmp,"roster.csv");fs.writeFileSync(fixture,`Full name,Group,Student ID\n${student},${group},000001\n`);
 const f=await api("font_save",{file:"qa-font.woff",b64:fs.readFileSync(path.join(OLD_UI,"fonts","Inter-Regular.woff")).toString("base64")});
 const settings={onboarded:true,ui_language:"en",animations:false,sound:false,sound_volume:42,updates:{mode:"manual",skip:"qa-skip"},
  custom_themes:[customTheme],custom_styles:[customStyle],custom_fonts:[{id:font,file:f.file,kind:"sans"}],font_ui:font,font_head:font,font_size:17.5,
  ui:{glass_percent:23},privacy:{anonymize:true},teacher:{name:"QA Teacher"},...appearance};
 await api("set_settings",{settings});
 const plan=await api("journal_workbench_roster_preview",{path:fixture,group});await api("journal_workbench_roster_apply",{path:fixture,group,revision:plan.revision,rows:plan.rows});
 await api("journal_semester_periods",{periods:[{name:semester,start:"2026-01-01",end:"2026-06-30",groups:[group]}]});
 await api("journal_topic",{group,code,topic:{kind:"work",subject,semester,issued:"2026-01-05"}});
 await api("journal_set",{group,student,code,grade:4.25,comment:"Synthetic grade comment"});
 await api("journal_lesson",{group,date:"2026-01-05",note:"QA attendance"});
 await api("journal_marks",{group,marks:[{student,date:"2026-01-05",mark:"н"}]});
 const state=await api("add_paths",{kind:"works",paths:[file],group,semester,free_check:true});assert.equal(state.added_ids.length,1);
 await api("journal_workbench_archive_save",{group,semester});await api("journal_workbench_template_save",{group,semester,subject,name:"QA saved template"});
 const out=await snapshot(api);assert.equal(out.attendance,"н");return out;
}
async function snapshot(api){
 const s=await api("state"),g=(await api("journal",{f_semester:semester})).groups.find(g=>g.name===group),w=g.students.find(s=>s.name===student);
 const list=await api("journal_workbench_list"),books=(await api("journal_workbench_books",{group})).books;
 const saved=await api("journal_workbench_archive_open",{id:list.archives.find(x=>x.group===group&&x.semester===semester).id});
 const custom=s.settings.custom_fonts.find(f=>f.id===font);
 return {
  settings:canonical(s.settings),books,grade:w.cells[code].grade,comment:w.cells[code].comment,attendance:w.att["2026-01-05"],
  templates:list.templates,archives:list.archives,archive:saved,
  works:s.works.map(w=>({name:w.name,group:w.group,semester:w.semester,student:w.student,free_check:w.free_check,status:w.outcome.status})),
  font:(await api("font_b64",{file:custom.file})).b64
 };
}
async function ui(browser,base,viewport={width:1360,height:850},colorScheme="light"){
 const context=await browser.newContext({viewport,colorScheme,reducedMotion:"reduce"}),page=await context.newPage(),errors=[];
 page.setDefaultTimeout(15000);page.on("pageerror",err=>errors.push(String(err)));
 await page.route("**/*",route=>{const url=route.request().url();return new URL(url).origin===base||url.startsWith("blob:")||url.startsWith("data:")?route.continue():route.abort();});
 await page.goto(base);await page.locator("#view .page-title").first().waitFor();
 return {page,context,errors};
}
async function matrix(page,pairs){
 return page.evaluate(async list=>{
   const catalog={styles:STYLES.map(s=>s.id),themes:THEMES.map(t=>t.id),fonts:FONTS.map(f=>f.id)};
   const combos=list||catalog.styles.flatMap(s=>[...catalog.themes,"auto","qa-palette"].map(t=>[s,t]));
   const vars=["--paper","--paper-2","--ink","--ink-2","--cover","--cover-ink","--ribbon","--uv","--pen","--grid","--r-m","--font-ui","--font-head","--fs"];
   const data={};
   for(const [s,t] of combos){
     applyTheme(t,s);
     const root=document.documentElement,app=document.querySelector("#app"),cs=getComputedStyle(app);
     data[s+"/"+t]=[root.dataset.theme,root.dataset.skin,root.hasAttribute("data-dark"),root.dataset.cstyle||"",...vars.map(k=>cs.getPropertyValue(k).trim())];
   }
   applyTheme(settings().theme,settings().look_style);
   return {catalog,combos,data};
 },pairs);
}
const retired=new Set(["orbit","terminal"]);
async function retiredProfileUpgrades(browser) {
 for(const oldId of retired){
  const dir=path.join(tmp,"retired-"+oldId),old=await server(dir,true);
  const oldStyle={...customStyle,base:oldId};
  const before=await seed(old.api,{look_style:oldId,theme:customTheme.id,custom_styles:[oldStyle]});
  assert.equal(before.settings.look_style,oldId);assert.deepEqual(before.settings.custom_styles,[oldStyle]);
  const pack=path.join(tmp,oldId+".proverka");await old.api("export_all",{path:pack,parts});await old.stop();
  const expected={...before,settings:{...before.settings,look_style:"precision",custom_styles:[{...oldStyle,base:"precision"}]}};
  const next=await server(dir);
  assert.deepEqual(await snapshot(next.api),expected,"profile migration changes only the retired skin IDs");
  const modern=await ui(browser,next.base);
  await assertFont(modern.page);assert.equal(await modern.page.locator("#app").getAttribute("data-style"),"precision");
  assert.equal(await modern.page.locator("html").getAttribute("data-theme"),customTheme.id);
  await modern.page.locator("#lookBtn").click();assert.equal(await modern.page.locator("[data-st=orbit],[data-st=terminal]").count(),0);
  await modern.page.locator('[data-st="'+customStyle.id+'"]').click();await modern.page.waitForFunction(()=>settings().look_style==="qa-style");
  assert.equal(await modern.page.locator("html").getAttribute("data-cstyle"),customStyle.id);
  assert.equal(await modern.page.locator("#app").getAttribute("data-style"),"precision");
  assert.deepEqual(modern.errors,[]);await modern.context.close();await next.stop();
  const imported=await server(path.join(tmp,"import-retired-"+oldId));await imported.api("import_all",{path:pack,parts});
  assert.deepEqual(await snapshot(imported.api),expected,"old portable profile changes only the retired skin IDs");
  await imported.stop();
 }
 console.log("OK: old Orbit and Terminal profiles and portable backups migrate to Precision, including custom bases, while all unrelated settings, fonts and academic records match.");
}
async function assertFont(page){
 await page.waitForFunction(()=>getComputedStyle(document.documentElement).getPropertyValue("--font-ui").includes("QA Local Font"));
 await page.evaluate(()=>document.fonts.ready);
 await page.waitForFunction(()=>[...document.fonts].some(f=>f.family.includes("QA Local Font")&&f.status==="loaded"));
}
const channels=rgb=>rgb.match(/[\d.]+/g).slice(0,3).map(Number);
function ratio(a,b){const normalize=c=>c.startsWith("#")?[1,3,5].map(i=>parseInt(c.slice(i,i+2),16)):channels(c);const lum=c=>normalize(c).map(n=>n/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4).reduce((sum,v,i)=>sum+v*[.2126,.7152,.0722][i],0);const x=lum(a),y=lum(b);return(Math.max(x,y)+.05)/(Math.min(x,y)+.05)}
async function journalUi(page,api){
 // Это реальный пользовательский маршрут ручной оценки, проверки архива и посещаемости.
 await page.locator('[data-view="journal"]').focus();await page.keyboard.press("Enter");
 await page.locator("#jBody .jt").first().waitFor();
 assert.equal(await page.locator('[data-view="journal"]').getAttribute("aria-current"),"page");
 const table=page.locator("#jBody .jt:not(.att)").first();
 await table.locator('td.cell[data-s="'+student+'"][data-c="'+code+'"]').click();
 await page.locator("#jcAny").fill("3.75");await page.locator("#jcCom").fill("QA changed in Precision");
 const saved=page.waitForResponse(r=>r.url().endsWith("/api/journal_set")&&r.ok());
 await page.locator("#jcSave").click();await saved;await page.waitForFunction(()=>!document.querySelector("#drawer")?.classList.contains("on"));
 const actual=(await api("journal",{f_semester:semester})).groups.find(g=>g.name===group).students[0];
 assert.equal(actual.cells[code].grade,3.75);assert.equal(actual.cells[code].comment,"QA changed in Precision");
 await page.locator("#jwTools").click();await page.locator("#jwUndo").click();
 await page.locator("#jwTools").waitFor();await page.waitForFunction(()=>!document.querySelector("#drawer")?.classList.contains("on"));
 assert.equal((await snapshot(api)).grade,4.25);
 await page.locator('#jMode [data-m="att"]').click();const cell=page.locator(".jt.att td.acell").first();assert.equal((await cell.innerText()).trim(),"A");
 const marked=page.waitForResponse(r=>r.url().endsWith("/api/journal_marks")&&r.ok());await cell.click();await marked;
 assert.equal((await snapshot(api)).attendance,"у");
 // Restore the exact originating mark through the existing guarded undo.
 await api("journal_workbench_undo");assert.equal((await snapshot(api)).attendance,"н");
 await page.reload();await page.locator("#view .page-title").first().waitFor();
 await page.locator('[data-view="journal"]').click();await page.locator("#jBody .jt").first().waitFor();
 await page.locator("#jwTools").click();await page.locator("[data-archive-open]").first().click();await page.locator("#jwArchivedTable").waitFor();
 assert.match(await page.locator("#jwArchivedTable").innerText(),/4[.,]25/);
 await page.locator(".modal-veil.on [data-close]").last().click();await page.locator("#jwArchivedTable").waitFor({state:"detached"});
 await page.locator("#drawerClose").click();await page.waitForFunction(()=>!document.querySelector("#drawer")?.classList.contains("on"));
}
(async()=>{
 let browser;try{
  assert.ok(OLD&&NEW,"PV_BASELINE_SERVER and PV_REDESIGN_SERVER are required");
  browser=await chromium.launch({executablePath:process.env.CHROMIUM || undefined});
  await retiredProfileUpgrades(browser);
  if(process.env.PV_ONLY_RETIRED_LOOKS==="1")return;
  const data=path.join(tmp,"old-custom"),old=await server(data,true);
  const oldSnapshot=await seed(old.api,{theme:customTheme.id,look_style:customStyle.id});
  const oldView=await ui(browser,old.base);await assertFont(oldView.page);
  const expected=await matrix(oldView.page);assert.ok(expected.catalog.styles.length>=13);assert.ok(expected.catalog.themes.length>=27);
  assert.deepEqual(oldView.errors,[]);await oldView.context.close();
  const pack=path.join(tmp,"legacy.proverka");await old.api("export_all",{path:pack,parts});
  await old.stop();
  const next=await server(data);
  assert.deepEqual(await snapshot(next.api),oldSnapshot,"custom JSON upgrade must preserve all preference fields, marks, grades, archive, IDs, files and imported font bytes");
  const nextView=await ui(browser,next.base);await assertFont(nextView.page);
  assert.match(await nextView.page.title(),/Evalvium/);
  const actual=await matrix(nextView.page,expected.combos);
  for(const id of retired)assert.ok(expected.catalog.styles.includes(id),"baseline must actually contain "+id);
  assert.deepEqual([...actual.catalog.styles].sort(),[...new Set([...expected.catalog.styles.filter(id=>!retired.has(id)),"precision"])].sort());
  assert.ok(expected.catalog.themes.every(x=>actual.catalog.themes.includes(x)));
  assert.ok(expected.catalog.fonts.every(x=>actual.catalog.fonts.includes(x)));
  assert.ok(actual.catalog.styles.includes("precision"));
  const themes=[...new Set(expected.combos.map(pair=>pair[1]))];
  const precision=await matrix(nextView.page,themes.map(t=>["precision",t]));
  for(const [skin,theme] of expected.combos){
   const key=skin+"/"+theme;
   assert.deepEqual(actual.data[key],retired.has(skin)?precision.data["precision/"+theme]:expected.data[key],key+": only the two retired skins may change");
  }
  for(const mode of ["checking","journal","full"]){
    await nextView.page.locator("#setBtn").click();await nextView.page.locator("#sMode").selectOption(mode);
    const changed=nextView.page.waitForResponse(r=>r.url().endsWith("/api/set_app_mode")&&r.ok());
    await nextView.page.locator("#sModeApply").click();await changed;
    await nextView.page.waitForFunction(m=>document.body.dataset.appMode===m,mode);
    await assertFont(nextView.page);
    const st=await next.api("state");assert.deepEqual(canonical(st.settings),oldSnapshot.settings);
    assert.equal(await nextView.page.locator("html").getAttribute("data-cstyle"),customStyle.id);
  }
  assert.deepEqual(await snapshot(next.api),oldSnapshot,"edition switch preserves private journal records");
  console.log("Legacy JSON: exact synthetic profile, all "+expected.catalog.styles.length+" styles × "+(expected.catalog.themes.length+2)+" themes (including auto and custom), custom font retained.");
  console.log("Actual full → checking → journal → full switch retains custom style and font.");
  await nextView.context.close();await next.stop();
  // Imported old portable profile must not assume new style, nor drop the custom font or IDs.
  const imported=await server(path.join(tmp,"imported"));await imported.api("import_all",{path:pack,parts});
  const importedState=await snapshot(imported.api);
  assert.deepEqual(importedState,oldSnapshot,"legacy portable transfer into new app must restore preferences and educational records");
  // Legacy looks-only archives could omit look_style: don't retain the destination's Precision.
  const sourceLooks=await server(path.join(tmp,"old-looks"),true);
  const oldFont=await sourceLooks.api("font_save",{file:"qa-legacy-font.woff",b64:fs.readFileSync(path.join(OLD_UI,"fonts","Inter-Regular.woff")).toString("base64")});
  await sourceLooks.api("set_settings",{settings:{onboarded:true,theme:"paper",font_ui:font,font_head:font,font_size:17.5,custom_fonts:[{id:font,file:oldFont.file,kind:"sans"}],updates:{mode:"manual"}}});
  assert.ok(!(await sourceLooks.api("state")).settings.look_style);
  const lookPack=path.join(tmp,"old-looks.proverka"),lookParts={settings:false,curriculum:false,session:false,journal:false,results:false,looks:true,files:false,keys:false,encrypt:false,chat_history:false};
  await sourceLooks.api("export_all",{path:lookPack,parts:lookParts});await sourceLooks.stop();
  await imported.api("set_settings",{settings:{theme:"precision-dark",look_style:"precision",font_size:18}});
  await imported.api("import_all",{path:lookPack,parts:lookParts});
  const restoredLook=(await imported.api("state")).settings;
  assert.equal(restoredLook.look_style,"notebook");assert.equal(restoredLook.theme,"paper");assert.equal(restoredLook.font_size,17.5);
  assert.equal(restoredLook.font_ui,font);assert.equal((await imported.api("font_b64",{file:restoredLook.custom_fonts[0].file})).b64,oldSnapshot.font);
  assert.equal((await imported.api("journal")).groups.find(g=>g.name===group).students[0].cells[code].grade,4.25);
  console.log("Legacy looks-only archive without look_style: Notebook/Paper and imported font restored, existing grades untouched.");
  await imported.stop();
  for(const [kind,appearance] of [["sqlite",{theme:"midnight",look_style:"glass"}],["encrypted",{theme:"sakura",look_style:"liquid"}]]){
    const data=path.join(tmp,kind),old=await server(data,true);let expected=await seed(old.api,appearance);
    if(kind==="sqlite")assert.equal((await old.api("journal_storage_switch",{target:"sqlite",confirmed:true})).backend,"sqlite");
    else await old.api("vault_enable",{password});
    expected=await snapshot(old.api);await old.stop();
    const upgraded=await server(data);
    if(kind==="encrypted"){
      const locked=await upgraded.api("state");assert.ok(locked.vault_locked);
      assert.ok(!JSON.stringify(locked).includes("Synthetic grade comment"));
      await upgraded.api("vault_unlock",{password});
    }else assert.equal((await upgraded.api("journal_storage_status")).backend,"sqlite");
    assert.deepEqual(await snapshot(upgraded.api),expected,kind+" data and look remain unchanged after upgrade");
    if(kind==="encrypted")assert.ok(!fs.readFileSync(path.join(data,"journal.json")).includes(Buffer.from(student)));
    await upgraded.stop();console.log(kind+": upgrade/lock/unlock preserves all legacy journal+appearance fields.");
  }
  // Old profiles may omit look_style: the legacy fallback is Notebook, not Precision.
  const partial=path.join(tmp,"legacy-minimal"),o=await server(partial,true);
  await o.api("set_settings",{settings:{onboarded:true,ui_language:"en",font_size:18,updates:{mode:"manual"}}});
  await o.stop();const conf=path.join(partial,"settings.json");
  const p=JSON.parse(fs.readFileSync(conf,"utf8"));delete p.look_style;delete p.theme;fs.writeFileSync(conf,JSON.stringify(p));
  const upgraded=await server(partial),u=await ui(browser,upgraded.base);
  assert.equal(await u.page.locator("#app").getAttribute("data-style"),"notebook");assert.equal(await u.page.locator("html").getAttribute("data-theme"),"paper");
  assert.equal((await upgraded.api("state")).settings.font_size,18);assert.deepEqual(u.errors,[]);await u.context.close();await upgraded.stop();
  console.log("Legacy partial JSON: default Notebook/Paper and font size untouched.");
  const fresh=await server(path.join(tmp,"fresh"));await fresh.api("set_settings",{settings:{onboarded:true,ui_language:"en",updates:{mode:"manual"}}});
  const defaultUI=await ui(browser,fresh.base);assert.equal(await defaultUI.page.locator("#app").getAttribute("data-style"),"precision");
  assert.equal(await defaultUI.page.locator("html").getAttribute("data-theme"),"precision-light");await defaultUI.page.emulateMedia({colorScheme:"dark"});await defaultUI.page.waitForFunction(()=>document.documentElement.dataset.theme==="precision-dark");
  await defaultUI.context.close();await fresh.stop();console.log("New profile alone defaults to Precision.");
  // Separate synthetic upgraded profile for actual grading under Precision (no model is invoked).
  const qa=await server(data);await qa.api("set_settings",{settings:{look_style:"precision",theme:"precision-light",font_size:18}});
  const v=await ui(browser,qa.base,{width:1040,height:680});await assertFont(v.page);await journalUi(v.page,qa.api);
  assert.deepEqual(v.errors,[]);
  for(const theme of ["precision-light","precision-dark"]){
    await v.page.evaluate(theme=>applyTheme(theme,"precision"),theme);
    await v.page.locator('[data-view="journal"]').click();await v.page.locator("#jBody .jt").first().waitFor();
    const measurements=await v.page.evaluate(()=>{
      const view=document.querySelector("#view"),heading=view.querySelector(".page-title"),btn=view.querySelector(".head-actions .btn.primary")||document.querySelector("#setBtn");
      const css=el=>{const cs=getComputedStyle(el);return [cs.color,cs.backgroundColor]};
      const ink=getComputedStyle(heading).color,bg=getComputedStyle(view).backgroundColor;
      const root=getComputedStyle(document.documentElement),tokens={};for(const k of ["--paper-2","--ink","--pc-muted","--pc-primary","--pc-on-primary","--pc-focus","--pc-control-line"])tokens[k]=root.getPropertyValue(k).trim();
      return {ink,bg,tokens,button:css(btn),scroll:view.scrollWidth,width:view.clientWidth,bodyScroll:document.documentElement.scrollWidth,window:innerWidth};
    });
    assert.ok(measurements.scroll<=measurements.width+2,JSON.stringify(measurements));assert.ok(measurements.bodyScroll<=measurements.window+2);
    console.log("Precision "+theme+" "+JSON.stringify(measurements));
    if(measurements.bg!=="rgba(0, 0, 0, 0)")assert.ok(ratio(measurements.ink,measurements.bg)>=4.5);
    const colors=measurements.tokens;
    for(const [a,b,min] of [["--ink","--paper-2",4.5],["--pc-muted","--paper-2",4.5],["--pc-primary","--pc-on-primary",4.5],["--pc-focus","--paper-2",3],["--pc-control-line","--paper-2",3]]){
      const value=ratio(colors[a],colors[b]);assert.ok(value>=min,`${theme}: ${a} vs ${b} contrast ${value.toFixed(2)}`);
    }
    if(process.env.PV_EVIDENCE_DIR){fs.mkdirSync(process.env.PV_EVIDENCE_DIR,{recursive:true});await v.page.screenshot({path:path.join(process.env.PV_EVIDENCE_DIR,theme+"-journal.png")});}
  }
  await v.context.close();await qa.stop();console.log("OK: old→new exact settings, all legacy palettes, portable transfer, SQLite and encrypted upgrade; actual edit/undo, attendance and archive in Precision.");
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true})}
})().catch(err=>{console.error(err);process.exitCode=1;});
