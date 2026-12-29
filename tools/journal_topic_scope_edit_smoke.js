// One group editor save is one transaction, including editable fields of other rows.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const { chromium } = require("playwright");

(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-topic-edit-"));
  const servers = require("./audit_smoke_server")(), group = "Тест", student = "Тестовый Студент";
  const first = "1 семестр 2024/25", second = "2 семестр 2024/2025", old = "2 семестр 2023/24";
  let browser;
  try {
    let {base, api, stop} = await servers.server(dir);
    await api("set_settings",{settings:{onboarded:true,updates:{mode:"manual"},animations:false}});
    const params = {group,names:[student]}, preview = await api("operation_preview",{target:"journal_roster",params});
    await api("operation_apply",{target:"journal_roster",params,revision:preview.revision});
    const read = async () => (await api("journal")).groups.find(g => g.name === group);
    const add = async (subject, semester, grade, extra = {}) => {
      await api("journal_topic",{group,code:"ПР1",action:"set",create_only:true,
        topic:{kind:"work",subject,semester,issued:"2024-10-10",...extra}});
      const key = (await read()).topics.find(t => t.subject === subject && t.semester === semester).code;
      await api("journal_set",{group,student,code:key,grade}); return key;
    };
    const a = await add("Excel",first,5,{moodle:"Moodle item",mscale:"100",section:"Раздел",short:"П1",note:"Не заменить"});
    const b = await add("Access",first,3), c = await add("Access",old,4,{issued:"2023-10-10"});
    // An existing exact long-year spelling is reused when the teacher selects an undated number.
    await api("journal_topic",{group,code:"Другая",topic:{kind:"work",subject:"ИТ",semester:second}});
    const initial = await read(), topic = (g, k) => g.topics.find(t => t.code === k);
    const cells = g => g.students.find(s => s.name === student).cells;
    const stable = g => [g.topics.map(t => [t.code,t.subject,t.semester_set,t.kind_set,t.no_two,t.no_debt]).sort(), cells(g)];
    browser = await chromium.launch();
    const page = await browser.newPage({viewport:{width:1350,height:910},reducedMotion:"reduce"});
    page.setDefaultTimeout(7500);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    const enter = async () => {
      await page.goto(base);
      if (!await page.locator("#jTopics").isVisible()) await page.locator('[data-view="journal"]').click();
      await page.locator("#jTopics").waitFor();
    };
    const open = async () => { await page.locator("#jTopics").click(); await page.locator("#tpsSave").waitFor(); };
    const row = key => page.locator("tr").filter({has:page.locator(`[data-ts="${key}"]`)});
    const save = async ok => {
      await page.locator("#tpsSave").click();
      await page.waitForFunction(() => !document.querySelector("#tpsSave")?.disabled);
      assert.equal(await page.locator("#drawer.on #tpsSave").isVisible(),!ok,"editor closes on success only");
    };
    await enter(); await open();
    await row(a).locator("[data-ts]").fill("Access"); await row(a).locator("[data-tsem]").fill("2 семестр");
    await row(a).locator("[data-tn2]").check();
    await save(true);
    let g = await read();
    assert.deepEqual([topic(g,a).subject,topic(g,a).semester_set,topic(g,a).no_two],["Access",second,true]);
    assert.deepEqual([topic(g,b).semester_set,topic(g,c).semester_set],[first,old]);
    for (const [key,grade] of [[a,5],[b,3],[c,4]]) assert.equal(cells(g)[key].grade,grade);
    for(const k of ["code","title","note","unit","issued_set","deadline","short_set","moodle","mscale"])
      assert.equal(topic(g,a)[k],topic(initial,a)[k],k);
    const persisted = stable(g);
    // Duplicate final scope must reject every edited field, including changes to unrelated rows.
    await open(); await row(a).locator("[data-tsem]").fill("1 семестр");
    await row(a).locator("[data-tk]").selectOption("test"); await row(b).locator("[data-tnd]").check();
    await save(false);
    await page.getByText("оценки не перенесены.",{exact:false}).last().waitFor();
    assert.deepEqual(stable(await read()),persisted);
    // Swap two rows with the same label and subject: neither may collide with the other's OLD slot.
    await page.reload(); await enter(); await open();
    await row(a).locator("[data-tsem]").fill(first); await row(b).locator("[data-tsem]").fill(second);
    await save(true); g = await read();
    assert.deepEqual([topic(g,a).semester_set,topic(g,b).semester_set,topic(g,c).semester_set],[first,second,old]);
    assert.deepEqual([cells(g)[a].grade,cells(g)[b].grade,cells(g)[c].grade],[5,3,4]);
    const swapped = stable(g);
    await api("set_settings",{settings:{attestation_rules:{Access:{kind:"credit",academic_year:"2024/2025",semesters:[{semester:first,test_code:a}]}}}});
    await open(); await row(a).locator("[data-ts]").fill("Новый предмет"); await row(a).locator("[data-tsem]").fill("2 семестр");
    await row(b).locator("[data-tn2]").check(); await save(false);
    await page.getByText("Сначала измените выбор в правилах аттестации",{exact:false}).last().waitFor();
    assert.deepEqual(stable(await read()),swapped);
    await stop(); ({base,api} = await servers.server(dir)); await enter(); await open();
    assert.equal(await row(a).locator("[data-tsem]").inputValue(),first);
    assert.deepEqual(stable(await read()),swapped);
    const saved = JSON.parse(fs.readFileSync(path.join(dir,"journal.json"),"utf8")).topics[group][a];
    assert.deepEqual([saved.section,saved.moodle,saved.mscale,saved.short],["Раздел","Moodle item","100","П1"]);
    assert.deepEqual(errors,[]);
    console.log("OK: combined scope edit, historical alias, rollback, term swap, final-test guard, grades and stable IDs after restart.");
  } finally { await browser?.close(); await servers.close(); fs.rmSync(dir,{recursive:true,force:true}); }
})().catch(e => { console.error(e); process.exitCode = 1; });
