"use strict";
// Синтетические данные; проверка новых групп команд, доступности навигации,
// фокуса переключателей, ручной оценки и сохранения темы.
const fs=require("node:fs"), os=require("node:os"), path=require("node:path"), assert=require("node:assert/strict");
const {chromium}=require("playwright"), pool=require("./audit_smoke_server")(), {prepare}=require("./prepare_edition_ui");
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-workflow-"));
(async()=>{
  let browser;
  try {
    browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM ||undefined});
    const errors=[];
    const rootUi=path.resolve("ui");
    const fixtures=fs.mkdirSync(path.join(tmp,"fixtures"),{recursive:true})||path.join(tmp,"fixtures");
    const task=path.join(fixtures,"ПР1.txt"), work=path.join(fixtures,"Условный Студент.txt");
    fs.writeFileSync(task,"Демонстрационное задание: 2+2.");fs.writeFileSync(work,"Демонстрационный ответ: 4.");
    const style=process.env.PV_TEST_PRECISION==="0"?"notebook":"precision", theme=style==="precision"?"precision-light":"paper";
    for(const edition of ["full","checking","journal"]) {
      let ui=rootUi;
      if(edition!=="full"){ui=path.join(tmp,edition+"-ui");prepare(edition,ui);}
      process.env.PV_UI_DIR=ui;
      const program=process.env["PV_"+edition.toUpperCase()+"_SERVER"];
      const {base,api,stop}=await pool.server(path.join(tmp,edition+"-profile"),program);
      await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,look_style:style,theme,updates:{mode:"manual"},sound:false,animations:false,ui_language:"ru"}});
      let id;
      if(edition!=="journal"){
        const st=await api("add_paths",{kind:"tasks",paths:[task],scope:"Учебная группа"});
        await api("group_save",{name:"Учебная группа",program:""});
        const loaded=await api("add_paths",{kind:"works",paths:[work],group:"Учебная группа",assignment:st.sets[0]?.id,free_check:!st.sets.length});
        id=loaded.works[0].id;
      }
      if(edition!=="checking"){
        await api("journal_roster",{group:"Учебная группа",names:["Условный Студент"]});
        await api("journal_topic",{group:"Учебная группа",code:"ПР1",topic:{kind:"work",issued:"2026-01-05"}});
        await api("journal_set",{group:"Учебная группа",student:"Условный Студент",code:"ПР1",grade:5,comment:"Синтетический пример"});
      }
      const page=await browser.newPage({viewport:{width:1360,height:850},reducedMotion:"reduce"});page.setDefaultTimeout(10000);
      page.on("pageerror",e=>errors.push(String(e)));
      await page.goto(base);await page.locator("#view .page-head").waitFor();
      if(style==="precision") await page.locator('#app[data-style="precision"]').waitFor();
      const navigate=async view=>{
        await page.locator('[data-view="'+view+'"]').focus();
        await page.keyboard.press("Enter");
        await page.waitForFunction(v=>window.S?.view===v || document.querySelector('.step.active')?.dataset.view===v,view);
        assert.equal(await page.locator('.step[aria-current="page"]').count(),1);
        assert.equal(await page.locator('.step[aria-current="page"]').getAttribute("data-view"),view);
        const numbers=await page.locator(".step:not([hidden]) .step-n:visible").allTextContents();
        assert.deepEqual(numbers,numbers.map((_,i)=>String(i+1)));
        assert.equal(numbers.length,await page.locator(".step:not([hidden])").count());
      };
      const inspectGroups=async(ids,countMin)=>{
        const el=page.locator(".workflow-actions");await el.waitFor();
        assert.ok(await el.locator(".action-group").count()>=countMin);
        for(const target of ids){const b=el.locator(target);assert.ok(await b.count(),target);assert.ok(await b.isVisible(),target);}
      };
      const shot=async label=>{if(process.env.PV_EVIDENCE_DIR){fs.mkdirSync(process.env.PV_EVIDENCE_DIR,{recursive:true});await page.screenshot({path:path.join(process.env.PV_EVIDENCE_DIR,edition+"-"+label+".png"),animations:"disabled"});}};
      if(edition!=="journal"){
        await navigate("tasks");await inspectGroups(["#photoTaskBtn","#genAllBtn","#grpBtn","#clearTasks"],3);
        await shot("tasks");
        await navigate("works");await inspectGroups(["#photoBtn","#lmsArchiveBtn","#moodleBtn","#arcBtn","#clearWorks"],3);
        if(style==="precision") {
          const help=page.locator(".dz-more-help");
          assert.equal(await help.getAttribute("open"),null);
          await help.locator("summary").click();assert.notEqual(await help.getAttribute("open"),null);
          await help.locator("summary").click();assert.equal(await help.getAttribute("open"),null);
        } else assert.equal(await page.locator(".dz-legacy-help").isVisible(),true);
        let b=page.locator('[data-ws="new"]');await b.focus();await page.keyboard.press("Enter");
        assert.equal(await b.getAttribute("aria-pressed"),"true");assert.ok(await b.evaluate(el=>document.activeElement===el));
        await shot("works");
        // Existing result and navigation remain usable.
        await page.locator('tr.row[data-id="'+id+'"] .item-title').first().click();await page.locator("#drawer.on").waitFor();await page.locator("#drawerClose").click();
        await navigate("check");await page.locator("#runBtnWrap").waitFor();await shot("check");
        await navigate("report");await inspectGroups(["[data-exp=xlsx]","#fbAll","#anBtn"],3);await shot("report");
        await page.locator("#modelPill").focus();await page.keyboard.press("Enter");await page.locator('.step[data-view="model"][aria-current="page"]').waitFor();
      }
      if(edition!=="checking"){
        await navigate("journal");await page.locator("#jBody[aria-busy=false],#jBody:not([aria-busy])").waitFor();
        await inspectGroups(["#jGroups","#jwTools","#jSched","#jTeacherOverview","#jTeacherExports","[data-jexp=xlsx]"],4);await shot("journal");
        await page.locator("#jwTools").click();await page.locator(".drawer.on, #drawer.on").first().waitFor();await page.locator("#drawerClose").click();
      }
      // Real bilingual UI, including group headings; retains functional selectors.
      await api("set_settings",{settings:{ui_language:"en"}});await page.reload();await page.locator("#view .page-head").waitFor();
      await navigate(edition==="journal"?"journal":"works");
      await page.locator(".workflow-actions").waitFor();
      assert.match(await page.locator(".workflow-actions .action-group").first().getAttribute("aria-label"),edition==="journal"?/Manage gradebook/:/Import/);
      await page.locator("#setBtn").click();await page.locator("#sSectionJump").waitFor();
      const jump=page.locator("#sSectionJump");
      assert.ok(await jump.locator("option").count()>6);
      await jump.selectOption({label:"Privacy and encryption"});
      assert.match(await page.evaluate(()=>document.activeElement?.textContent),/Privacy and encryption/);
      assert.ok(await page.locator("#drawerBody").evaluate(el=>el.scrollTop>0));
      await page.locator("#drawerClose").click();
      if(style==="precision") {
        await api("set_settings",{settings:{theme:"precision-dark",font_size:18}});await page.reload();await page.locator("#view .page-head").waitFor();
      }
      await page.setViewportSize({width:1040,height:680});await navigate(edition==="journal"?"journal":"works");await shot("compact");
      const data=await page.locator("#view").evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth}));
      assert.ok(data.scroll<=data.width+2,JSON.stringify(data));
      await page.close();await stop();
    }
    assert.deepEqual(errors,[]);
    console.log("OK: 3 edition UIs; actual keyboard navigation, action groups, filters, drawer, English, compact width.");
  } finally {if(browser)await browser.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
