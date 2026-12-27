"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { pathToFileURL } = require("node:url");

vm.runInThisContext(fs.readFileSync(path.join(__dirname, "../ui/i18n.js"), "utf8"));
const esc = s => String(s).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
const loaded = import(pathToFileURL(path.join(__dirname, "../ui/modules/checking/office-charts.mjs")));
const attributes = tag => Object.fromEntries([...tag.matchAll(/([\w-]+)="([^"]*)"/g)].map(m => [m[1], m[2]]));
const close = (x, y, relative = 1e-8) => assert.ok(Math.abs(x-y) <= relative*Math.max(1,Math.abs(y)), `${x} != ${y}`);

test("Excel scatter positions use true X coordinates, preserve unsorted input, and keep source styling", async () => {
  const { officeChart } = await loaded;
  const chart = {
    source: "xlsx", type: "scatter", title: "Точки без повторов", hasLegend: false,
    scatterStyle: "smoothMarker",
    axis: {min:0,max:5000,majorUnit:1000,title:"Объём",grid:true,gridDash:true},
    xAxis: {min:0,max:1600,majorUnit:400,title:"Цена",format:'#,##0 "₽"',grid:true,gridDash:true},
    palette:["#2A8888"],series:[{kind:"scatter",name:"Продажи",xs:[183,932,null,426,782],vals:[250,4200,1000,900,3000],marker:"diamond",markerSize:6,lineColor:"#226688",markerColor:"#123456"}]
  };
  PVI18n.setLanguage("ru");
  const svg = officeChart(chart, 520, 300, esc);
  assert.match(svg,/class="dv-chart-title"[^>]*>Точки без повторов<\/text>/);
  assert.equal((svg.match(/Точки без повторов/g)||[]).length,1);
  assert.match(svg,/₽/);
  assert.match(svg,/>Цена<\/text>/);
  assert.match(svg,/>Объём<\/text>/);
  assert.match(svg,/stroke-dasharray="4 3"/);
  assert.equal((svg.match(/class="dv-scatter-line"/g)||[]).length,2,"missing pair splits smooth lines");
  assert.match(svg,/class="dv-scatter-line" d="M[^"]* C/);
  const pts = [...svg.matchAll(/<polygon class="dv-scatter-point"[^>]*>/g)].map(m => attributes(m[0]));
  assert.deepEqual(pts.map(p=>Number(p["data-x"])),[183,932,426,782]);
  assert.deepEqual(pts.map(p=>Number(p["data-y"])),[250,4200,900,3000]);
  assert.ok(pts.every(p=>p.fill==="#123456"));
  const px=pts.map(p=>Number(p["data-px"])); const py=pts.map(p=>Number(p["data-py"]));
  assert.ok(px[0]<px[2]&&px[2]<px[3]&&px[3]<px[1]);
  close((px[1]-px[0])/(px[2]-px[0]),(932-183)/(426-183));
  close((py[0]-py[1])/(py[0]-py[2]),(4200-250)/(900-250));
  assert.match(svg,/X: 932; Y: 4200/);
  const missing = officeChart({...chart,series:[{vals:[1,2],cats:["100","200"]}]},520,300,esc);
  assert.match(missing,/dv-noimg/);
  assert.doesNotMatch(missing,/dv-scatter-point/,"never substitute category index/labels for missing numeric X in XLSX");
  assert.doesNotMatch(svg,/NaN|Infinity/);
});

test("Treemap displays every positive leaf within its hierarchy with proportional non-overlapping geometry", async () => {
  const { officeChart } = await loaded;
  const points = [
    {path:["Север","Альфа"],value:16},
    {path:["Север","Бета"],value:4,color:"#AABBCC"},
    {path:["Юг","Гамма"],value:10},
    {path:["Юг","Гамма"],value:5}, // repeated complete paths still separate source values
    {path:["Юг","<script>alert(1)</script>"],value:5},
    {path:["Юг","Ноль"],value:0}
  ];
  const chart={source:"xlsx",type:"treemap",title:"Дерево",tree:points,treeLabel:"banner",treeSkipped:1,palette:["#225566","#EE6600"],hasLegend:true,legendPosition:"b"};
  const orig=JSON.stringify(chart),svg=officeChart(chart,520,300,esc);
  assert.equal(JSON.stringify(chart),orig);
  assert.match(svg,/dv-chart/);
  assert.doesNotMatch(svg,/<script>|NaN|Infinity/);
  assert.match(svg,/&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  assert.match(svg,/расположение приближённое/);
  assert.match(svg,/Пропущено пустых или нулевых значений: 2/);
  const leaves=[...svg.matchAll(/<g class="dv-tree-leaf"><title>([^<]*)<\/title>(<rect[^>]*>)/g)].map(m=>({tip:m[1],...attributes(m[2])}));
  assert.equal(leaves.length,5);
  assert.equal(leaves.filter(l=>l.tip.startsWith("Юг → Гамма:")).length,2);
  assert.equal(leaves.find(l=>l.tip==="Север → Бета: 4").fill,"#AABBCC");
  const area=l=>Number(l.width)*Number(l.height);
  const total=leaves.reduce((s,l)=>s+area(l),0);
  assert.ok(total>0);
  for(const l of leaves){
    const value=Number(l.tip.split(": ").at(-1));
    close(area(l)/total,value/40);
    assert.ok(Number(l.x)>=0&&Number(l.y)>=0&&Number(l.x)+Number(l.width)<=520&&Number(l.y)+Number(l.height)<=300+1e-7);
  }
  for(let i=0;i<leaves.length;i++)for(let j=i+1;j<leaves.length;j++){
    const a=leaves[i],b=leaves[j];
    const overlapX=Math.min(+a.x+ +a.width,+b.x+ +b.width)-Math.max(+a.x,+b.x);
    const overlapY=Math.min(+a.y+ +a.height,+b.y+ +b.height)-Math.max(+a.y,+b.y);
    assert.ok(overlapX<=1e-7||overlapY<=1e-7,"leaf rectangles do not overlap");
  }
  assert.equal((svg.match(/class="dv-tree-group"/g)||[]).length,2);
  const bad={...chart,tree:[{path:["A"],value:-2},{path:["B"],value:4}]};
  assert.match(officeChart(bad,520,300,esc),/dv-noimg/);
  PVI18n.setLanguage("en");
  try{
    assert.match(officeChart(chart,520,300,esc),/approximate layout/);
    const unavailable=officeChart({...chart,unsupported:"missing_part"},520,300,esc);
    assert.match(unavailable,/missing or damaged/);
    assert.doesNotMatch(unavailable,/dv-tree-leaf/);
  }finally{PVI18n.setLanguage("ru");}
});

test("Excel horizontal category reversal matches minMax/maxMin and preserves series/point colours", async () => {
  const {officeChart}=await loaded;
  const model={source:"xlsx",type:"hbar",title:"Формы",hasLegend:false,
    axis:{min:0,max:10,majorUnit:2,title:"Количество",grid:false},
    categoryAxis:{reverse:false,title:"Форма"},
    series:[{name:"Количество",vals:[1,4,7],cats:["А","Б","В"],color:"#008888",pointColors:{"1":"#FF8800"}}]};
  const bars=svg=>[...svg.matchAll(/(<rect[^>]*fill="[^"]+"[^>]*>)<title>Количество [АБВ]: \d+<\/title>/g)].map(m=>attributes(m[1]));
  const normal=officeChart(model,520,300,esc),reverse=officeChart({...model,categoryAxis:{...model.categoryAxis,reverse:true}},520,300,esc);
  assert.equal(bars(normal).length,3);
  assert.ok(+bars(normal)[0].y>+bars(normal)[2].y);
  assert.ok(+bars(reverse)[0].y<+bars(reverse)[2].y);
  assert.equal(bars(reverse)[1].fill,"#FF8800");
  assert.equal(bars(reverse)[0].fill,"#008888");
  assert.match(reverse,/>Количество<\/text>/);
  assert.match(reverse,/>Форма<\/text>/);
  assert.doesNotMatch(reverse,/stroke="#ddd"/);
});

test("Unsupported or damaged charts show a truthful localized fallback, not an invented column plot", async () => {
  const {officeChart}=await loaded;
  const valid={source:"xlsx",type:"bar",title:"A < B",series:[{vals:[3],cats:["X"]}]};
  for(const code of ["chart_type","chart_data","chart_range","chart_limits","chart_axis","invalid_values","missing_part"]){
    const fallback=officeChart({...valid,unsupported:code},500,300,esc);
    assert.match(fallback,/dv-noimg/);
    assert.match(fallback,/A &lt; B/);
    assert.doesNotMatch(fallback,/<svg/);
  }
  assert.match(officeChart({...valid,type:"not-a-chart"},500,300,esc),/dv-noimg/);
  assert.match(officeChart({...valid,series:[{vals:[null,""]}]},500,300,esc),/dv-noimg/);
});

test("Chart metadata preserves noFill lines, per-series smoothing, and ChartEx label visibility", async () => {
  const {officeChart}=await loaded;
  const scatter={source:"xlsx",type:"scatter",scatterStyle:"smoothMarker",series:[{kind:"scatter",xs:[1,3,2],vals:[2,5,4],marker:"diamond",smooth:false}]};
  const straight=officeChart(scatter,520,300,esc);
  assert.match(straight,/<polyline class="dv-scatter-line"/);
  assert.doesNotMatch(straight,/<path class="dv-scatter-line"/);
  assert.doesNotMatch(straight,/Сглаженная линия приблизительна/);
  const smooth=officeChart({...scatter,scatterStyle:"lineMarker",series:[{...scatter.series[0],smooth:true}]},520,300,esc);
  assert.match(smooth,/<path class="dv-scatter-line"/);
  const hidden=officeChart({...scatter,series:[{...scatter.series[0],smooth:true,lineHidden:true}]},520,300,esc);
  assert.doesNotMatch(hidden,/class="dv-scatter-line"/);
  assert.equal((hidden.match(/class="dv-scatter-point"/g)||[]).length,3);
  assert.doesNotMatch(hidden,/Сглаженная линия приблизительна/);
  const line=officeChart({source:"xlsx",type:"line",series:[{cats:["A","B"],vals:[2,4],lineHidden:true}]},520,300,esc);
  assert.doesNotMatch(line,/<polyline/);
  assert.equal((line.match(/<circle /g)||[]).length,2);

  const tree={source:"xlsx",type:"treemap",tree:[{path:["Parent","First"],value:4},{path:["Parent","Second"],value:6}]};
  const leafLabels=svg=>[...svg.matchAll(/<g class="dv-tree-leaf">([\s\S]*?)<\/g>/g)].flatMap(m=>[...m[1].matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map(x=>x[1])).sort();
  const defaultLabels=officeChart(tree,520,300,esc);
  assert.deepEqual(leafLabels(defaultLabels),["First","Second"]);
  const values=officeChart({...tree,treeDataLabels:{category:false,value:true}},520,300,esc);
  assert.deepEqual(leafLabels(values),["4","6"]);
  assert.match(values,/<title>Parent → First: 4<\/title>/);
  assert.match(values,/<title>Parent → Second: 6<\/title>/);
  const disabled=officeChart({...tree,treeDataLabels:{category:false,value:false}},520,300,esc);
  assert.deepEqual(leafLabels(disabled),[]);
  assert.equal((disabled.match(/class="dv-tree-leaf"/g)||[]).length,2);
});

test("PowerPoint stacked bars preserve source series, distinct sign baselines and exact percent shares", async () => {
  const {officeChart}=await loaded;
  const model={source:"pptx",type:"bar",grouping:"stacked",title:"Stacked chart",hasLegend:true,
    series:[
      {kind:"bar",name:"A",cats:["First","Second","Third"],vals:[3,-4,null],color:"#008888"},
      {kind:"bar",name:"B",cats:["First","Second","Third"],vals:[5,-6,2],color:"#CC6600"},
      {kind:"bar",name:"C",cats:["First","Second","Third"],vals:[-2,3,6],color:"#225588"},
    ]};
  const source=JSON.stringify(model);
  const stack=svg=>[...svg.matchAll(/<rect class="dv-stack-segment"[^>]*>/g)].map(m=>attributes(m[0]));
  const segments=svg=>Object.fromEntries(stack(svg).map(a=>[a["data-category"]+":"+a["data-series"],a]));
  const extent=a=>[Number(a["data-start"]),Number(a["data-end"])];
  const svg=officeChart(model,520,300,esc),a=segments(svg);
  assert.equal(JSON.stringify(model),source);
  assert.equal(Object.keys(a).length,8,"missing cache value is not a fabricated zero segment");
  assert.deepEqual(extent(a["0:0"]),[0,3]);
  assert.deepEqual(extent(a["0:1"]),[3,8]);
  assert.deepEqual(extent(a["0:2"]),[0,-2]);
  assert.deepEqual(extent(a["1:0"]),[0,-4]);
  assert.deepEqual(extent(a["1:1"]),[-4,-10]);
  assert.deepEqual(extent(a["1:2"]),[0,3]);
  assert.deepEqual(extent(a["2:1"]),[0,2]);
  assert.deepEqual(extent(a["2:2"]),[2,8]);
  for(const key of ["0:1","0:2"])assert.equal(a[key].x,a["0:0"].x);
  close(Number(a["0:1"].y)+Number(a["0:1"].height),Number(a["0:0"].y));
  assert.equal(a["0:1"].fill,"#CC6600");
  assert.match(svg,/<title>B First: 5<\/title>/);
  assert.doesNotMatch(svg,/NaN|Infinity|dv-noimg/);
  const pc=officeChart({...model,grouping:"percentStacked"},520,300,esc),b=segments(pc);
  close(extent(b["0:0"])[1],.3);
  close(extent(b["0:1"])[0],.3);
  close(extent(b["0:1"])[1],.8);
  close(extent(b["0:2"])[1],-.2);
  close(Math.abs(extent(b["1:1"])[1])+extent(b["1:2"])[1],1);
  assert.match(pc,/<title>A First: 3 \(30%\)<\/title>/);
  assert.match(pc,/>-\d+%<\/text>/);
  const horizontal=officeChart({...model,type:"hbar",categoryAxis:{reverse:true},series:model.series.map(s=>({...s,kind:"hbar"}))},520,300,esc);
  const c=segments(horizontal);
  assert.equal(c["0:0"].y,c["0:1"].y);
  close(Number(c["0:0"].x)+Number(c["0:0"].width),Number(c["0:1"].x));
  assert.match(officeChart({...model,series:[{...model.series[0],kind:"line"},model.series[1]]},520,300,esc),/dv-noimg/);
  assert.match(officeChart({...model,series:[{...model.series[0],cats:["different"]},model.series[1]]},520,300,esc),/dv-noimg/);
});
