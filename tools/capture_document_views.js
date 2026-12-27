"use strict";
// Reproducible captures of real document viewers. CARGO_TARGET_DIR points to
// a built devserver; PV_CHROMIUM/CHROMIUM can specify a system browser.
// Synthetic source fixtures only, isolated profile, all non-loopback traffic
// blocked. The PNG example exercises manual import, not native PowerPoint.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const { execFileSync }=require("node:child_process");
const { createHash }=require("node:crypto");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-document-capture-"));
const output=path.resolve(process.argv[2]||"docs/screenshots");
const fixtures=path.join(__dirname,"fixtures");
const py=process.env.PYTHON||(process.platform==="win32"?"python":"python3");
const hash=f=>createHash("sha256").update(fs.readFileSync(f)).digest("hex");
const sourceHashes=new Map(), info={};
const file=(src,name)=>{
  const srcPath=path.join(fixtures,src), dest=path.join(temp,name);
  fs.copyFileSync(srcPath,dest);sourceHashes.set(srcPath,hash(srcPath));sourceHashes.set(dest,hash(dest));return dest;
};
// Five real Draw.io vertices and four directed connectors. This is the
// synthetic assignment flow shown by the previous documentation; two pages
// demonstrate the viewer's page selector rather than baking a picture in.
function drawioFixture(){
  const f=path.join(temp,"Проверка работы.drawio");
  const nodes=[
    ["start","Получить работу",140,20,180,52,"rounded=1;fillColor=#dae8fc;strokeColor=#6c8ebf"],
    ["grade","Проверить по рубрике",140,105,180,52,"rounded=1;fillColor=#f5f5f5;strokeColor=#637083"],
    ["decision","Есть спор?",165,192,130,86,"rhombus;fillColor=#fff2cc;strokeColor=#d6b656"],
    ["journal","Записать в журнал",22,340,175,54,"rounded=1;fillColor=#d5e8d4;strokeColor=#82b366"],
    ["review","Сверка с преподавателем",265,340,190,54,"rounded=1;fillColor=#f8cecc;strokeColor=#b85450"],
  ].map(([id,label,x,y,w,h,style])=>`<mxCell id="${id}" value="${label}" style="${style};whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="${x}" y="${y}" width="${w}" height="${h}" as="geometry"/></mxCell>`).join("");
  const edges=[
    ["start","grade","",[]],["grade","decision","",[]],
    ["decision","journal","Нет",[[109,235],[109,310]]],
    ["decision","review","Да",[[360,235],[360,310]]],
  ].map(([from,to,label,points],i)=>`<mxCell id="edge-${i}" value="${label}" style="edgeStyle=orthogonalEdgeStyle;endArrow=block;html=1;" edge="1" parent="1" source="${from}" target="${to}"><mxGeometry relative="1" as="geometry">${points.length?"<Array as=\"points\">"+points.map(([x,y])=>`<mxPoint x="${x}" y="${y}"/>`).join("")+"</Array>":""}</mxGeometry></mxCell>`).join("");
  fs.writeFileSync(f,`<?xml version="1.0" encoding="UTF-8"?><mxfile host="app.diagrams.net" compressed="false"><diagram id="flow" name="Основной алгоритм"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>${nodes}${edges}</root></mxGraphModel></diagram><diagram id="result" name="Результат"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="result" value="Решение преподавателя" style="rounded=1;fillColor=#d5e8d4;" vertex="1" parent="1"><mxGeometry x="0" y="0" width="220" height="65" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>`);
  sourceHashes.set(f,hash(f));return f;
}
(async()=>{
  let browser;
  const errors=[];
  try {
    fs.mkdirSync(output,{recursive:true});
    const {base,api}=await pool.server(path.join(temp,"profile"));
    const expectedVersion=/^version = "([^"]+)"/m.exec(fs.readFileSync(path.join(__dirname,"../src-tauri/Cargo.toml"),"utf8"))?.[1];
    assert.equal((await api("app_info")).version,expectedVersion,"Build the current devserver before capturing.");
    await api("set_settings",{settings:{onboarded:true,look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
    const doc=path.join(temp,"ПР1 Скидки и проценты.docx");
    execFileSync(py,[path.join(__dirname,"quality/make_capture_document.py"),doc]);
    sourceHashes.set(doc,hash(doc));
    const taskState=await api("add_paths",{kind:"tasks",paths:[doc]});
    assert.equal(taskState.tasks.length,1,JSON.stringify(taskState.errors));
    const samples=[
      ["drawio-preview",drawioFixture(),"drawio",".drawio-stage svg"],
      ["legacy-doc",file("legacy-office/assignment.doc","Условие задания.doc"),"legacy-doc",".lo-paper"],
      ["legacy-xls",file("legacy-office/calculation.xls","Расчёт партии.xls"),"xlsx",".dv-grid"],
      ["legacy-ppt",file("ppt-layout/layout.ppt","Две фигуры.ppt"),"legacy-ppt",".dv-slide"],
      ["open-rtf",file("open-formats/assignment.rtf","Условие задания.rtf"),"rtf",".lo-paper"],
      ["open-ods",file("open-formats/calculation.ods","Расчёт партии.ods"),"xlsx",".dv-grid"],
      ["open-odp",file("open-formats/conclusion.odp","Вывод по партии.odp"),"odp",".lo-paper"],
      ["ppt-reference",file("pptx-fidelity/objects.pptx","Объекты.pptx"),"pptx",".dv-slide"],
      ["pptx-fidelity",file("pptx-fidelity/design.pptx","Аналитический отчёт.pptx"),"pptx",".dv-slide"],
      ["shape-paint",file("pptx-fidelity/shapes.pptx","Фигуры и соединители.pptx"),"pptx",".dv-slide"],
      ["smartart-cache",file("pptx-fidelity/smartart-grid.pptx","Схема SmartArt.pptx"),"pptx",".dv-slide"],
      ["visio-preview",file("diagrams/sample.vsdx","Порядок обработки заявки.vsdx"),"drawio",".drawio-stage svg"],
      ["xmind-preview",file("diagrams/modern.xmind","Карта приёма заявки.xmind"),"drawio",".drawio-stage svg"],
    ];
    const group="Учебные примеры";
    for(const entry of samples){
      const [,f,expectedKind]=entry;
      const model=await api("doc_view",{path:f});
      assert.equal(model.kind,expectedKind);
      const add=await api("add_paths",{kind:"works",paths:[f],group,free_check:true});
      assert.equal(add.added_ids.length,1,JSON.stringify(add.errors));entry.push(add.added_ids[0],model.kind);
    }
    const cmpDir=path.join(temp,"compare");fs.mkdirSync(cmpDir);
    execFileSync(py,[path.join(__dirname,"quality/make_comparison_workbooks.py"),cmpDir]);
    const cmpIds=[];
    for(const label of ["A","B"]){
      const f=path.join(cmpDir,label+".xlsx");sourceHashes.set(f,hash(f));
      const add=await api("add_paths",{kind:"works",paths:[f],group:"Сравнение",free_check:true,semester:"Тест сравнения"});
      assert.equal(add.added_ids.length,1);cmpIds.push(add.added_ids[0]);
    }
    browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM ||undefined});
    const page=await browser.newPage({viewport:{width:1480,height:1040},deviceScaleFactor:1,reducedMotion:"reduce",colorScheme:"light"});
    await page.route("**/*",route=>{
      const u=new URL(route.request().url());
      return (u.origin===base||["blob:","data:"].includes(u.protocol))?route.continue():route.abort();
    });
    page.on("pageerror",e=>errors.push(String(e)));
    page.setDefaultTimeout(15000);
    await page.goto(base);
    await page.locator('#app[data-style="precision"] .page-head').waitFor();
    assert.equal(await page.locator("html").getAttribute("data-theme"),"precision-light");
    const go=async view=>{await page.locator('.step[data-view="'+view+'"]').click();await page.locator('.step[data-view="'+view+'"][aria-current="page"]').waitFor();};
    const shot=async(name,marker)=>{
      await page.evaluate(()=>document.fonts.ready);
      await page.locator("#toasts .toast").first().waitFor({state:"detached",timeout:10000});
      await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
      const view=page.viewportSize(), mark=marker?await marker.boundingBox():null;
      assert.ok(!marker||mark);
      await page.screenshot({path:path.join(output,name+".png"),animations:"disabled"});
      info[name]={dimensions:[view.width,view.height],bbox:mark};
      console.log("Captured",name,JSON.stringify(info[name]));
    };
    await go("tasks");await page.locator("[data-view-doc]").first().click();
    let dlg=page.locator(".dv-modal");
    await dlg.locator(".dv-paper").waitFor();
    assert.match(await dlg.innerText(),/Скидки и проценты/);
    const variantCells=dlg.locator("td").filter({hasText:/^(?:1 200 руб\.|10 %|1 500 руб\.|5 %)$/});
    const variantBoxes=await variantCells.evaluateAll(nodes=>nodes.map(e=>{const r=e.getBoundingClientRect();return {text:e.textContent,x:r.x,y:r.y,width:r.width,height:r.height};}));
    assert.equal(variantBoxes.length,4,JSON.stringify(variantBoxes));
    await shot("docview",dlg.locator(".dv-page"));
    info.docview.variantBoxes=variantBoxes;
    await dlg.locator("#dvClose").click();await dlg.waitFor({state:"detached"});
    await page.setViewportSize({width:1440,height:960});
    await go("works");
    for(const [name,f,_kind,selector,id,actualKind] of samples) {
      // The public file opener from the submissions list, not a fabricated page.
      const opener=page.locator('tr[data-id="'+id+'"] [data-view-doc]');
      await opener.click();
      dlg=page.locator(".dv-modal");
      await dlg.locator(selector).first().waitFor();
      assert.match(await dlg.locator(".dv-title").innerText(),new RegExp(path.extname(f).replace(".","\\.")+"(?:\\s|$)","iu"));
      if(["legacy-xls","open-ods"].includes(name)){
        const c=dlg.locator('.dv-grid td[data-ref="C2"]');
        assert.equal(await c.innerText(),"87.5");await c.click();
        assert.match(await dlg.locator("#dvFx").inputValue(),/A2.*B2/);
      }else if(name==="legacy-ppt"){
        assert.match(await dlg.locator(".dv-slide").innerText(),/Две фигуры/);
        await dlg.locator(".dv-slide img").evaluate(i=>i.decode());
        await dlg.locator("#dvZm").click();
      }else if(name==="drawio-preview"){
        for(const label of ["Получить работу","Проверить по рубрике","Есть спор?","Записать в журнал","Сверка с преподавателем"])assert.ok((await dlg.locator(".drawio-stage svg").textContent()).includes(label),label);
      }else if(name==="pptx-fidelity"){
        await dlg.locator('[data-sl="1"]').click();
        await dlg.locator(".dv-ppt-chart svg").waitFor();
      }else if(name==="smartart-cache"){
        const cells=dlg.locator('.dv-slide [data-ppt-geom="rect"]').filter({hasText:/Обзор рынка|Финансовые показатели|Угрозы|Выбор стратегии/});
        assert.equal(await cells.count(),4);
        const positions=await cells.evaluateAll(ns=>ns.map(n=>[n.offsetLeft,n.offsetTop,getComputedStyle(n).backgroundColor]));
        assert.ok(positions[0][0]===positions[2][0]&&positions[1][0]>positions[0][0]&&positions[1][1]===positions[0][1]&&positions[3][1]>positions[1][1]);
        assert.ok(positions.every(p=>p[2]==="rgb(188, 51, 16)"));
      }else if(name==="visio-preview"||name==="xmind-preview"){
        assert.match(await dlg.locator("#dvSub").innerText(),name==="visio-preview"?/Visio/:/XMind/);
        await dlg.locator(".drawio-info summary").click();
      }else if(name==="ppt-reference"){
        await dlg.getByRole("button",{name:"Вид PowerPoint"}).click();
        assert.equal(await dlg.locator("[data-ppt-native]").count(),0);
        // Same known control pixels as ppt_reference_smoke.js, synthetic
        // standalone PNGs, not an export from Microsoft PowerPoint.
        const pngs=await page.evaluate(()=>[0,1].map(n=>{
          const c=document.createElement("canvas");c.width=640;c.height=360;const ctx=c.getContext("2d");ctx.fillStyle="#f8f5ed";ctx.fillRect(0,0,640,360);
          ["Вопрос 1","Вопрос 2","Вопрос 3","Вопрос 4"].forEach((v,i)=>{const a=35+i%2*297,b=35+Math.floor(i/2)*148;ctx.fillStyle=n?"#ba3618":"#176662";ctx.fillRect(a,b,276,128);ctx.fillStyle="white";ctx.font="23px sans-serif";ctx.fillText(v,a+51,b+71);});
          return c.toDataURL("image/png").split(",")[1];
        }));
        const [picker]=await Promise.all([page.waitForEvent("filechooser"),dlg.getByRole("button",{name:"Выбрать PNG…"}).click()]);
        await picker.setFiles(pngs.map((b,i)=>({name:"Слайд"+(i+1)+".png",mimeType:"image/png",buffer:Buffer.from(b,"base64")})));
        await page.getByRole("button",{name:"Показать PNG",exact:true}).click();
        await dlg.locator('[data-sl="1"]').click();
        const img=dlg.locator(".dv-reference-img");await img.waitFor();
        await img.evaluate(i=>i.decode());
        assert.match(await dlg.locator(".lo-slide-status").innerText(),/PNG выбранного экспорта/);
      }
      const marker=dlg.locator(name==="ppt-reference"?".dv-reference-img":selector).first();
      await shot(name,marker);
      info[name].modelKind=actualKind;
      await dlg.locator("#dvClose").click();await dlg.waitFor({state:"detached"});
    }
    await page.setViewportSize({width:1366,height:768});
    await page.locator('tr[data-id="'+cmpIds[0]+'"] .item-title').click();
    await page.locator(".cmp-pick summary").click();
    await page.selectOption("#cmpPeer",cmpIds[1]);
    await page.click("#cmpManual");
    const comparison=page.locator(".cmp-modal");
    await comparison.waitFor();
    assert.match(await comparison.innerText(),/мало текста/);
    assert.match(await comparison.locator(".cmp-head").nth(1).innerText(),/B\.xlsx/);
    await shot("comparison-excel",comparison);
    for(const [p,original] of sourceHashes)assert.equal(hash(p),original,p);
    assert.deepEqual(errors,[]);
    console.log("Capture geometry:",JSON.stringify(info,null,2));
    console.log("OK — 15 real viewers and comparison, source bytes unchanged.");
  }finally{await browser?.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
