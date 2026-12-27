"use strict";
// Реальное ядро + Chromium, полностью вымышленные ФИО, группы, оценки и номера.
const assert=require("node:assert/strict"),fs=require("node:fs"),path=require("node:path"),os=require("node:os");
const {execFileSync}=require("node:child_process"), {chromium}=require("playwright"),servers=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-jw-")),data=path.join(tmp,"profile"),group="QA Group",student="Student Alpha",second="Student Beta",subject="QA Subject",semester="QA semester 1";
 const csv=path.join(tmp,"roster.csv"),excel=path.join(tmp,"roster.xlsx");let browser;
 try{
  const {base,api,stop}=await servers.server(data);
  await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},sound:false,animations:false}});
  const content="ФИО;Группа;Номер зачётки\n"+student+";"+group+";00123\n"+second+";"+group+";00007\n";
  fs.writeFileSync(csv,content);
  const scope={group,semester,subject};
  const get=async c=>(await c("journal",{f_semester:semester,f_subject:subject})).groups.find(g=>g.name===group);
  const book=async(c,group="QA Group")=>(await c("journal_workbench_books",{group})).books;
  const set=(grade,comment="QA COMMENT")=>api("journal_set",{group,student,code:"ПР 1",grade,comment});
  const plan=()=>api("journal_workbench_roster_preview",{path:csv,group});
  const apply=p=>api("journal_workbench_roster_apply",{path:csv,group,revision:p.revision,rows:p.rows});
  const stale=await plan();fs.appendFileSync(csv,"Other Person;Other group;99\n");await assert.rejects(apply(stale),/JW_STALE/);fs.writeFileSync(csv,content);
  assert.equal((await api("journal")).groups.length,0);
  browser=await chromium.launch();const page=await browser.newPage({viewport:{width:1300,height:900},reducedMotion:"reduce"}),errors=[];
  page.on("pageerror",e=>errors.push(String(e)));page.setDefaultTimeout(9000);
  await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
  await page.goto(base);await page.locator('[data-view="journal"]').first().click();await page.locator("#jNewGroup").waitFor();
  page.once("dialog",d=>d.accept(csv));await page.locator("#jwImportRoster").click();await page.locator("#jwRosterRows tr").first().waitFor();
  assert.match(await page.locator(".modal-veil.on").innerText(),/Сверка списка студентов/);
  assert.deepEqual(await page.locator('[data-jw-f="book"]').evaluateAll(xs=>xs.map(x=>x.value)),["00123","00007"]);
  await page.locator("#jwRosterApply").click();await page.locator("#jwQuery").waitFor();
  assert.deepEqual(await book(api),{[student]:"00123",[second]:"00007"});
  assert.deepEqual((await get(api)).roster,[student,second]);
  // Reject duplicate name with a different student ID, leaving the previously imported roster intact.
  fs.writeFileSync(csv,"Full name,Group,Student ID\n"+student+","+group+",99999\n");
  const duplicate=await plan();assert.equal(duplicate.rows[0].status,"conflict");await assert.rejects(apply(duplicate),/JW_CONFLICT/);
  assert.equal((await book(api))[student],"00123");
  // A real XLSX, including leading zeroes stored as text. Multiple sheets and named headers.
  execFileSync(process.env.PV_PYTHON||(process.platform==="win32"?"python":"python3"),["-c",`
import zipfile,sys
with zipfile.ZipFile(sys.argv[1],'w') as z:
 z.writestr('[Content_Types].xml','<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>')
 z.writestr('_rels/.rels','<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="root" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>')
 z.writestr('xl/workbook.xml','<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Roster" sheetId="1" r:id="rId1"/></sheets></workbook>')
 z.writestr('xl/_rels/workbook.xml.rels','<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>')
 z.writestr('xl/styles.xml','<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="000000"/></numFmts><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="164"/></cellXfs></styleSheet>')
 rows=[["Full name","Group","Student ID"],["New Student","Other group","000001"],["Padded Student","Other group","2"]]
 xml='<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
 for i,row in enumerate(rows,1):
  xml+=f'<row r="{i}">'+''.join(f'<c r="{chr(65+j)}{i}" s="1"><v>{v}</v></c>' if i==3 and j==2 else f'<c r="{chr(65+j)}{i}" t="inlineStr"><is><t>{v}</t></is></c>' for j,v in enumerate(row))+'</row>'
 z.writestr('xl/worksheets/sheet1.xml',xml+'</sheetData></worksheet>')
`,excel]);
  const ep=await api("journal_workbench_roster_preview",{path:excel,group:""});assert.equal(ep.rows[0].book,"000001");assert.equal(ep.rows[1].book,"000002");await api("journal_workbench_roster_apply",{path:excel,group:"",revision:ep.revision,rows:ep.rows});
  assert.equal((await book(api,"Other group"))["New Student"],"000001");
  await api("journal_topic",{group,code:"ПР 1",topic:{kind:"work",subject,semester,issued:"2026-01-05"}});
  await api("journal_topic",{group,code:"Other semester task",topic:{kind:"work",subject,semester:"QA semester 2",issued:"2026-10-05"}});
  await set(4);
  const future={group,student,code:"Other semester task",grade:2,comment:"OUT_OF_SCOPE"};
  await api("journal_set",future);
  await api("journal_set",{group,student:second,code:"ПР 1",grade:5,comment:"other comment"});
  await api("journal_workbench_archive_save",scope);const list=await api("journal_workbench_list"),id=list.archives[0].id;
  const saved=await api("journal_workbench_archive_open",{id});assert.equal(saved.topics.length,1);assert.equal(saved.students.find(s=>s.name===student).cells["ПР 1"].grade,4);
  assert.ok(!JSON.stringify(saved).includes("OUT_OF_SCOPE"));assert.ok(!JSON.stringify(saved).includes("00123"));
  // Core preview and apply are scoped and revision-guarded; never rewrite matching columns.
  const input={...scope,template:"typical_practical",lang:"ru"};
  const tp=await api("journal_workbench_template_preview",input);assert.equal(tp.rows.filter(r=>r.exists).length,1);
  await api("journal_workbench_template_apply",{...input,revision:tp.revision});assert.equal((await get(api)).students.find(s=>s.name===student).cells["ПР 1"].grade,4);
  const newPreview=await api("journal_workbench_template_preview",input);assert.ok(newPreview.rows.every(r=>r.exists));
  const custom=await api("journal_workbench_template_save",{...scope,name:"QA saved"});
  const destination={...scope,semester:"QA semester 3",template:custom.id};
  const template=await api("journal_workbench_template_preview",destination);await api("journal_workbench_template_apply",{...destination,revision:template.revision});
  let cur=await get(api);assert.equal(cur.topics.length,tp.rows.length);
  assert.equal((await api("journal",{f_semester:destination.semester})).groups.find(g=>g.name===group).topics.length,tp.rows.length);
  // One-step undo and redo of ordinary grade edits do not change another semester.
  await set(3);assert.equal((await api("journal_workbench_history")).undo,true);
  await api("journal_workbench_undo");assert.equal((await get(api)).students.find(s=>s.name===student).cells["ПР 1"].grade,4);
  assert.equal((await api("journal_workbench_history")).redo,true);
  await api("journal_workbench_redo");assert.equal((await get(api)).students.find(s=>s.name===student).cells["ПР 1"].grade,3);
  assert.equal((await api("journal_workbench_history")).undo,true);
  await api("journal_workbench_undo");await api("journal_set",future);
  assert.equal((await api("journal_workbench_history")).redo,false);
  // Show view search, filter and archive using the actual English controls.
  await page.evaluate(async({group,semester,subject})=>{S.state=await api("state");S.jGroup=group;S.jFilter={semester,subject};PVI18n.setLanguage("en");go("journal");},scope);
  await page.locator("#jwSearchBy").waitFor();await page.selectOption("#jwSearchBy","comment");await page.fill("#jwQuery","QA COMMENT");
  assert.equal(await page.locator(".journal-wrap table tbody tr:visible").count(),1);
  await page.selectOption("#jwSearchBy","grade");await page.fill("#jwQuery","5");assert.equal(await page.locator(".journal-wrap table tbody tr:visible").count(),1);
  await page.fill("#jwQuery","");await page.selectOption("#jwFilter","excellent");assert.equal(await page.locator(".journal-wrap table tbody tr:visible").count(),1);
  await page.click("#jwTools");await page.locator("[data-archive-open]").first().click();assert.match(await page.locator(".modal-veil.on").innerText(),/Archived semester gradebook/);
  await page.locator("#jwCompare").click();await page.locator(".ask-veil.on [data-a='1']").click();await page.waitForFunction(()=>document.querySelector("#jwArchivedTable")?.textContent.includes("Current average"));
  assert.deepEqual(errors,[]);await browser.close();browser=null;
  // Exact JSON → SQLite → JSON, restart and normal portable transfer retain IDs and snapshots.
  assert.equal((await api("journal_storage_switch",{target:"sqlite",confirmed:true})).backend,"sqlite");
  assert.equal((await book(api))[student],"00123");
  assert.equal((await api("journal_workbench_archive_open",{id})).students.find(s=>s.name===student).cells["ПР 1"].grade,4);
  assert.equal((await api("journal_storage_switch",{target:"json",confirmed:true})).backend,"json");
  const pack=path.join(tmp,"journal.proverka"),parts={settings:false,curriculum:false,session:false,journal:true,results:false,looks:false,files:false};
  await api("export_all",{path:pack,parts});const imported=await servers.server(path.join(tmp,"copy"));
  await imported.api("import_all",{path:pack,parts});assert.equal((await book(imported.api))[student],"00123");
  assert.deepEqual(await imported.api("journal_workbench_archive_open",{id}),saved);
  await stop();const reopened=await servers.server(data);assert.equal((await book(reopened.api))[student],"00123");
  assert.ok((await reopened.api("journal_workbench_list")).templates.some(t=>t.id===custom.id));
  console.log("OK: actual RU CSV roster import / EN search and archive compare; real XLSX student IDs, conflicts and stale revision, non-destructive templates, grade undo/redo, SQLite roundtrip, transfer and restart.");
 }finally{if(browser)await browser.close();await servers.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
