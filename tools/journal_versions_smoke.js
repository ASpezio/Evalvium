"use strict";
// Real backend + app entry point; all data and paths are synthetic.
const A=require("node:assert/strict"),fs=require("node:fs"),os=require("node:os"),path=require("node:path"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
(async()=>{
 const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-versions-"));let browser;
 try{
  const profile=path.join(tmp,"profile"),s=await pool.server(profile);
  await s.api("set_settings",{settings:{onboarded:true,ui_language:"en",updates:{mode:"manual"},sound:false}});
  await s.api("journal_roster",{group:"Synthetic G",names:["Test Student"]});
  await s.api("journal_workbench_books_set",{group:"Synthetic G",student:"Test Student",book:"000123",before:"",confirmed:true});
  const grade=n=>s.api("journal_set",{group:"Synthetic G",student:"Test Student",code:"A1",grade:n});
  await grade(3);
  const mapped=await s.api("journal_teacher_export",{action:"preview",mode:"map",format:"xlsx",group:"Synthetic G",columns:[{key:"record_book",header:"Student ID"}],empty:true});
  A.equal(mapped.table.rows[0][0],"000123");
  const anonymous=await s.api("journal_teacher_export",{action:"preview",mode:"brief",format:"pdf",group:"Synthetic G"});
  A.ok(!JSON.stringify(anonymous).includes("000123"));
  const old=await s.api("version_history_create");
  const file=path.join(tmp,"gradebook.xlsx");await grade(4);
  await s.api("journal_export",{group:"Synthetic G",path:file,format:"xlsx"});
  A.ok(fs.existsSync(file));
  let rows=(await s.api("version_history_list")).list;
  A.ok(rows.some(x=>x.reason==="export"));
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined});
  const page=await browser.newPage({viewport:{width:420,height:720},reducedMotion:"reduce"}),errors=[];
  page.on("pageerror",e=>errors.push(String(e)));
  await page.goto(s.base);await page.locator("#view .page-title").first().waitFor();
  await page.click("#setBtn");await page.click("#bkVersions");
  await page.locator('[data-jv="'+old.id+'"]').waitFor();
  await page.locator('[data-jv="'+old.id+'"]').click();
  await page.locator('.ask-veil [data-a="1"]').click();
  await page.locator("#jBody .jt").waitFor();
  await page.locator("#jvManual").waitFor({state:"detached"});
  const view=await s.api("journal");const student=view.groups.find(g=>g.name==="Synthetic G").students.find(x=>x.name==="Test Student");
  A.equal(student.cells.A1.raw,3);
  await page.click("#setBtn");await page.click("#bkVersions");
  await page.locator(".modal-veil.on #jvManual").click();
  await page.getByText("Snapshot saved.",{exact:true}).waitFor();await page.locator(".modal-veil.on #jvClose").click();
  // Automatic workspace backup before bulk import and report export.
  const paths=["sample1.txt","sample2.txt"].map(name=>{const p=path.join(tmp,name);fs.writeFileSync(p,"Synthetic educational text.");return p;});
  let st=await s.api("add_paths",{kind:"works",paths,free_check:true});
  A.equal(st.works.length,2);
  const backup=await s.api("workspace_backup_list");A.ok(backup.list.length);
  const before=path.join(backup.dir,backup.list[0].name);
  let manifest=await s.api("import_inspect",{path:before});A.ok(manifest.parts.session&&!manifest.parts.journal&&!manifest.parts.keys);
  // Enable password protection after the plaintext package and history exist.
  await s.api("vault_enable",{password:"Synthetic Password 2027!"});
  const raw=fs.readFileSync(before);A.match(raw.subarray(0,4).toString(),/^PVX[12]$/);A.ok(!raw.includes(Buffer.from("sample1.txt")));
  manifest=await s.api("import_inspect",{path:before});A.ok(manifest.parts.session);
  const versionPath=path.join(profile,"backups","journal-versions",old.id);
  A.ok(!fs.readFileSync(versionPath).includes(Buffer.from("Test Student")));
  await s.api("vault_lock");await A.rejects(s.api("version_history_list"));
  await s.api("vault_unlock",{password:"Synthetic Password 2027!"});
  A.ok((await s.api("version_history_list")).list.some(x=>x.id===old.id));
  A.deepEqual(errors,[]);
  console.log("PASS: gradebook history UI, manual restore, pre-export version, bulk submission backup, encrypted migration/unlock and package inspection.");
 }finally{if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
