"use strict";
const {chromium}=require("playwright"),assert=require("node:assert/strict");
(async()=>{
  const [base,id]=process.argv.slice(2);
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM || undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
  try {
    const page=await browser.newPage({viewport:{width:1100,height:850}});
    await page.route("**/*",route=>route.request().url().startsWith(base+"/")?route.continue():route.abort());
    await page.goto(base);await page.click('[data-view="works"]');
    await page.click(`tr[data-id="${id}"] .item-title`);
    await page.locator("#cmpSemantic").click();
    const modal=page.locator('.modal-veil:has(#semTitle)');
    await modal.locator("[data-model] option").first().waitFor({state:"attached"});
    assert(await modal.locator("[data-run]").isDisabled());
    await modal.locator("[data-consent]").check();await modal.locator("[data-run]").click();
    await modal.locator("[data-results] li").first().waitFor();
    assert.equal(await modal.locator("[data-results] li").count(),3);
    assert(await modal.locator("[data-run]").isDisabled());
    assert.match(await modal.locator("[data-state]").textContent(),/не вероятность плагиата|not the probability of plagiarism/);
    await modal.locator("[data-results] button").first().click();await page.locator("#cmpClose").waitFor();
    console.log("PASS: real work card > semantic dialog > explicit consent > three results > existing side-by-side comparison.");
  }finally{await browser.close();}
})().catch(err=>{console.error(err);process.exit(1);});
