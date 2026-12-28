"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),path=require("node:path"),os=require("node:os");
const {chromium}=require("playwright"),pool=require("./audit_smoke_server")(),tmp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-table-test-"));
const file=path.resolve(__dirname,"fixtures/pptx-fidelity/tables.pptx"),initial=fs.readFileSync(file);
(async()=>{let browser;
try{
  const {base,api}=await pool.server(tmp);
  await api("set_settings",{settings:{onboarded:true,ui_language:"ru",theme:"precision-light",look_style:"precision",animations:false,updates:{mode:"manual"}}});
  const m=await api("doc_view",{path:file});assert.equal(m.slides.length,9);
  const all=xs=>xs.flatMap(x=>[x,...all(x.children||[])]), items=i=>all(m.slides[i].shapes);
  const table=items(0).find(s=>s.t==="tbl");assert.ok(table);
  assert.equal(table.rows.length,6);assert.equal(table.cols.length,8);
  assert.equal(table.rows[3][0].span,2);assert.equal(table.rows[3][0].rspan,2);
  assert.ok(!table.rows[2][7].merged);assert.ok(table.rows[4][1].merged);
  assert.equal(table.heights.length,6);assert.ok(table.heights[1]>table.heights[0]);
  assert.equal(table.rows[1][2].fill.toUpperCase(),"#E6EDF5");assert.equal(table.rows[2][2].fill.toUpperCase(),"#E8F4EC");
  assert.ok(items(0).some(s=>s.t==="group"&&s.rot===1.5));
  const modes=[null,"cache","icon","missing","metafile",null,"missing","missing","missing"];
  for(let i=1;i<m.slides.length;i++)if(modes[i]){const k=items(i).find(s=>s.olePreview);assert.equal(k?.olePreview,modes[i],"slide "+(i+1));assert.equal(k.t,[1,2].includes(i)?"pic":"objectText");}
  assert.equal(items(5).filter(x=>x.t==="tbl").length,1);assert.ok(!items(5).some(x=>x.t==="obj"));
  assert.ok(!JSON.stringify(m).includes("NOT SLIDE TEXT"));
  browser=await chromium.launch({executablePath:process.env.PV_CHROMIUM});
  const p=await browser.newPage({viewport:{width:1440,height:960},reducedMotion:"reduce"}),errors=[],external=[];
  p.on("pageerror",e=>errors.push(String(e)));p.on("request",r=>{if(r.url().includes("invalid.example"))external.push(r.url())});
  await p.goto(base);await p.locator("#app .page-head").waitFor();await p.evaluate(f=>{void openDocView(f);},file);
  const dlg=p.getByRole("dialog",{name:path.basename(file)}),stage=dlg.locator(".dv-slide");await stage.waitFor();
  const tbl=stage.locator("table.dv-ptbl");assert.equal(await tbl.locator("tr").count(),6);
  assert.equal(await tbl.locator("tr").first().locator("td").count(),8);
  assert.equal(await tbl.locator('td[rowspan="2"][colspan="2"]').count(),1);
  const inspect=await tbl.evaluate(t=>{
    const head=t.rows[0].cells[0],entry=t.rows[1].cells[0],span=[...entry.querySelectorAll("span")].find(s=>s.textContent.includes("Item"));
    const hs=getComputedStyle(head),rs=getComputedStyle(span),box=t.getBoundingClientRect();
    return {fill:hs.backgroundColor,border:hs.borderTopColor,highlight:rs.backgroundColor,color:rs.color,w:box.width,h:box.height,headWidth:head.offsetWidth,secondWidth:t.rows[0].cells[1].offsetWidth};
  });
  assert.equal(inspect.fill,"rgb(212, 218, 228)");assert.equal(inspect.highlight,"rgb(255, 255, 0)");assert.equal(inspect.color,"rgb(33, 65, 122)");
  assert.equal(inspect.border,"rgb(69, 86, 104)");assert.ok(inspect.w>400&&inspect.h>150&&inspect.headWidth>inspect.secondWidth,JSON.stringify(inspect));
  if(process.env.PV_TABLE_SHOTS){fs.mkdirSync(process.env.PV_TABLE_SHOTS,{recursive:true});await stage.screenshot({path:path.join(process.env.PV_TABLE_SHOTS,"native-table.png")})}
  const next=async i=>{await dlg.locator(`[data-sl="${i}"]`).click()};
  for(const [i,mode] of [[1,"cache"],[2,"icon"]]){
    await next(i);const pic=stage.locator(`img[data-ppt-ole="${mode}"]`);await pic.waitFor();await pic.evaluate(el=>el.decode());assert.equal(await pic.evaluate(el=>el.naturalWidth),640);
    if(process.env.PV_TABLE_SHOTS&&mode==="cache")await stage.screenshot({path:path.join(process.env.PV_TABLE_SHOTS,"ole-cache.png")});
  }
  for(const i of [3,4,6,7,8]){await next(i);assert.equal(await stage.locator("img[data-ppt-ole]").count(),0);assert.match(await stage.locator(".dv-ppt-structure").innerText(),i===4?/EMF\/WMF/:/нет доступного встроенного снимка/iu);}
  await next(5);assert.match(await stage.locator("table.dv-ptbl").innerText(),/Fallback cell/);
  assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.deepEqual(fs.readFileSync(file),initial);
  console.log("PASS 9 synthetic PPTX slides: native 8x6 table, nested group rotation, merged grid, run highlight, border, source geometry; actual stored raster/icon, MC fallback native table, missing/metafile/external/ambiguous/wrong-type caches; no external request or input writes.");
}finally{await browser?.close();await pool.close();fs.rmSync(tmp,{recursive:true,force:true})}
})().catch(err=>{console.error(err);process.exitCode=1;});
