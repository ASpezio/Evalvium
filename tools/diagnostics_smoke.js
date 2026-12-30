"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { chromium } = require("playwright");
const servers = require("./audit_smoke_server")();

(async () => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "pz-diag-e2e-"));
  const dir = path.join(temp,"profile"), sample = path.join(temp,"private-student-name.drawio");
  fs.writeFileSync(sample,"not a diagram");
  let browser;
  try {
    const {base,api} = await servers.server(dir);
    await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,updates:{mode:"manual"},sound:false,animations:false}});
    await assert.rejects(api("doc_view",{path:sample})); // No consent, no marker.
    assert.deepEqual(await api("diagnostic_status"),{enabled:false,pending:false});
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || undefined});
    const page = await browser.newPage();
    await page.goto(base);
    await page.click("#setBtn");
    await page.click("#diagnosticOpen");
    assert.equal(await page.locator("#diagSave").isDisabled(),true);
    assert.equal(await page.locator("#diagOn").isChecked(),false);
    // An unavailable credential service may immediately undo the checkbox.
    // The test clicks it and asserts the resulting refusal below; check() would
    // incorrectly require an intermediate checked state to survive the response.
    if(process.env.PV_DIAGNOSTICS_EXPECT === "no-keyring") await page.click("#diagOn");
    else await page.check("#diagOn");
    // This branch is explicitly requested only by the isolated keyring fixture.
    // On a normal desktop the original end-to-end test still requires a ZIP.
    if(process.env.PV_DIAGNOSTICS_EXPECT === "no-keyring") {
      await page.waitForFunction(()=>{const b=document.querySelector("#diagOn");return b && !b.disabled && !b.checked});
      assert.equal(await page.locator("#diagSave").isDisabled(),true);
      assert.equal(await page.locator("#diagPreview").textContent(),"");
      await assert.rejects(api("diagnostic_set",{enabled:true}),/защитить локальное согласие|protect local consent/i);
      await assert.rejects(api("doc_view",{path:sample}));
      await assert.rejects(api("diagnostic_preview"));
      const target=path.join(temp,"denied.zip");
      await assert.rejects(api("diagnostic_save",{path:target,reviewed:"",confirmed:true}));
      assert.ok(!fs.existsSync(target));
      assert.deepEqual(await api("diagnostic_status"),{enabled:false,pending:false});
      assert.ok(!fs.readdirSync(dir).some(name=>name.startsWith(".diagnostics-")));
      console.log("OK: unavailable credential service declined consent, no event/preview/marker/ZIP");
      return;
    }
    await page.waitForFunction(()=>document.querySelector("#diagPreview").textContent.includes("app_version"));
    await assert.rejects(api("doc_view",{path:sample}));
    assert.equal((await api("diagnostic_status")).pending,true);
    await page.locator(".modal-veil.on:has(#diagOn) [data-close]").click();
    await page.click("#diagnosticOpen");
    await page.waitForFunction(()=>document.querySelector("#diagPreview")?.textContent.includes("document_parser_error"));
    const text=await page.locator("#diagPreview").textContent();
    assert.deepEqual(Object.keys(JSON.parse(text)).sort(),["app_version","arch","edition","events","os","schema","system"]
    );
    assert.equal(JSON.parse(text).schema,2);
    assert.ok(JSON.parse(text).system.hardware);
    const zip = path.join(temp,"report.zip");
    page.once("dialog", dialog=>dialog.accept(zip));
    await page.click("#diagSave");
    // Explicit confirmation precedes the synthetic save destination.
    await page.getByRole("button",{name:"Сохранить",exact:true}).click();
    await page.waitForFunction(()=>document.body.textContent.includes("ZIP сохранён локально"));
    assert.ok(fs.readFileSync(zip).includes(Buffer.from(text)));
    assert.ok(!fs.readFileSync(zip).includes(Buffer.from("private-student-name")));
    await api("diagnostic_set",{enabled:false});
    assert.deepEqual(await api("diagnostic_status"),{enabled:false,pending:false});
    assert.ok(!fs.readdirSync(dir).some(name=>name.startsWith(".diagnostics-")));
    console.log("OK: opt-in + parser event + reviewed JSON + user-selected ZIP + revocation");
  } finally { if(browser) await browser.close(); await servers.close(); fs.rmSync(temp,{recursive:true,force:true}); }
})().catch(err=>{ console.error(err); process.exitCode=1; });
