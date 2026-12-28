"use strict";
// Временный синтетический профиль создаёт startup_restore_smoke.py.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require("playwright");
const servers = require("./audit_smoke_server")();

(async () => {
  const [binary, profile, n] = process.argv.slice(2);
  assert.match(path.basename(path.dirname(path.dirname(profile))), /^evalvium-startup-fixture-/);
  const started = performance.now();
  const { base, api } = await servers.server(profile, binary);
  const hostMs = Math.round(performance.now() - started);
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ reducedMotion: "reduce" });
    const calls = [], errors = [];
    page.on("pageerror", e => errors.push(e.message));
    page.on("request", r => { if (r.url().includes("/api/")) calls.push(new URL(r.url()).pathname.slice(5)); });
    const prepare = "pdf_native_prepare";
    await page.route("**/api/" + prepare, r => r.fulfill({ status: 400, json: { error: "Synthetic PDF cannot be read; no grade." }}));
    await page.route("**/api/start_check", r => r.fulfill({ status: 400, json: { error: "Blocked in synthetic launch test" }}));
    const t0 = performance.now();
    await page.goto(base);
    await page.locator("#view .page-head").first().waitFor();
    await page.locator("#splash").waitFor({ state: "detached" });
    const uiMs = Math.round(performance.now() - t0);
    const st = await api("state");
    assert.equal(st.session_recovery_failed, false);
    assert.equal(st.works.length, +n);
    assert.equal(st.tasks.length, 1);
    assert.equal(st.tasks[0].needs_pdf, true);
    for (const [i, row] of st.works.entries()) {
      assert.equal(row.source_unavailable, false);
      assert.equal(row.outcome.override_grade, 5);
      assert.equal(row.sources.length, 1);
      assert.equal(row.pages, i === 0 ? 1 : 0);
    }
    await page.evaluate(() => go("works"));
    await page.waitForFunction(() => S.view === "works" && !!document.querySelector("#view").textContent);
    assert.equal(calls.filter(s => s === prepare).length, 0, "Opening a restored profile or Works should not prepare a pending PDF");
    // Реальная команда проверки: подменяем только ошибку чтения, не саму подготовку.
    const request = page.waitForRequest(r => new URL(r.url()).pathname === "/api/" + prepare);
    await page.evaluate(id => { void startCheck([id]); }, st.works[0].id);
    assert.equal((await request).postDataJSON().id, st.tasks[0].id);
    assert.equal((await api("state")).tasks[0].needs_pdf, true);
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ nativeHostReadyMs: hostMs, chromiumPageToReadyMs: uiMs,
      submissions: st.works.length, recoveredGrades: st.works.length, pendingPDFsAtStartup: 1,
      unsolicitedPDFPreparations: 0, explicitPreparation: true, figuresPreserved: 1 }));
  } finally { await browser.close(); }
})().catch(err => { console.error(err); process.exitCode = 1; }).finally(() => servers.close());
