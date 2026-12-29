// Real selectors, file intake and report transfer, in an isolated synthetic profile.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const {chromium} = require("playwright");
(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-reusable-terms-"));
  const {server, close} = require("./audit_smoke_server")();
  let browser;
  try {
    const {api,base} = await server(path.join(tmp,"profile"));
    await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},animations:false,sound:false}});
    const write = (sub,name,content) => {
      const dir = path.join(tmp,sub); fs.mkdirSync(dir,{recursive:true});
      const p = path.join(dir,name); fs.writeFileSync(p,content); return p;
    };
    const standard="1 семестр", second="2 семестр", archive="1 семестр 2024/25", current="1 семестр 2026/27";
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || undefined});
    const page = await browser.newPage({viewport:{width:1250,height:850},reducedMotion:"reduce"});
    const errors=[]; page.on("pageerror",e=>errors.push(e.message)); page.setDefaultTimeout(10000);
    await page.goto(base);
    const options = loc => page.locator(loc).evaluate(el=>Array.from(el.options,x=>x.value));
    await page.locator("#addTaskSemester").waitFor();
    assert.deepEqual(await options("#addTaskSemester"),["",standard,second,"__new"]);
    for (const [sub,semester,code] of [["archived",archive,"ПР1"],["new",standard,"ПР1"],["convert",archive,"ПР2"]]) {
      await api("add_paths",{kind:"tasks",semester,paths:[write(sub,code+".txt","Вариант 1\nЗадача "+sub)]});
    }
    await page.reload(); await page.locator('[data-view="tasks"]').first().click(); await page.locator("#addTaskSemester").waitFor();
    assert.deepEqual(await options("#addTaskSemester"),["",standard,second,archive,"__new"]);
    assert.deepEqual(await page.locator("#addTaskSemester optgroup option").allTextContents(),[archive]);
    const find=async (code,semester)=>(await api("state")).sets.find(s=>s.code===code&&s.semester===semester).id;
    const archived=await find("ПР1",archive), reusable=await find("ПР1",standard), convert=await find("ПР2",archive);
    const card=id=>page.locator("[data-set-semester]").filter({has:page.locator("option")})
      .evaluateAll((els,id)=>els.find(el=>el.dataset.setSemester===id)?.value,id);
    const select=async(id,value)=>{
      const ix=await page.locator("[data-set-semester]").evaluateAll((els,id)=>els.findIndex(el=>el.dataset.setSemester===id),id);
      assert(ix>=0); await page.locator("[data-set-semester]").nth(ix).selectOption(value);
    };
    await select(archived,standard);
    await page.locator("#toasts .toast").filter({hasText:"уже есть такой набор"}).waitFor();
    assert.equal(await card(archived),archive);
    assert.equal(await card(reusable),standard);
    await select(convert,second);
    await page.waitForFunction(()=>sets().some(s=>s.code==="ПР2" && s.semester==="2 семестр"));
    await page.locator('[data-view="works"]').first().click();
    assert.deepEqual(await options("#addWorkSemester"),["",standard,second,archive]);
    await page.selectOption("#addWorkSemester",standard);
    assert((await options("#addAssignment")).includes(reusable));
    assert(!(await options("#addAssignment")).includes(archived));
    await page.selectOption("#addWorkSemester",archive);
    assert((await options("#addAssignment")).includes(archived));
    assert(!(await options("#addAssignment")).includes(reusable));
    const work=write("student","ПР1 Луговиков.txt","Вариант 1\nОтвет 10.");
    const when=new Date("2026-10-15T12:00:00Z"); fs.utimesSync(work,when,when);
    const {added_ids:[id]}=await api("add_paths",{kind:"works",paths:[work],group:"Т-1",semester:standard,code:reusable});
    await api("set_override",{id,grade:5});
    await page.reload(); await page.locator('[data-view="report"]').first().click();
    await page.click("#toJournal");
    await page.waitForFunction(wanted=>S.jFilter.semester===wanted,current);
    await page.locator('[data-view="journal"]').first().click();
    await page.locator("#jAdd").click();
    await page.locator("#toasts .toast").filter({hasText:"Записано оценок: 1"}).waitFor();
    const actual=await api("state");
    assert.equal(actual.works.find(w=>w.id===id).journal_semester,current);
    await api("set_settings",{settings:{ui_language:"en"}});
    await page.reload(); await page.locator('[data-view="tasks"]').first().click();
    const names=await page.locator("#addTaskSemester option").allTextContents();
    assert.deepEqual(names.slice(0,3),["No semester","Semester 1","Semester 2"]);
    assert.equal(names[3],archive);
    assert.deepEqual(errors,[]);
    console.log("OK: reusable checking terms, localized keys, separate archives/collision, move, intake and dated grade transfer");
  } finally { if(browser) await browser.close(); await close(); fs.rmSync(tmp,{recursive:true,force:true}); }
})().catch(err=>{console.error(err);process.exitCode=1;});
