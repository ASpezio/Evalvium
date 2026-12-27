"use strict";
// Test the *default desktop lookup*, not just an explicit PROVERKA_DATA path.
// This harness starts two real binaries in disposable HOME/XDG directories,
// with their own executable folders, no native keychain, no external traffic.
const assert=require("node:assert/strict"), fs=require("node:fs"), os=require("node:os"), path=require("node:path");
const {spawn}=require("node:child_process"), {once}=require("node:events"), readline=require("node:readline");
const {chromium}=require("playwright");
assert.equal(process.platform,"linux","This real default-path fixture uses an isolated Linux XDG base; macOS/Windows candidate logic is covered by Rust tests");
const OLD=process.env.PV_BASELINE_SERVER, NEW=process.env.PV_REDESIGN_SERVER;
assert.ok(OLD&&NEW,"Set PV_BASELINE_SERVER and PV_REDESIGN_SERVER to the previously built old/new devserver binaries");
const root=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-profile-qa-")), oldUi=path.resolve(process.env.PV_BASELINE_UI||"../pv266-root/ui"), newUi=path.resolve("ui");
const children=[], group="Synthetic grading group", student="Student QA", code="QA assignment", comment="Synthetic retained grade", password="Disposable profile pass 2027!";
const parts={settings:true,curriculum:true,session:true,journal:true,results:true,looks:true,files:true,keys:false,chat_history:false};
function fixture(name){
 const home=path.join(root,name), conf=path.join(home,"config");fs.mkdirSync(conf,{recursive:true});fs.mkdirSync(path.join(home,"Documents"));return {home,conf};
}
function copyExe(file,dir){fs.mkdirSync(dir);const exe=path.join(dir,process.platform==="win32"?"devserver.exe":"devserver");fs.copyFileSync(file,exe);return exe;}
let oldExe,newExe;
async function server(f,legacy=false,explicit=null){
 const env={...process.env,HOME:f.home,USERPROFILE:f.home,XDG_CONFIG_HOME:f.conf,APPDATA:f.conf,XDG_DATA_HOME:path.join(f.home,"data"),DBUS_SESSION_BUS_ADDRESS:"unix:path="+path.join(f.home,"no-keyring")};
 delete env.EVALVIUM_DATA;delete env.PROVERKA_DATA;if(explicit)env.PROVERKA_DATA=explicit;
 const child=spawn(legacy?oldExe:newExe,["serve","0",legacy?oldUi:newUi],{env,stdio:["ignore","ignore","pipe"]});children.push(child);
 const lines=readline.createInterface({input:child.stderr,crlfDelay:Infinity});let base;
 for await(const line of lines){base=/http:\/\/127\.0\.0\.1:\d+/u.exec(line)?.[0];if(base)break;}
 assert.ok(base,"Devserver did not start in the isolated test profile");
 const response=await fetch(base+"/dev-session",{headers:{Origin:base,"X-Proverka-Client":"devserver"}}),token=(await response.json()).token;assert.ok(token);
 return {base,api:async(method,p={})=>{
  const r=await fetch(base+"/api/"+method,{method:"POST",headers:{Origin:base,"X-Proverka-Session":token,"Content-Type":"application/json"},body:JSON.stringify(p)}),j=await r.json();
  if(!r.ok||j.error)throw new Error(`${method}: ${j.error||r.statusText}`);return j;
 },stop:()=>stop(child)};
}
async function stop(c){if(c.exitCode!==null||c.signalCode!==null)return;const done=once(c,"exit");c.kill();await done;}
async function seed(s){
 await s.api("set_settings",{settings:{onboarded:true,ui_language:"en",look_style:"glass",theme:"midnight",font_size:17.5,animations:false,sound:false,updates:{mode:"manual"}}});
 await s.api("journal_roster",{group,names:[student]});await s.api("journal_topic",{group,code,topic:{kind:"work",subject:"Synthetic course",semester:"QA term",issued:"2026-09-10"}});
 await s.api("journal_set",{group,student,code,grade:4.25,comment});
 await s.api("journal_lesson",{group,date:"2026-09-10",note:"Synthetic class"});await s.api("journal_marks",{group,marks:[{student,date:"2026-09-10",mark:"+"}]});
}
async function snapshot(s){const state=await s.api("state"),j=await s.api("journal"),g=j.groups.find(g=>g.name===group),p=g.students.find(x=>x.name===student);return {grade:p.cells[code].grade,comment:p.cells[code].comment,marks:p.att,theme:state.settings.theme,style:state.settings.look_style,language:state.settings.ui_language,fontSize:state.settings.font_size};}
const same=async(s,expected)=>assert.deepEqual(await snapshot(s),expected);
const dirOf=async s=>s.api("portable_info");
let browser;
(async()=>{
 try{
  oldExe=copyExe(OLD,path.join(root,"old-bin"));newExe=copyExe(NEW,path.join(root,"new-bin"));
  // New install: exactly the new profile name, no shadow legacy directories.
  const fresh=fixture("fresh");let s=await server(fresh);const n=path.join(fresh.conf,"evalvium");assert.equal((await dirOf(s)).data_dir,n);await seed(s);const freshState=await snapshot(s);await s.stop();
  s=await server(fresh);await same(s,freshState);assert.ok(!fs.existsSync(path.join(fresh.conf,"proverka")));await s.stop();console.log("New default root: evalvium, stable across restart.");
  // Establish a real 2.x default profile with active SQLite and a historic
  // archive. The upgrade must reuse the directory and DB, preserving identity.
  const legacy=fixture("legacy");let old=await server(legacy,true);const oldDir=path.join(legacy.conf,"proverka");assert.equal((await dirOf(old)).data_dir,oldDir);
  await seed(old);const expected=await snapshot(old);assert.equal((await old.api("journal_storage_switch",{target:"sqlite",confirmed:true})).backend,"sqlite");
  const oldPack=path.join(root,"legacy.proverka");await old.api("export_all",{path:oldPack,parts});await old.stop();
  const inode=fs.statSync(path.join(oldDir,"journal-storage.sqlite3")).ino, oldMarker=fs.readFileSync(path.join(oldDir,"journal.json"));
  // An installer-written new default, empty on disk, must not hide this profile.
  const emptyDefault=path.join(legacy.conf,"evalvium");fs.mkdirSync(emptyDefault);const installerPointer=path.join(path.dirname(newExe),"data_location.txt");fs.writeFileSync(installerPointer,emptyDefault);
  s=await server(legacy);assert.equal((await dirOf(s)).data_dir,oldDir);assert.equal((await dirOf(s)).standard_dir,oldDir);
  assert.equal((await s.api("journal_storage_status")).backend,"sqlite");await same(s,expected);assert.equal(fs.statSync(path.join(oldDir,"journal-storage.sqlite3")).ino,inode);assert.deepEqual(fs.readFileSync(path.join(oldDir,"journal.json")),oldMarker);assert.equal(fs.readdirSync(emptyDefault).length,0);
  const inspected=await s.api("import_inspect",{path:oldPack});assert.ok(inspected.parts.journal);const newPack=path.join(root,"portable.evalvium");await s.api("export_all",{path:newPack,parts});assert.ok((await s.api("import_inspect",{path:newPack})).parts.journal);
  await s.api("journal_set",{group,student,code,grade:2,comment:"Temporary edit"});assert.equal((await snapshot(s)).grade,2);await s.api("undo");await same(s,expected);assert.equal((await s.api("journal_storage_status")).backend,"sqlite");
  const external=path.join(root,"daily");fs.mkdirSync(external);await s.api("set_settings",{settings:{backup:{dir:external,keep:2}}});
  const backup=await s.api("backup_now");assert.match(path.basename(backup.external),/^Evalvium \d{4}-\d{2}-\d{2}\.evalvium$/);assert.ok(fs.statSync(backup.external).size>0);await s.api("import_inspect",{path:backup.external});
  // User's actual gradebook UI, not a simulated network response.
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});const page=await browser.newPage({viewport:{width:1480,height:1040},reducedMotion:"reduce"});
  const errors=[];page.on("pageerror",e=>errors.push(String(e)));await page.route("**/*",r=>new URL(r.request().url()).origin===s.base?r.continue():r.abort());await page.goto(s.base);await page.locator('[data-view="journal"]').click();
  const cell=page.locator('td.cell[data-s="'+student+'"][data-c="'+code+'"]');await cell.waitFor();assert.match(await cell.innerText(),/4[,.]25/);assert.deepEqual(errors,[]);await page.close();
  await s.stop();fs.unlinkSync(installerPointer);console.log("2.x default/SQLite: old directory and DB inode retained, no shadow profile, UI grade + undo + new daily backup + both archive extensions.");
  // Import the previous archive into fresh, then prove the new one can also be
  // imported into an independent profile. Contents are the same teacher data.
  for(const [name,archive] of [["import-old",oldPack],["import-new",newPack]]){const f=fixture(name);s=await server(f);await s.api("import_all",{path:archive,parts});await same(s,expected);await s.stop();}
  // Oldest profile name, password + external key, and existing encrypted data.
  const ancient=fixture("ancient"),ancientDir=path.join(ancient.conf,"ru.pspu.proverka");old=await server(ancient,true,ancientDir);await seed(old);const vaultExpected=await snapshot(old);await old.api("vault_enable",{password});
  const keyName=(await old.api("vault_status")).key_file_name;assert.match(keyName,/Проверка заданий/);
  const oldKey=path.join(ancient.home,"Documents",keyName);await old.api("vault_save_key",{path:oldKey,password});await old.api("vault_mode",{mode:"file",path:oldKey,password});await old.stop();
  s=await server(ancient);const status=await s.api("vault_status");assert.ok(status.locked&&status.password);assert.equal(status.key_file,oldKey);assert.equal(status.key_file_name,"Evalvium — ключ шифрования.pvkey");await s.api("vault_unlock",{password,key_file:oldKey});await same(s,vaultExpected);assert.ok(!fs.readFileSync(path.join(ancientDir,"journal.json")).includes(Buffer.from(student)));assert.ok(!fs.existsSync(path.join(ancient.conf,"evalvium")));
  const newKey=path.join(ancient.home,"Documents",status.key_file_name);await s.api("vault_save_key",{path:newKey,password});assert.ok(fs.existsSync(oldKey)&&fs.existsSync(newKey));await s.stop();console.log("Ancient protected profile: old key unlocks old data; new key filename and legacy key coexist.");
  // Legacy moved_to, actual Settings relocation to another explicitly chosen
  // folder, pointer persists after restart rather than moving to evalvium.
  const moved=fixture("moved"),custom=path.join(moved.home,"custom-data"),anchor=path.join(moved.conf,"proverka");old=await server(moved,true,custom);await seed(old);const movedExpected=await snapshot(old);await old.stop();fs.mkdirSync(anchor,{recursive:true});fs.writeFileSync(path.join(anchor,"moved_to.txt"),custom);
  s=await server(moved);assert.equal((await dirOf(s)).data_dir,custom);assert.equal((await dirOf(s)).standard_dir,anchor);await same(s,movedExpected);
  const next=path.join(moved.home,"new-custom");await s.api("data_dir_move",{dir:next});await s.stop();assert.equal(fs.readFileSync(path.join(anchor,"moved_to.txt"),"utf8"),next);assert.ok(fs.existsSync(path.join(custom,"journal.json")));
  s=await server(moved);assert.equal((await dirOf(s)).data_dir,next);await same(s,movedExpected);await s.stop();console.log("Legacy redirect and explicit relocation: data retained, no forced root rename.");
  // Custom installer-selected folder remains the user's chosen destination.
  const installed=fixture("installer"),selected=path.join(installed.home,"chosen-install-directory");old=await server(installed,true,selected);await seed(old);const installedExpected=await snapshot(old);await old.stop();fs.writeFileSync(installerPointer,selected);
  s=await server(installed);assert.equal((await dirOf(s)).data_dir,selected);await same(s,installedExpected);await s.stop();fs.unlinkSync(installerPointer);console.log("Existing custom installer path is honored.");
  // Original portable data stays beside the executable. New isolated Windows
  // portable control files and policy merge are covered by engine unit tests.
  const portable=fixture("portable"),portableData=path.join(path.dirname(newExe),"Данные"),portableMarker=path.join(path.dirname(newExe),"portable.txt");old=await server(portable,true,portableData);await seed(old);const portableExpected=await snapshot(old);await old.stop();fs.writeFileSync(portableMarker,"1");
  s=await server(portable);const info=await dirOf(s);assert.ok(info.portable);assert.equal(info.data_dir,portableData);await same(s,portableExpected);await s.stop();assert.ok(!fs.existsSync(path.join(portable.conf,"evalvium")));console.log("Legacy portable profile opens in place; no installed profile created.");
  console.log("PASS: default lookup under isolated HOME/XDG, old/new archives, legacy SQLite/vault/moved/installer/portable and real Chromium gradebook verified.");
 }finally{if(browser)await browser.close();await Promise.all(children.map(stop));fs.rmSync(root,{recursive:true,force:true});}
})().catch(err=>{console.error(err.message);process.exitCode=1;});
