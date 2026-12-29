// Реальный диалог экспорта. Ключи исторических периодов остаются раздельными.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const { chromium } = require("playwright");
const servers = require("./audit_smoke_server")();
(async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "evalvium-semester-export-"));
  let browser;
  try {
    const { api, base } = await servers.server(tmp);
    await api("set_settings", { settings: { onboarded: true, ui_language: "ru", updates: { mode: "manual" }, sound: false, animations: false } });
    const samples = [
      ["Один период", "ПР1", "1 семестр 2026/27", "2026-09-10"],
      ["Два года", "ПР1", "1 семестр 2025/26", "2025-09-10"],
      ["Два года", "ПР2", "1 семестр 2026/27", "2026-09-10"],
      ["Два года", "ПР3", "2 семестр 2026/27", "2027-03-10"],
    ];
    for (const [group,code,semester,issued] of samples) {
      await api("journal_topic", {group,code,topic:{semester,issued,kind:"work",subject:"Проба"}});
      await api("journal_set", {group,code,student:"Учебная Запись",grade:4});
    }
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || process.env.PV_CHROMIUM || undefined});
    const page = await browser.newPage({viewport:{width:1250,height:850},reducedMotion:"reduce"});
    const errors = []; page.on("pageerror",e=>errors.push(e.message));
    await page.goto(base);
    await page.locator('[data-view="journal"]').first().click();
    await page.click("#jTeacherExports");
    const modal = page.locator(".te-veil"), field = name=>modal.locator(`[data-te="${name}"]`);
    await field("group").locator('option[value="Один период"]').waitFor({state:"attached"});
    await field("group").selectOption("Один период");
    const opts = ()=>field("semester").locator("option").evaluateAll(rows=>rows.map(x=>[x.value,x.textContent]));
    assert.deepEqual(await opts(), [["","Все"],["1 семестр 2026/27","1 семестр"]]);
    await field("group").selectOption("Два года");
    assert.deepEqual(await opts(), [["","Все"],["1 семестр 2025/26","1 семестр 2025/26"],["1 семестр 2026/27","1 семестр 2026/27"],["2 семестр 2026/27","2 семестр"]]);
    await field("semester").selectOption("1 семестр 2025/26");
    assert.equal(await field("semester").inputValue(),"1 семестр 2025/26");
    await field("refresh").click();
    await page.waitForFunction(()=>!document.querySelector(".te-veil [data-te='verified']").disabled);
    assert.match(await field("preview").innerText(),/ПР1/);
    assert.doesNotMatch(await field("preview").innerText(),/ПР2|ПР3/);
    assert.deepEqual(errors,[]);
    console.log("Однозначные подписи без года, различение двух лет и точный фильтр экспорта: OK");
  } finally {
    await browser?.close();
    await servers.close();
    fs.rmSync(tmp,{recursive:true,force:true});
  }
})().catch(err=>{console.error(err);process.exitCode=1;});
