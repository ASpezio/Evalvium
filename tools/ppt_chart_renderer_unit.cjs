"use strict";
const test=require("node:test");
const assert=require("node:assert/strict");
const path=require("node:path");
const {pathToFileURL}=require("node:url");
const esc=s=>String(s??"").replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;").replaceAll("'","&#39;");
const loaded=import(pathToFileURL(path.join(__dirname,"../ui/modules/checking/office-renderer.mjs")));
const attrs=tag=>Object.fromEntries([...tag.matchAll(/([\w-]+)="([^"]*)"/g)].map(m=>[m[1],m[2]]));

test("PowerPoint chart uses its original frame and stable intrinsic aspect over zoom, never paints evidence text over chart",async()=>{
  const {createOfficeRenderer}=await loaded;
  const r=createOfficeRenderer({$:()=>null,$$:()=>[],trimText:s=>String(s??"").trim(),esc});
  const shape={t:"chart",x:11,y:21,w:43,h:39,rot:12,flipH:true,objectText:"CACHE TEXT MUST NOT OVERLAY",chart:{
    source:"pptx",type:"bar",grouping:"stacked",title:"A < B",background:"#FAFAFA",hasLegend:false,
    series:[{name:"A",cats:["1","2"],vals:[2,4],color:"#4477AA"},{name:"B",cats:["1","2"],vals:[3,5],color:"#DD8833"}]
  }};
  const M={kind:"pptx",wpt:960,ratio:0.5625},slide={shapes:[shape]};
  const a=r.dvSlide(slide,M,960),b=r.dvSlide(slide,M,480),c=r.dvSlide(slide,M,1440);
  const frame=attrs(a.match(/<div class="dv-shape dv-ppt-chart"[^>]*>/)[0]);
  assert.equal(frame["data-ppt-chart"],"rendered");
  assert.equal(frame["aria-label"],"A &lt; B");
  assert.match(frame.style,/left:11%;top:21%;width:43%;height:39%;transform:rotate\(12deg\) scaleX\(-1\)/);
  assert.match(frame.style,/overflow:hidden/);
  assert.match(frame.style,/background:#FAFAFA/);
  const viewBox=svg=>attrs(svg.match(/<svg class="dv-chart"[^>]*>/)[0]).viewBox;
  assert.equal(viewBox(a),viewBox(b));
  assert.equal(viewBox(a),viewBox(c));
  const [,,w,h]=viewBox(a).split(" ").map(Number);
  assert.ok(Math.abs(w/h-(960*.43)/(960*.5625*.39))<.015);
  assert.equal((a.match(/class="dv-stack-segment"/g)||[]).length,4);
  assert.doesNotMatch(a,/CACHE TEXT MUST NOT OVERLAY|dv-ppt-structure/);
  assert.equal((a.match(/class="dv-chart-title"/g)||[]).length,1);
  const nested=r.dvSlide({shapes:[{t:"group",x:0,y:0,w:50,h:50,rot:5,children:[shape]}]},M,960);
  assert.match(nested,/transform:rotate\(5deg\)/);
  assert.match(nested,/data-ppt-chart="rendered"/);
  assert.equal((nested.match(/class="dv-chart"/g)||[]).length,1);

  const fallback=r.dvSlide({shapes:[{...shape,chart:{source:"pptx",title:"A < B",type:"bar",unsupported:"chart_data"}}]},M,960);
  assert.match(fallback,/data-ppt-chart="unavailable"/);
  assert.match(fallback,/class="dv-noimg"/);
  assert.doesNotMatch(fallback,/<svg|CACHE TEXT MUST NOT OVERLAY/);
  assert.match(fallback,/overflow:auto/);
  const oldObject=r.dvSlide({shapes:[{t:"objectText",x:1,y:2,w:40,h:20,objectText:"Actual saved fallback"}]},M,960);
  assert.match(oldObject,/dv-ppt-structure[^>]*>Actual saved fallback<\/div>/);
  const oldSmart=r.dvSlide({shapes:[{t:"smart",x:1,y:2,w:40,h:20,smart:{items:[{d:1,t:"Smart node"}]}}]},M,960);
  assert.match(oldSmart,/dv-sm-node[^>]*>Smart node<\/span>/);
});
