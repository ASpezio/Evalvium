"use strict";
// Real workbook/viewer, disposable profile, local files only. No model request.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {execFileSync}=require("node:child_process"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-charts-"));
const screenshots=process.env.PV_CHART_SHOTS;
(async()=>{let b;try{
 const occupied=process.env.PV_CHART_OCCUPIED==="1";
 const file=path.join(temp,"Учебные диаграммы.xlsx");execFileSync("python3",[path.join(__dirname,"xlsx_chart_dashboard_fixture.py"),file,...(occupied?["--occupied"]:[])]);
 const before=fs.readFileSync(file);
 const {base,api}=await pool.server(path.join(temp,"profile"));
 await api("set_settings",{settings:{onboarded:true,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
 const model=await api("doc_view",{path:file});
 const {added_ids}=await api("add_paths",{kind:"works",paths:[file],group:"Синтетическая группа",free_check:true});assert.equal(added_ids.length,1);
 const id=added_ids[0],work=await api("work",{id});
 const dashboard=model.sheets.find(s=>s.name==="Диаграммы");if(process.env.PV_CHART_BASELINE!=="1")assert.equal(dashboard.drawings.length,6);
 b=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined,args:["--no-sandbox","--disable-dev-shm-usage"]});
 const p=await b.newPage({viewport:{width:1680,height:1320},reducedMotion:"reduce"}),errors=[];
 p.on("pageerror",e=>errors.push(String(e)));p.setDefaultTimeout(15000);
 await p.route("**/*",r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
 await p.goto(base);await p.locator("#app .page-head").waitFor();
 await p.evaluate(f=>void openDocView(f),file);
 const dlg=p.getByRole("dialog",{name:path.basename(file)});await dlg.locator('[data-sh="1"]').click();
 const roots=dlg.locator(".dv-d-chart");
 if(process.env.PV_CHART_BASELINE==="1"){
  await dlg.locator("#dvDrawToggle").waitFor();
  console.log("BASELINE",JSON.stringify({rows:dashboard.rows,cols:dashboard.cols,model:dashboard.drawings.length,shown:await roots.count(),svg:await dlg.locator(".dv-d-chart svg").count(),placeholder:await dlg.locator(".dv-d-chart .dv-noimg").count(),types:dashboard.drawings.map(d=>d.chart?.type||null)}));
  if(screenshots){fs.mkdirSync(screenshots,{recursive:true});await p.screenshot({path:path.join(screenshots,occupied?"before-occupied.png":"before.png")});}
  return;
 }
 assert.deepEqual(dashboard.drawings.map(d=>d.chart.type),["pie","bar","line","hbar","scatter","treemap"]);
 assert.ok(dashboard.rows>=41&&dashboard.cols>=16,"Empty dashboard expands through the ending anchors");
 const t=dashboard.drawings[5].chart;
 assert.equal(t.title,"06 Страна → производитель → выручка");
 assert.deepEqual(t.tree.map(r=>[r.path,r.value]),[[["Страна А","Альфа"],10],[["Страна А","Бета"],20],[["Страна Б","Гамма"],30],[["Страна Б","Дельта"],40],[["Страна Б","Эпсилон"],50]]);
 assert.deepEqual(t.palette.slice(0,3),["#007F86","#ED7D31","#70AD47"]);
 const xy=dashboard.drawings[4].chart;
 assert.deepEqual(xy.series[0].xs,[249,78,946,563,680]);assert.deepEqual(xy.series[0].vals,[500,3000,1200,4500,2100]);
 assert.equal(xy.xAxis.max,1600);assert.equal(xy.axis.max,5000);assert.equal(xy.xAxis.gridDash,true);assert.equal(xy.xAxis.title,"Цена");
 assert.equal(xy.series[0].scatterStyle,"smoothMarker");assert.equal(xy.series[0].marker,"diamond");
 assert.deepEqual(dashboard.drawings[1].chart.series[0].vals,[10,20,30,40,50],"Values without chart cache read actual saved cells");
 assert.ok(!work.text.includes("Эта диаграмма недоступна"));
 assert.equal(work.text.split("06 Страна → производитель → выручка").length-1,1,"Treemap title appears once in grading extraction");
 for(const word of ["дерево (treemap)","гистограмма","круговая","точечная","график","_xlchart.v1.1","_xlchart.v1.2","Страна А → Альфа = 10","Страна Б → Эпсилон = 50"])assert.ok(work.text.includes(word),word);
 await dlg.locator(".dv-d-chart svg").last().waitFor();
 assert.equal(await roots.count(),6);assert.equal(await dlg.locator(".dv-d-chart svg").count(),6);
 assert.equal(await dlg.locator(".dv-d-chart .dv-noimg").count(),0);
 assert.equal(await dlg.locator(".dv-tree-leaf").count(),5);
 assert.equal(await dlg.locator(".dv-tree-group").count(),2);
 assert.equal(await dlg.locator(".dv-scatter-point").count(),5);
 assert.equal(await dlg.locator(".dv-scatter-line").count(),1);
 assert.equal(await dlg.locator(".dv-scatter-point").first().evaluate(e=>e.localName==="polygon"&&e.points.numberOfItems===4),true,"Diamond marker uses four vertices");
 const coords=await dlg.locator(".dv-scatter-point").evaluateAll(els=>els.map(e=>({x:Number(e.dataset.x),px:Number(e.dataset.px)})));
 for(const a of coords)for(const b of coords)if(a.x>b.x)assert.ok(a.px>b.px);
 const sorted=coords.slice().sort((a,b)=>a.x-b.x);const scale=(sorted.at(-1).px-sorted[0].px)/(sorted.at(-1).x-sorted[0].x);
 for(const a of sorted)assert.ok(Math.abs((a.x-sorted[0].x)*scale-(a.px-sorted[0].px))<.01);
 const positions=await roots.evaluateAll(els=>els.map(e=>({x:e.offsetLeft,y:e.offsetTop,w:e.offsetWidth,h:e.offsetHeight})));
 console.log("Positions",JSON.stringify(positions));
 assert.ok(positions[0].x<positions[1].x && positions[0].y===positions[1].y);
 assert.ok(positions[2].x<positions[3].x && positions[2].y>positions[0].y && Math.abs(positions[2].y-positions[3].y)<4);
 assert.ok(positions[4].x<positions[5].x && positions[4].y===positions[5].y && positions[4].y>positions[2].y);
 if(screenshots){fs.mkdirSync(screenshots,{recursive:true});await p.screenshot({path:path.join(screenshots,occupied?"after-occupied.png":"after.png")});}
 if(occupied){assert.deepEqual(fs.readFileSync(file),before);assert.deepEqual(errors,[]);console.log("PASS occupied-grid ChartEx independent regression: all six visible with exact tree and separate numeric XY.");return;}
 await dlg.locator("#dvDrawToggle").click();
 assert.equal(await dlg.locator("#dvDrawToggle").getAttribute("aria-expanded"),"true");
 assert.equal(await dlg.locator("#dvDrawingList [data-dv-object]").count(),6);
 assert.equal(await dlg.locator(".dv-draw.off").count(),0,"Counter opens list; does not hide charts");
 const themeResult=await p.evaluate(()=>{
   const root=document.querySelector(".dv-veil"),canvas=root.querySelector(".dv-d-chart");
   const signature=()=>({bg:getComputedStyle(canvas).backgroundColor,colors:[...root.querySelectorAll(".dv-d-chart svg :is(path,rect,polygon,circle)[fill]")].map(e=>getComputedStyle(e).fill).join("|"),title:getComputedStyle(root.querySelector(".dv-chart-title")).fill});
   const expected=signature(),cases=[];
   for(const style of STYLES)for(const theme of THEMES){
     applyTheme(theme.id,style.id);
     const now=signature();
     if(JSON.stringify(now)!==JSON.stringify(expected))throw Error("Workbook colours changed: "+style.id+"/"+theme.id);
     const controls=[...root.querySelectorAll("#dvDrawToggle,#dvDrawHide,#dvDrawingList [data-dv-object]")];
     if(controls.length!==8 || controls.some(b=>b.disabled||b.getBoundingClientRect().width<10||b.getBoundingClientRect().height<10))throw Error("Missing reachable drawing navigation: "+style.id+"/"+theme.id);
     cases.push(style.id+"/"+theme.id);
   }
   applyTheme("precision-dark","precision");return {cases:cases.length,signature:expected};
 });
 console.log("Workbook colour/controls theme matrix",themeResult.cases);
 if(screenshots)await p.screenshot({path:path.join(screenshots,"after-dark.png")});
 // Browser forced-colour mode must retain the user's workbook artwork rather
 // than collapse all authored colour-coded series into one system colour.
 await p.emulateMedia({forcedColors:"active",reducedMotion:"reduce"});
 const forced=await p.evaluate(()=>{
    const r=document.querySelector(".dv-veil"),c=r.querySelector(".dv-d-chart");
    return {bg:getComputedStyle(c).backgroundColor,colors:[...r.querySelectorAll(".dv-d-chart svg :is(path,rect,polygon,circle)[fill]")].map(e=>getComputedStyle(e).fill).join("|"),title:getComputedStyle(r.querySelector(".dv-chart-title")).fill};
 });
 assert.deepEqual(forced,themeResult.signature,"Original chart artwork survives forced-colour UI");
 await p.emulateMedia({forcedColors:"none",reducedMotion:"reduce"});
 await p.evaluate(()=>applyTheme("precision-light","precision"));

 await dlg.locator("#dvDrawHide").click();
 assert.equal(await dlg.locator(".dv-draw.off").count(),1);
 await dlg.locator("#dvDrawHide").click();assert.equal(await dlg.locator(".dv-draw.off").count(),0);
 await p.setViewportSize({width:1120,height:760});
 await dlg.locator("[data-dv-object='5']").click();
 await p.waitForFunction(()=>{const e=document.querySelector(".dv-veil [data-drawing-index='5']"),w=document.querySelector(".dv-veil .dv-grid-wrap");if(!e||!w)return false;const a=e.getBoundingClientRect(),b=w.getBoundingClientRect();return a.bottom>b.top&&a.top<b.bottom&&a.right>b.left&&a.left<b.right&&w.scrollTop>100});
 if(screenshots)await p.screenshot({path:path.join(screenshots,"after-navigation.png")});
 await dlg.locator('[data-sh="2"]').click();
 assert.equal(await dlg.locator(".dv-d-chart").count(),2);
 assert.equal(await dlg.locator(".dv-d-chart svg").count(),0);
 assert.ok((await dlg.locator(".dv-d-chart").first().innerText()).includes("поддерж"));
 assert.ok((await dlg.locator(".dv-d-chart").last().innerText()).includes("файл")||(await dlg.locator(".dv-d-chart").last().innerText()).includes("часть"));
 await dlg.locator('[data-sh="1"]').click();assert.equal(await dlg.locator(".dv-d-chart svg").count(),6);
 await p.keyboard.press("Escape");await dlg.waitFor({state:"detached"});
 // Actual submission card, document/text and expand return routes.
 await p.click('[data-view="works"]');await p.locator('tr[data-id="'+id+'"] .item-title').click();
 await p.locator('#wkReader [data-sh="1"]').click();
 await p.locator("#wkReader .dv-tree-leaf").last().waitFor();
 assert.equal(await p.locator("#wkReader .dv-d-chart svg").count(),6);
 await p.click("#wkText");assert.equal(await p.locator("#wkReader").isVisible(),false);
 await p.click("#wkDoc");assert.equal(await p.locator("#wkReader").isVisible(),true);assert.equal(await p.locator("#wkReader .dv-d-chart svg").count(),6);
 await p.click("#wkExpand");await dlg.locator('[data-sh="1"]').click();assert.equal(await dlg.locator(".dv-d-chart svg").count(),6);
 await p.keyboard.press("Escape");await dlg.waitFor({state:"detached"});
 assert.deepEqual(fs.readFileSync(file),before);assert.deepEqual(errors,[]);
 console.log("PASS six real workbook charts, all anchor types & empty bounds, defined-name ChartEx, numeric XY/styles, evidence title, alternate branch, object list/hide/show, unknown chart fallback, work card & modal; original unchanged.");
}finally{await b?.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
