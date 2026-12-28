// Проверяем именно смену языка открытого раздела: никаких переходов для дорисовки.
"use strict";
const assert=require("node:assert/strict");
module.exports=async function liveLocale(page,edition){
  const model=edition!=="journal",route=model?"model":"journal";
  await page.setViewportSize({width:1920,height:1000});
  await page.locator("#drawerClose").click();
  await page.evaluate(()=>applyTheme("ink","precision"));
  await page.locator('.step[data-view="'+route+'"]').click();
  const heading=page.locator("#view .page-title").first();
  const title={en:model?"AI and MCP":"Group gradebook",ru:model?"Нейросеть и MCP":"Журнал группы"};
  await page.waitForFunction(t=>document.querySelector("#view .page-title")?.textContent===t,title.en);
  await page.locator(model?"#copyCfg":"#jBody").waitFor({state:"attached"});
  await page.locator("#setBtn").click();await page.locator("#sLanguage").waitFor();
  await page.fill("#catalogSubject","Настройки <b>English</b>");
  const identity=await page.evaluateHandle(()=>({
    heading:document.querySelector("#view .page-title"),settings:document.querySelector("#sLanguage"),
    draft:document.querySelector("#catalogSubject"),model:document.querySelector('[data-f="name"]'),
    fold:document.querySelector('details[data-fold="dc"]')
  }));
  await page.evaluate(({model})=>{if(model)model.value="Настройки · Settings";},identity);
  await page.locator("#sLanguage").focus();
  const calls=[];// Эти два таймера запускает обычный старт приложения, независимо от настроек.
  const track=r=>{if(r.url().includes("/api/")&&!/\/api\/(?:reminders_check|diagnostic_status)$/.test(r.url()))calls.push([new URL(r.url()).pathname,r.postDataJSON()]);};
  page.on("request",track);
  try{
    for(const lang of ["ru","en"]){
      const from=calls.length;
      await page.locator("#sLanguage").selectOption(lang);
      await page.waitForFunction(t=>document.querySelector("#view .page-title")?.textContent===t,title[lang]);
      assert.equal(await page.locator("#drawer h2").first().innerText(),lang==="en"?"Settings":"Настройки");
      assert.equal(await heading.innerText(),title[lang]);
      assert.equal(await page.locator(".step.active").getAttribute("data-view"),route);
      assert.equal(await page.locator("html").getAttribute("lang"),lang);
      const state=await page.evaluate(x=>({
        nodes:x.heading===document.querySelector("#view .page-title")&&x.settings===document.querySelector("#sLanguage")&&x.draft===document.querySelector("#catalogSubject")&&x.model===document.querySelector('[data-f="name"]')&&x.fold===document.querySelector('details[data-fold="dc"]'),
        focus:document.activeElement===x.settings,draft:x.draft.value,custom:x.model?.value,
        title:document.querySelector(".step.active").title,label:document.querySelector(".step.active .step-t").textContent,
        jump:document.querySelector("#sSectionJump option").textContent
      }),identity);
      assert(state.nodes);assert(state.focus);assert.equal(state.draft,"Настройки <b>English</b>");
      if(state.custom!=null)assert.equal(state.custom,"Настройки · Settings");
      assert.equal(state.title,state.label);
      assert.equal(await page.evaluate(()=>/~pv[0-9a-f]{32}:\d+~/.test(document.querySelector("#app").outerHTML+document.querySelector("#drawer").outerHTML)),false,"служебная метка не должна остаться в тексте или атрибуте");
      assert.equal(state.jump,lang==="en"?"Choose a section…":"Выберите раздел…");
      if(model){
        assert.equal(/[А-Яа-яЁё]/.test(await page.locator("#modeHelp").textContent()),lang==="ru","описание режима в прямом текстовом узле должно меняться без перерисовки");
        const actions=page.locator(".model-page-head .head-actions button");
        assert.deepEqual(await actions.allTextContents(),lang==="en"?["Grading assistant","Connection wizard","Find local models"]:["Помощник проверки","Мастер подключения","Найти локальные"]);
        assert.equal(await page.locator("#quickBar").getAttribute("aria-label"),lang==="en"?"Quick connection":"Подключение в один клик");
        assert.equal(await page.locator("#addProv b").innerText(),lang==="en"?"Add a model provider":"Добавить нейросеть");
        for(const [w,scale] of [[2048,1],[1440,1],[1280,1],[1920,1.5],[1280,2],[780,2]]){
          const cssWidth=Math.floor(w/scale); // физическая ширина/масштаб = доступные CSS-пиксели
          await page.setViewportSize({width:cssWidth,height:800});
          const g=await actions.evaluateAll(btns=>({box:btns[0].closest(".page-head").getBoundingClientRect().toJSON(),
            gap:parseFloat(getComputedStyle(btns[0].parentNode).columnGap),btns:btns.map(b=>b.getBoundingClientRect().toJSON())}));
          const packed=g.btns.reduce((n,r)=>n+r.width,2*g.gap);
          if(packed<=g.box.width+1)assert(Math.max(...g.btns.map(r=>r.top))-Math.min(...g.btns.map(r=>r.top))<2,`avoidable wrap ${cssWidth} ${lang}: ${JSON.stringify(g)}`);
          for(const r of g.btns)assert(r.left>=g.box.left-1&&r.right<=g.box.right+1&&r.width>0,`clipped ${cssWidth} ${lang}`);
        }
        await page.setViewportSize({width:1920,height:1000});
      }
      assert.deepEqual(calls.slice(from).map(c=>c[0]),["/api/set_settings"]);
      assert.deepEqual(calls[from][1].settings,{ui_language:lang});
    }
  }finally{page.off("request",track);await identity.dispose();}
  console.log(edition+": live RU/EN route, node identity, focus/drafts, accessibility, single settings write"+(model?", six responsive geometries per language":"")+" passed");
};
