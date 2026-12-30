"use strict";
// Реальные панели и колесо/клавиатура Chromium. Только временный вымышленный профиль.
const fs = require("node:fs"), os = require("node:os"), path = require("node:path"), assert = require("node:assert/strict");
const { chromium } = require("playwright"), pool = require("./audit_smoke_server")();
const temp = fs.mkdtempSync(path.join(os.tmpdir(), "evalvium-panel-"));
(async () => {
  let browser;
  try {
    browser = await chromium.launch({executablePath:process.env.CHROMIUM || process.env.PV_CHROMIUM || undefined});
    const {base, api} = await pool.server(path.join(temp, "profile"));
    const work = path.join(temp, "Пробная работа.txt");
    fs.writeFileSync(work, "Пример текста документа.\n".repeat(150));
    await api("add_paths", {kind:"works",paths:[work],free_check:true});
    for (const theme of ["precision-light","precision-dark"]) {
      await api("set_settings", {settings:{ui:{detail_level:"professional"},onboarded:true,look_style:"precision",theme,updates:{mode:"manual"},sound:false,animations:false,ui_language:"ru"}});
      // Уменьшенная логическая область при том же физическом размере экрана и более крупном масштабе.
      for (const [width, height, dpr] of [[1440,900,1],[960,600,1.5],[720,450,2]]) {
        const page = await browser.newPage({viewport:{width,height},deviceScaleFactor:dpr,reducedMotion:"reduce"});
        page.setDefaultTimeout(7500);
        const errors = [];
        page.on("pageerror", e => errors.push(String(e)));
        await page.goto(base);
        await page.locator("#view .page-head").waitFor();
        await page.locator('[data-view="model"]').evaluate(el => el.click());
        await page.locator("#view .page-head").waitFor();
        const bg = page.locator("#view"), trigger = page.locator("#setBtn"), panel = page.locator("#drawer"), scroll = page.locator("#drawerBody"), close = page.locator("#drawerClose");
        await bg.evaluate(el => el.scrollTo({top:180,behavior:"instant"}));
        const bgStart = await bg.evaluate(el => el.scrollTop);
        assert.ok(bgStart > 0);
        await trigger.focus(); await page.keyboard.press("Enter");
        const jump = page.locator("#sSectionJump"); await jump.waitFor();
        assert.equal(await panel.getAttribute("aria-modal"), "true");
        assert.ok(await page.locator("#app").evaluate(el => el.inert));
        assert.equal(await bg.evaluate(el => getComputedStyle(el).overflowY), "hidden");
        assert.equal(await panel.evaluate(el => el.scrollHeight - el.clientHeight), 0);
        const title = page.locator("#settingsFrameTitle"), start = await jump.boundingBox();
        await scroll.hover(); await page.mouse.wheel(0,800);
        await page.waitForFunction(()=>document.querySelector("#drawerBody").scrollTop > 0);
        assert.deepEqual(await jump.boundingBox(),start);
        assert.ok(await title.isVisible());
        const pane = await scroll.boundingBox();
        assert.ok(start.y + start.height <= pane.y && pane.height > 100, JSON.stringify({pane,start,width,height}));
        assert.ok(await scroll.evaluate(el => el.scrollWidth <= el.clientWidth + 1), "settings overflow horizontal");
        await jump.selectOption({index:4});
        assert.ok(await page.evaluate(()=>{const s=document.querySelector("#drawerBody").getBoundingClientRect(),a=document.activeElement.getBoundingClientRect();
          return s.top <= a.top && a.top < s.top+60 && document.activeElement===document.elementFromPoint(a.left+2,a.top+a.height/2);}));
        await page.locator("#friendlyErrorsOpen").click();
        await page.locator(".modal-veil.on").waitFor();
        await page.keyboard.press("Escape"); await page.waitForFunction(()=>!document.querySelector(".modal-veil.on"));
        assert.ok(await panel.evaluate(el=>el.classList.contains("on") && el.contains(document.activeElement)));
        await close.focus(); await page.keyboard.press("Shift+Tab");
        assert.ok(await page.evaluate(()=>document.querySelector("#drawerBody").contains(document.activeElement)));
        await page.keyboard.press("Tab");
        assert.equal(await page.evaluate(()=>document.activeElement.id),"drawerClose");
        await page.keyboard.press("Escape"); await page.waitForFunction(()=>!document.querySelector("#drawer.on"));
        assert.equal(await page.evaluate(()=>document.activeElement.id),"setBtn");
        assert.equal(await bg.evaluate(el=>el.scrollTop),bgStart,"settings scroll restoration");
        // Фокус режима проверки и собственная область документа остаются независимыми.
        await page.locator('[data-view="works"]').evaluate(el => el.click());
        const open = page.locator(".review-open").first(); await open.focus(); await page.keyboard.press("Enter");
        const focus = page.locator("#reviewFocus"), details = page.locator(".wk-details"); await focus.waitFor();
        const workStart = await bg.evaluate(el => el.scrollTop);
        assert.equal(await bg.evaluate(el => getComputedStyle(el).overflowY),"hidden");
        assert.ok(await panel.evaluate(el=>el.scrollHeight <= el.clientHeight+1));
        assert.ok(await details.evaluate(el=>el.scrollHeight > el.clientHeight));
        await focus.click();
        const covered = await details.evaluate(el => {
          const foot = el.querySelector(".review-focus-kept:has(#ovrSave)");
          const hits = [];
          for (let y=0; y<el.scrollHeight; y+=Math.max(32,Math.floor(el.clientHeight/5))) {
            el.scrollTop=y;
            for (const control of el.querySelectorAll("button,input,textarea")) {
              const r=control.getBoundingClientRect(), f=foot.getBoundingClientRect(), body=el.getBoundingClientRect();
              const x=r.left+r.width/2, cy=r.top+r.height/2;
              if (!foot.contains(control) && r.width && r.height && cy>body.top && cy<body.bottom && cy>f.top && cy<f.bottom && foot.contains(document.elementFromPoint(x,cy))) hits.push(control.id || control.textContent);
            }
          }
          return hits;
        });
        assert.deepEqual(covered,[],"перекрытые действия");
        await close.focus(); await page.keyboard.press("Shift+Tab");
        assert.ok(await panel.evaluate(el=>el.contains(document.activeElement)));
        await page.keyboard.press("Escape"); await page.waitForFunction(()=>!document.querySelector("#drawer.review-focus"));
        await page.keyboard.press("Escape"); await page.waitForFunction(()=>!document.querySelector("#drawer.on"));
        assert.ok(await open.evaluate(el=>document.activeElement===el));
        assert.equal(await bg.evaluate(el=>el.scrollTop),workStart,"review scroll restoration");
        assert.deepEqual(errors,[]);
        await page.close();
        console.log("OK",theme,width+"x"+height,"DPR",dpr);
      }
    }
  } finally { await browser?.close(); await pool.close(); fs.rmSync(temp,{recursive:true,force:true}); }
})().catch(err=>{console.error(err);process.exitCode=1;});
