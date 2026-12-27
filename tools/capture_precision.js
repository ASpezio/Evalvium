"use strict";
// Reproducible screenshots of the actual desktop UI on the local devserver.
// Only synthetic groups, assignments and grades. No model or internet calls.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-precision-capture-"));
const output=path.resolve(process.argv[2]||"docs/screenshots");
const names=["Антонова Анна","Белов Максим","Васильева Софья","Громов Илья","Дмитриева Мария","Егоров Артём"];
const group="Учебная группа 101",subject="Информатика",semester="1 семестр 2026/27";
(async()=>{
 const errors=[];let browser;
 try {
  fs.mkdirSync(output,{recursive:true});
  browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM ||undefined});
  const fixture=path.join(temp,"fixtures");fs.mkdirSync(fixture);
  const {base,api}=await pool.server(path.join(temp,"profile"));
  await api("set_settings",{settings:{onboarded:true,look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
  await api("group_save",{name:group,program:"СПО-9"});
  await api("journal_roster",{group,names});
  const task=path.join(fixture,"ПР1.txt");fs.writeFileSync(task,"Практическая работа 1. Электронные таблицы\n1. Опишите назначение формулы СУММ.\n2. Объясните, как проверить исходные данные.\n3. Рассчитайте итог по трём строкам.");
  const sets=(await api("add_paths",{kind:"tasks",paths:[task],scope:group,semester})).sets;
  assert.ok(sets.length);
  for(let i=0;i<names.length;i++){
    const file=path.join(fixture,names[i]+".txt");
    fs.writeFileSync(file,"Практическая работа 1\nФормула СУММ складывает числовые значения выбранных ячеек.\nПеред расчётом необходимо проверить формат исходных данных.\nПример: 12 + 15 + 18 = 45.\nИтог: проверка исходных данных помогает избежать ошибок.");
    const st=await api("add_paths",{kind:"works",paths:[file],group,semester,assignment:sets[0].id});
    const w=st.works.find(w=>w.path===file);assert.ok(w);
    if(i<4)await api("set_override",{id:w.id,grade:[5,4,4.5,3][i],confirm_grade:true});
  }
  for(const [i,title] of ["Таблицы","Формулы","Диаграммы","Итоговый тест"].entries()){
    const code=i===3?"Тест":"ПР"+(i+1);
    await api("journal_topic",{group,code,topic:{kind:i===3?"test":"work",subject,semester,issued:"2026-09-"+String(10+i*4),label:title}});
    for(let n=0;n<names.length;n++)if((n+i)%5!==0){
      await api("journal_set",{group,student:names[n],code,grade:[5,4,4.5,3,5,4][(n+i)%6],comment:"Учебный пример"});
    }
  }
  const page=await browser.newPage({viewport:{width:1440,height:960},deviceScaleFactor:1,reducedMotion:"reduce",colorScheme:"light"});
  await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
  page.on("pageerror",e=>errors.push(String(e)));page.setDefaultTimeout(15000);
  await page.goto(base);await page.locator('#app[data-style="precision"] .page-head').waitFor();
  await page.evaluate(()=>document.fonts.ready);
  const shot=async label=>{await page.screenshot({path:path.join(output,"evalvium-precision-"+label+".png"),animations:"disabled"});};
  const go=async view=>{await page.locator('[data-view="'+view+'"]').click();await page.locator('.step[data-view="'+view+'"][aria-current="page"]').waitFor();};
  await go("works");await page.locator("tr.row").first().waitFor();await shot("works");
  await page.locator("tr.row .item-title").first().click();await page.locator("#drawer.on #ovrSave").waitFor();await shot("review");await page.locator("#drawerClose").click();
  await go("report");await page.locator("#repBody table").waitFor();await shot("report");
  await go("journal");await page.locator("#jBody .journal-wrap").waitFor();await shot("journal");
  await page.locator("#setBtn").click();await page.locator("#sSectionJump").waitFor();await shot("settings");await page.locator("#drawerClose").click();
  await page.locator("#lookBtn").click();await page.locator(".look-modal").waitFor();await shot("styles");await page.keyboard.press("Escape");
  await api("set_settings",{settings:{theme:"precision-dark"}});await page.reload();await page.locator('#app[data-style="precision"] .page-head').waitFor();await go("journal");await page.locator("#jBody .journal-wrap").waitFor();await shot("dark");
  await api("set_settings",{settings:{theme:"precision-light"}});await page.reload();await page.locator(".page-head").waitFor();
  await page.locator("#setBtn").click();await page.locator("#sFirstRun").click();await page.locator(".fr-overlay.on").waitFor();await shot("onboarding");
  assert.deepEqual(errors,[]);
  console.log("OK — captured current branded application with synthetic fixtures.");
 } finally {if(browser)await browser.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
